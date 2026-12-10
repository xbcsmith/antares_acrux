// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Compiled-AST cache and script invocation.

use crate::context::{
    ReadCache, ScriptContext, ScriptEvent, ScriptOutcome, ScriptWorld, register_api,
};
use crate::engine::{SandboxLimits, sandboxed_engine};
use crate::error::ScriptError;
use acrux_domain::scripting::{HOOK_FUNCTION_ARITY, ScriptHook};
use acrux_domain::types::ContentId;
use rhai::{AST, CallFnOptions, Dynamic, Engine, EvalAltResult, Scope};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// Upper bound on world-read replays for a single call.
const MAX_REPLAYS: usize = 1_024;

/// Immutable cache of compiled campaign scripts. Cheap to clone.
///
/// # Examples
///
/// ```
/// use acrux_domain::scripting::ScriptHook;
/// use acrux_domain::types::ContentId;
/// use acrux_script::{ScriptCommand, ScriptEvent, ScriptLibrary, ScriptWorld};
///
/// struct World;
/// impl ScriptWorld for World {
///     fn flag(&self, _: &str) -> bool { false }
///     fn quest_stage(&self, _: &ContentId) -> Option<usize> { None }
///     fn item_count(&self, _: &ContentId) -> u32 { 0 }
///     fn gold(&self) -> u64 { 0 }
///     fn skill_value(&self, _: &ContentId) -> i32 { 0 }
///     fn stronghold_tier(&self, _: Option<&ContentId>) -> u32 { 0 }
/// }
///
/// let mut library = ScriptLibrary::new();
/// let id = ContentId::new("lever").expect("valid slug");
/// library
///     .compile(id.clone(), r#"fn on_used(ctx, event) { ctx.set_flag("pulled", true); }"#)
///     .expect("compiles");
/// let outcome = library
///     .call_hook(&id, ScriptHook::OnUsed, &ScriptEvent::new(), &World, 1)
///     .expect("runs");
/// assert_eq!(
///     outcome.commands,
///     vec![ScriptCommand::SetFlag { flag: "pulled".into(), value: true }]
/// );
/// ```
#[derive(Clone, Debug)]
pub struct ScriptLibrary {
    engine: Arc<Engine>,
    scripts: BTreeMap<ContentId, Arc<AST>>,
    failures: BTreeMap<ContentId, ScriptError>,
}

impl Default for ScriptLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptLibrary {
    /// Creates an empty library with default [`SandboxLimits`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(SandboxLimits::default())
    }

    /// Creates an empty library with custom limits.
    #[must_use]
    pub fn with_limits(limits: SandboxLimits) -> Self {
        let mut engine = sandboxed_engine(&limits);
        register_api(&mut engine);
        Self {
            engine: Arc::new(engine),
            scripts: BTreeMap::new(),
            failures: BTreeMap::new(),
        }
    }

    /// Compiles `source` and caches it under `id`, replacing any previous AST.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::Compile`] on a syntax error; the error is also
    /// recorded in [`Self::failures`].
    pub fn compile(&mut self, id: ContentId, source: &str) -> Result<(), ScriptError> {
        match self.engine.compile(source) {
            Ok(ast) => {
                self.failures.remove(&id);
                self.scripts.insert(id, Arc::new(ast));
                Ok(())
            }
            Err(e) => {
                let err = ScriptError::Compile {
                    script: id.clone(),
                    message: e.to_string(),
                };
                self.failures.insert(id, err.clone());
                Err(err)
            }
        }
    }

    /// Loads every `*.rhai` file directly inside `dir`, sorted by file name.
    ///
    /// A missing directory yields an empty library. Files that cannot be read
    /// or compiled are recorded in [`Self::failures`]; a file stem that is not
    /// a valid [`ContentId`] is recorded under its lowercased form with invalid
    /// characters replaced by `_`.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError::Io`] when the directory itself cannot be read.
    pub fn load_dir(dir: &Path) -> Result<Self, ScriptError> {
        let mut library = Self::new();
        let io = |path: &Path, e: std::io::Error| ScriptError::Io {
            path: path.display().to_string(),
            message: e.to_string(),
        };
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(library),
            Err(e) => return Err(io(dir, e)),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| io(dir, e))?.path();
            if path.is_file() && path.extension().is_some_and(|e| e == "rhai") {
                paths.push(path);
            }
        }
        paths.sort();
        for path in paths {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let id = ContentId::new(stem).or_else(|_| {
                let sanitized: String = stem
                    .chars()
                    .map(|c| {
                        let c = c.to_ascii_lowercase();
                        if c.is_ascii_lowercase() || c.is_ascii_digit() {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                ContentId::new(if sanitized.is_empty() {
                    "_".to_string()
                } else {
                    sanitized
                })
            });
            let Ok(id) = id else { continue };
            match std::fs::read_to_string(&path) {
                // Compile failures are recorded in `failures` by `compile`.
                Ok(source) => drop(library.compile(id, &source)),
                Err(e) => {
                    library.failures.insert(id, io(&path, e));
                }
            }
        }
        Ok(library)
    }

    /// Whether `id` compiled successfully.
    #[must_use]
    pub fn contains(&self, id: &ContentId) -> bool {
        self.scripts.contains_key(id)
    }

    /// Identifiers of all compiled scripts, sorted.
    pub fn ids(&self) -> impl Iterator<Item = &ContentId> {
        self.scripts.keys()
    }

    /// Number of compiled scripts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.scripts.len()
    }

    /// Whether no scripts are compiled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    /// Scripts that failed to load or compile.
    #[must_use]
    pub fn failures(&self) -> &BTreeMap<ContentId, ScriptError> {
        &self.failures
    }

    /// True when `id` defines `function` taking exactly `arity` parameters.
    #[must_use]
    pub fn has_function(&self, id: &ContentId, function: &str, arity: usize) -> bool {
        self.scripts.get(id).is_some_and(|ast| {
            ast.iter_functions()
                .any(|f| f.name == function && f.params.len() == arity)
        })
    }

    /// All script-defined functions as `(name, arity)`; empty for unknown ids.
    #[must_use]
    pub fn functions(&self, id: &ContentId) -> Vec<(String, usize)> {
        self.scripts.get(id).map_or_else(Vec::new, |ast| {
            ast.iter_functions()
                .map(|f| (f.name.to_string(), f.params.len()))
                .collect()
        })
    }

    /// Calls the hook entry point `hook.function_name()` with `(ctx, event)`.
    ///
    /// # Errors
    ///
    /// See [`ScriptError`]; a missing hook yields [`ScriptError::MissingFunction`].
    pub fn call_hook(
        &self,
        script: &ContentId,
        hook: ScriptHook,
        event: &ScriptEvent,
        world: &dyn ScriptWorld,
        seed: u64,
    ) -> Result<ScriptOutcome, ScriptError> {
        let map = event.to_map();
        self.run(
            script,
            hook.function_name(),
            HOOK_FUNCTION_ARITY,
            world,
            seed,
            |ctx| vec![Dynamic::from(ctx), Dynamic::from(map.clone())],
        )
        .map(|(_, outcome)| outcome)
    }

    /// Calls `function(ctx)` and requires a `bool` return value.
    ///
    /// # Errors
    ///
    /// See [`ScriptError`]; a non-bool return yields [`ScriptError::Runtime`].
    pub fn call_condition(
        &self,
        script: &ContentId,
        function: &str,
        world: &dyn ScriptWorld,
        seed: u64,
    ) -> Result<bool, ScriptError> {
        let (value, _) = self.run(script, function, 1, world, seed, |ctx| {
            vec![Dynamic::from(ctx)]
        })?;
        value.as_bool().map_err(|t| ScriptError::Runtime {
            script: script.clone(),
            function: function.to_string(),
            message: format!("condition must return bool, got {t}"),
        })
    }

    /// Calls `function(ctx)`, ignoring its return value.
    ///
    /// # Errors
    ///
    /// See [`ScriptError`].
    pub fn call_action(
        &self,
        script: &ContentId,
        function: &str,
        world: &dyn ScriptWorld,
        seed: u64,
    ) -> Result<ScriptOutcome, ScriptError> {
        self.run(script, function, 1, world, seed, |ctx| {
            vec![Dynamic::from(ctx)]
        })
        .map(|(_, outcome)| outcome)
    }

    fn run(
        &self,
        script: &ContentId,
        function: &str,
        arity: usize,
        world: &dyn ScriptWorld,
        seed: u64,
        args: impl Fn(ScriptContext) -> Vec<Dynamic>,
    ) -> Result<(Dynamic, ScriptOutcome), ScriptError> {
        let ast = self
            .scripts
            .get(script)
            .ok_or_else(|| ScriptError::UnknownScript(script.clone()))?;
        if !self.has_function(script, function, arity) {
            return Err(ScriptError::MissingFunction {
                script: script.clone(),
                function: function.to_string(),
                arity,
            });
        }
        let mut cache = ReadCache::default();
        for _ in 0..MAX_REPLAYS {
            let ctx = ScriptContext::new(cache, seed);
            let mut scope = Scope::new();
            let result = self.engine.call_fn_with_options::<Dynamic>(
                CallFnOptions::new().eval_ast(false),
                &mut scope,
                ast,
                function,
                args(ctx.clone()),
            );
            let finished = ctx.finish();
            cache = finished.cache;
            if let Some(read) = finished.missing {
                cache.fill(read, world);
                continue;
            }
            return match result {
                Ok(value) => Ok((
                    value,
                    ScriptOutcome {
                        commands: finished.commands,
                    },
                )),
                Err(e) => Err(map_error(script, function, &e)),
            };
        }
        Err(ScriptError::LimitExceeded {
            script: script.clone(),
            function: function.to_string(),
            message: "too many distinct world reads".into(),
        })
    }
}

fn map_error(script: &ContentId, function: &str, err: &EvalAltResult) -> ScriptError {
    let (script_id, func) = (script.clone(), function.to_string());
    match err {
        EvalAltResult::ErrorInFunctionCall(_, _, inner, _) => map_error(script, function, inner),
        EvalAltResult::ErrorTooManyOperations(_) => ScriptError::OperationLimit {
            script: script_id,
            function: func,
        },
        EvalAltResult::ErrorStackOverflow(_) => ScriptError::LimitExceeded {
            script: script_id,
            function: func,
            message: "call depth exceeded".into(),
        },
        EvalAltResult::ErrorDataTooLarge(what, _) => ScriptError::LimitExceeded {
            script: script_id,
            function: func,
            message: format!("{what} too large"),
        },
        other => ScriptError::Runtime {
            script: script_id,
            function: func,
            message: other.to_string(),
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::context::ScriptCommand;

    struct World;
    impl ScriptWorld for World {
        fn flag(&self, flag: &str) -> bool {
            flag == "world_flag"
        }
        fn quest_stage(&self, quest: &ContentId) -> Option<usize> {
            (quest.as_str() == "active_quest").then_some(2)
        }
        fn item_count(&self, item: &ContentId) -> u32 {
            if item.as_str() == "key" { 1 } else { 0 }
        }
        fn gold(&self) -> u64 {
            10
        }
        fn skill_value(&self, _: &ContentId) -> i32 {
            3
        }
        fn stronghold_tier(&self, slot: Option<&ContentId>) -> u32 {
            match slot.map(ContentId::as_str) {
                None => 3,
                Some("gate") => 2,
                Some(_) => 0,
            }
        }
    }

    fn cid(s: &str) -> ContentId {
        ContentId::new(s).unwrap()
    }

    fn lib_with(source: &str) -> ScriptLibrary {
        let mut lib = ScriptLibrary::new();
        lib.compile(cid("s"), source).unwrap();
        lib
    }

    fn act(source: &str) -> Result<ScriptOutcome, ScriptError> {
        lib_with(source).call_action(&cid("s"), "f", &World, 7)
    }

    #[test]
    fn test_call_action_with_runaway_or_misuse_returns_structured_error() {
        let big_string = "fn f(ctx) { let s = \"x\"; loop { s += s; } }";
        let big_array = "fn f(ctx) { let a = []; loop { a.push(1); } }";
        let recurse = "fn r(n) { r(n + 1) } fn f(ctx) { r(0) }";
        let cases = [
            ("fn f(ctx) { loop {} }", "op"),
            (big_string, "limit"),
            (big_array, "limit"),
            (recurse, "limit"),
            ("fn f(ctx) { ctx.give_gold(-1) }", "rt"),
            ("fn f(ctx) { ctx.give_item(\"Bad Id\", 1) }", "rt"),
            ("fn f(ctx) { ctx.take_item(\"key\", -1) }", "rt"),
            ("fn f(ctx) { loop { ctx.bark(\"a\", \"b\"); } }", "limit"),
        ];
        for (src, kind) in cases {
            let err = act(src).unwrap_err();
            let ok = match kind {
                "op" => matches!(err, ScriptError::OperationLimit { .. }),
                "limit" => matches!(err, ScriptError::LimitExceeded { .. }),
                _ => matches!(err, ScriptError::Runtime { .. }),
            };
            assert!(ok, "src: {src}, got {err:?}");
        }
    }

    #[test]
    fn test_compile_with_forbidden_or_invalid_source_fails() {
        for src in [
            "fn f(ctx) { eval(\"1\") }",
            "fn f(ctx) { import \"x\" as m; }",
            "fn (",
        ] {
            let mut lib = ScriptLibrary::new();
            let err = lib.compile(cid("s"), src);
            assert!(
                matches!(err, Err(ScriptError::Compile { .. })),
                "src: {src}"
            );
            assert!(lib.failures().contains_key(&cid("s")));
        }
        for src in [
            "fn f(ctx) { open(\"/etc/passwd\") }",
            "fn f(ctx) { timestamp() }",
        ] {
            assert!(
                matches!(act(src), Err(ScriptError::Runtime { .. })),
                "src: {src}"
            );
        }
    }

    #[test]
    fn test_roll_skill_check_with_seed_is_deterministic() {
        let src = "fn f(ctx) { for i in 0..20 { ctx.set_flag(`r${i}`, ctx.roll_skill_check(\"stealth\", 12)); } }";
        let lib = lib_with(src);
        let run = |seed| lib.call_action(&cid("s"), "f", &World, seed).unwrap();
        assert_eq!(run(5), run(5));
        assert!((0..8).any(|s| run(s) != run(100 + s)));
    }

    #[test]
    fn test_call_hook_with_every_hook_queues_distinct_bark() {
        let mut src = String::new();
        for hook in ScriptHook::ALL {
            let name = hook.function_name();
            src.push_str(&format!(
                "fn {name}(ctx, ev) {{ ctx.bark(\"npc\", \"{name} \" + ev.who); }}\n"
            ));
        }
        let lib = lib_with(&src);
        let event = ScriptEvent::new().with_str("who", "hero");
        for hook in ScriptHook::ALL {
            let out = lib.call_hook(&cid("s"), hook, &event, &World, 1).unwrap();
            assert_eq!(
                out.commands,
                vec![ScriptCommand::Bark {
                    speaker: "npc".into(),
                    text: format!("{} hero", hook.function_name())
                }]
            );
        }
        let err = lib_with("fn other(a, b) {}")
            .call_hook(&cid("s"), ScriptHook::OnUsed, &event, &World, 1)
            .unwrap_err();
        assert!(matches!(err, ScriptError::MissingFunction { arity: 2, .. }));
        let err = lib
            .call_hook(&cid("nope"), ScriptHook::OnUsed, &event, &World, 1)
            .unwrap_err();
        assert!(matches!(err, ScriptError::UnknownScript(_)));
    }

    #[test]
    fn test_functions_and_call_condition_report_arity_and_types() {
        let lib = lib_with("fn a(x) { true } fn b(x, y) { 1 } fn c(ctx) { 1 }");
        assert!(lib.has_function(&cid("s"), "a", 1));
        assert!(!lib.has_function(&cid("s"), "a", 2));
        let mut fns = lib.functions(&cid("s"));
        fns.sort();
        assert_eq!(fns, vec![("a".into(), 1), ("b".into(), 2), ("c".into(), 1)]);
        assert!(lib.functions(&cid("zzz")).is_empty());
        assert!(lib.call_condition(&cid("s"), "a", &World, 1).unwrap());
        assert!(matches!(
            lib.call_condition(&cid("s"), "c", &World, 1),
            Err(ScriptError::Runtime { .. })
        ));
        assert!(matches!(
            lib.call_condition(&cid("s"), "b", &World, 1),
            Err(ScriptError::MissingFunction { .. })
        ));
    }

    #[test]
    fn test_call_action_reads_see_world_and_own_queued_writes() {
        let src = r#"
            fn f(ctx) {
                let ok = ctx.get_flag("world_flag") && !ctx.get_flag("a");
                ctx.set_flag("a", true);
                ok = ok && ctx.get_flag("a");
                ok = ok && ctx.quest_stage("active_quest") == 2 && ctx.quest_stage("other") == -1;
                ctx.start_quest("other");
                ok = ok && ctx.quest_stage("other") == 0;
                ctx.advance_quest("other");
                ok = ok && ctx.quest_stage("other") == 1;
                ok = ok && ctx.has_item("key") && !ctx.has_item("key", 2);
                ctx.give_item("key", 2);
                ok = ok && ctx.has_item("key", 3);
                ctx.take_item("key", 3);
                ok = ok && !ctx.has_item("key");
                ctx.give_gold(5);
                ok = ok && ctx.gold() == 15;
                ok = ok && ctx.stronghold_tier() == 3 && ctx.stronghold_tier("gate") == 2;
                ok = ok && ctx.stronghold_tier("forge") == 0;
                ctx.set_flag(if ok { "pass" } else { "fail" }, true);
            }"#;
        let out = act(src).unwrap();
        assert_eq!(
            out.commands.last(),
            Some(&ScriptCommand::SetFlag {
                flag: "pass".into(),
                value: true
            })
        );
    }

    #[test]
    fn test_call_action_with_each_api_call_queues_matching_command() {
        let s = |x: &str| x.to_string();
        let cases: Vec<(&str, ScriptCommand)> = vec![
            (
                "ctx.set_flag(\"f\", true)",
                ScriptCommand::SetFlag {
                    flag: s("f"),
                    value: true,
                },
            ),
            (
                "ctx.start_quest(\"q\")",
                ScriptCommand::StartQuest { quest_id: cid("q") },
            ),
            (
                "ctx.advance_quest(\"q\")",
                ScriptCommand::AdvanceQuest { quest_id: cid("q") },
            ),
            (
                "ctx.give_item(\"i\", 2)",
                ScriptCommand::GiveItem {
                    item_id: cid("i"),
                    quantity: 2,
                },
            ),
            (
                "ctx.take_item(\"i\", 1)",
                ScriptCommand::TakeItem {
                    item_id: cid("i"),
                    quantity: 1,
                },
            ),
            ("ctx.give_gold(9)", ScriptCommand::GiveGold { amount: 9 }),
            (
                "ctx.spawn_actor(\"wolf\", \"wp\")",
                ScriptCommand::SpawnActor {
                    definition_id: cid("wolf"),
                    waypoint: s("wp"),
                    tag: None,
                },
            ),
            (
                "ctx.spawn_actor(\"wolf\", \"wp\", \"t\")",
                ScriptCommand::SpawnActor {
                    definition_id: cid("wolf"),
                    waypoint: s("wp"),
                    tag: Some(s("t")),
                },
            ),
            (
                "ctx.despawn_actor(\"t\")",
                ScriptCommand::DespawnActor { target: s("t") },
            ),
            (
                "ctx.move_to_waypoint(\"t\", \"w\")",
                ScriptCommand::MoveToWaypoint {
                    target: s("t"),
                    waypoint: s("w"),
                },
            ),
            (
                "ctx.bark(\"a\", \"hi\")",
                ScriptCommand::Bark {
                    speaker: s("a"),
                    text: s("hi"),
                },
            ),
            (
                "ctx.set_door_locked(\"d\", false)",
                ScriptCommand::SetDoorLocked {
                    door: s("d"),
                    locked: false,
                },
            ),
            (
                "ctx.apply_condition(\"t\", \"poisoned\")",
                ScriptCommand::ApplyCondition {
                    target: s("t"),
                    condition_id: cid("poisoned"),
                },
            ),
            (
                "ctx.modify_companion_approval(\"c\", -3)",
                ScriptCommand::ModifyCompanionApproval {
                    companion: s("c"),
                    delta: -3,
                },
            ),
            (
                "ctx.start_combat()",
                ScriptCommand::StartCombat { hostiles: vec![] },
            ),
            (
                "ctx.start_combat([\"a\", \"b\"])",
                ScriptCommand::StartCombat {
                    hostiles: vec![s("a"), s("b")],
                },
            ),
            (
                "ctx.transition_area(\"cave\")",
                ScriptCommand::TransitionArea {
                    area_id: cid("cave"),
                    waypoint: None,
                },
            ),
            (
                "ctx.transition_area(\"cave\", \"in\")",
                ScriptCommand::TransitionArea {
                    area_id: cid("cave"),
                    waypoint: Some(s("in")),
                },
            ),
            (
                "ctx.trigger_siege()",
                ScriptCommand::TriggerSiege { siege_id: None },
            ),
            (
                "ctx.trigger_siege(\"raid\")",
                ScriptCommand::TriggerSiege {
                    siege_id: Some(cid("raid")),
                },
            ),
        ];
        for (call, expected) in cases {
            let out = act(&format!("fn f(ctx) {{ {call}; }}")).unwrap();
            assert_eq!(out.commands, vec![expected], "call: {call}");
        }
    }

    #[test]
    fn test_load_dir_with_broken_script_records_failure_and_loads_rest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("good.rhai"), "fn f(ctx) {}").unwrap();
        std::fs::write(dir.path().join("bad.rhai"), "fn (").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        let lib = ScriptLibrary::load_dir(dir.path()).unwrap();
        assert!(lib.contains(&cid("good")));
        assert_eq!(lib.len(), 1);
        assert!(matches!(
            lib.failures().get(&cid("bad")),
            Some(ScriptError::Compile { .. })
        ));
        let missing = ScriptLibrary::load_dir(&dir.path().join("nope")).unwrap();
        assert!(missing.is_empty());
    }
}
