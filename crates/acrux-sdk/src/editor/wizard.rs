// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Template Script Wizard: ready-to-use Rhai hooks from form choices.

use super::EditorError;
use super::document::{DocKey, record_id};
use super::project::EditorProject;
use acrux_domain::scripting::ScriptHook;
use acrux_domain::types::ContentId;
use serde_json::{Map, Value};

/// What a generated script is bound to in an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    /// A trigger volume.
    Trigger,
    /// A door, container, or ground item.
    Interactable,
}

impl HostKind {
    /// The area field holding hosts of this kind.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Trigger => "triggers",
            Self::Interactable => "interactables",
        }
    }
}

/// A script recipe and its form choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Template {
    /// A locked door that opens for a party carrying the key.
    LockedDoorKey {
        /// Interactable id of the door.
        door: String,
        /// Item that unlocks it.
        key_item: String,
    },
    /// A one-shot trap a skill check can avoid.
    TrapSkillCheck {
        /// Skill that spots the trap.
        skill: String,
        /// Difficulty class.
        dc: u8,
        /// Condition applied on failure.
        condition: String,
    },
    /// Monsters appear and combat starts, once.
    Ambush {
        /// Monster definition.
        monster: String,
        /// Waypoint they appear at.
        waypoint: String,
        /// How many.
        count: u8,
    },
    /// A merchant calls out to a passing party.
    MerchantGreeting {
        /// Speaker name shown.
        speaker: String,
        /// What is said.
        line: String,
    },
    /// Entering starts a quest, or advances it when it is at a stage.
    QuestTrigger {
        /// Quest to start or advance.
        quest: String,
        /// `None` starts the quest; `Some(n)` advances it from stage `n`.
        from_stage: Option<u8>,
        /// Narration shown when it fires.
        line: String,
    },
}

/// Escapes text for a double-quoted Rhai string literal.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn require_id(label: &str, value: &str) -> Result<(), EditorError> {
    ContentId::new(value)
        .map(|_| ())
        .map_err(|_| EditorError::Missing(format!("a {label} selection")))
}

impl Template {
    /// Menu names and a blank instance of every template.
    #[must_use]
    pub fn catalog() -> Vec<(&'static str, Self)> {
        let blank = String::new;
        vec![
            (
                "Locked door and key",
                Self::LockedDoorKey {
                    door: blank(),
                    key_item: blank(),
                },
            ),
            (
                "Trap with skill check",
                Self::TrapSkillCheck {
                    skill: blank(),
                    dc: 12,
                    condition: blank(),
                },
            ),
            (
                "Ambush",
                Self::Ambush {
                    monster: blank(),
                    waypoint: blank(),
                    count: 1,
                },
            ),
            (
                "Merchant greeting",
                Self::MerchantGreeting {
                    speaker: "Merchant".to_string(),
                    line: "Fine wares, friend. Come and look.".to_string(),
                },
            ),
            (
                "Quest trigger",
                Self::QuestTrigger {
                    quest: blank(),
                    from_stage: None,
                    line: "Something here deserves a closer look.".to_string(),
                },
            ),
        ]
    }

    /// The hook the generated script defines.
    #[must_use]
    pub const fn hook(&self) -> ScriptHook {
        match self {
            Self::LockedDoorKey { .. } => ScriptHook::OnLockTamper,
            _ => ScriptHook::OnTriggerEnter,
        }
    }

    /// What the script must be bound to.
    #[must_use]
    pub const fn host(&self) -> HostKind {
        match self {
            Self::LockedDoorKey { .. } => HostKind::Interactable,
            _ => HostKind::Trigger,
        }
    }

    /// The `.rhai` source. One-shot recipes remember themselves in a flag
    /// named after `script_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] if a required selection is missing.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::wizard::Template;
    ///
    /// let template = Template::LockedDoorKey {
    ///     door: "vault_door".to_string(),
    ///     key_item: "vault_key".to_string(),
    /// };
    /// let source = template.generate("vault_lock")?;
    /// assert!(source.contains("fn on_lock_tamper(ctx, event)"));
    /// # Ok::<(), acrux_sdk::editor::EditorError>(())
    /// ```
    pub fn generate(&self, script_id: &str) -> Result<String, EditorError> {
        require_id("script id", script_id)?;
        let once = |body: String| {
            format!(
                "    if ctx.get_flag(\"{script_id}_done\") {{\n        return;\n    }}\n    \
                 ctx.set_flag(\"{script_id}_done\", true);\n{body}"
            )
        };
        let (comment, body) = match self {
            Self::LockedDoorKey { door, key_item } => {
                require_id("door", door)?;
                require_id("key item", key_item)?;
                (
                    format!("Unlocks `{door}` for a party carrying `{key_item}`."),
                    format!(
                        "    if ctx.has_item(\"{key_item}\") {{\n        \
                         ctx.set_door_locked(\"{door}\", false);\n        \
                         ctx.bark(\"Door\", \"The key turns and the lock gives way.\");\n    \
                         }} else {{\n        \
                         ctx.bark(\"Door\", \"It is locked. There must be a key somewhere.\");\n    \
                         }}\n"
                    ),
                )
            }
            Self::TrapSkillCheck {
                skill,
                dc,
                condition,
            } => {
                require_id("skill", skill)?;
                require_id("condition", condition)?;
                (
                    format!("One-shot trap: a DC {dc} `{skill}` check avoids `{condition}`."),
                    once(format!(
                        "    if ctx.roll_skill_check(\"{skill}\", {dc}) {{\n        \
                         ctx.bark(\"Trap\", \"You spot the trap just in time.\");\n    \
                         }} else {{\n        \
                         ctx.bark(\"Trap\", \"The trap springs!\");\n        \
                         ctx.apply_condition(event.other, \"{condition}\");\n    }}\n"
                    )),
                )
            }
            Self::Ambush {
                monster,
                waypoint,
                count,
            } => {
                require_id("monster", monster)?;
                require_id("waypoint", waypoint)?;
                let spawns: String = (1..=(*count).max(1))
                    .map(|n| {
                        format!(
                            "    ctx.spawn_actor(\"{monster}\", \"{waypoint}\", \
                             \"{script_id}_{n}\");\n"
                        )
                    })
                    .collect();
                (
                    format!("One-shot ambush of `{monster}` at `{waypoint}`."),
                    once(format!("{spawns}    ctx.start_combat();\n")),
                )
            }
            Self::MerchantGreeting { speaker, line } => (
                "A merchant hails the party once.".to_string(),
                once(format!(
                    "    ctx.bark({}, {});\n",
                    quoted(speaker),
                    quoted(line)
                )),
            ),
            Self::QuestTrigger {
                quest,
                from_stage,
                line,
            } => {
                require_id("quest", quest)?;
                let bark = format!("        ctx.bark(\"Journal\", {});\n", quoted(line));
                match from_stage {
                    None => (
                        format!("Starts `{quest}` the first time the party enters."),
                        once(format!(
                            "    if ctx.quest_stage(\"{quest}\") < 0 {{\n        \
                             ctx.start_quest(\"{quest}\");\n{bark}    }}\n"
                        )),
                    ),
                    Some(stage) => (
                        format!("Advances `{quest}` from stage {stage}."),
                        format!(
                            "    if ctx.quest_stage(\"{quest}\") == {stage} {{\n        \
                             ctx.advance_quest(\"{quest}\");\n{bark}    }}\n"
                        ),
                    ),
                }
            }
        };
        Ok(format!(
            "// Generated by the Acrux Script Wizard.\n// {comment}\n\nfn {}(ctx, event) {{\n{body}}}\n",
            self.hook().function_name()
        ))
    }
}

/// The variant name of a hook, as written in `scripts` maps.
fn hook_key(hook: ScriptHook) -> Result<String, EditorError> {
    match serde_json::to_value(hook) {
        Ok(Value::String(name)) => Ok(name),
        _ => Err(EditorError::Missing("hook name".to_string())),
    }
}

/// Creates the script and binds it to `host_id` in `area_id`, as one undo step.
///
/// # Errors
///
/// Returns [`EditorError`] if the script id is taken, the host is missing, or
/// the host already runs another script on the hook.
pub fn create_and_bind(
    project: &mut EditorProject,
    template: &Template,
    script_id: &str,
    area_id: &str,
    host_id: &str,
) -> Result<(), EditorError> {
    let source = template.generate(script_id)?;
    let script_key = DocKey::Script(script_id.to_string());
    if project.value(&script_key).is_some() {
        return Err(EditorError::Exists(script_id.to_string()));
    }
    let area_key = DocKey::Area(area_id.to_string());
    let mut area = project
        .value(&area_key)
        .cloned()
        .ok_or_else(|| EditorError::Missing(format!("area '{area_id}'")))?;
    let host = area
        .get_mut(template.host().field())
        .and_then(Value::as_array_mut)
        .and_then(|hosts| hosts.iter_mut().find(|h| record_id(h) == Some(host_id)))
        .ok_or_else(|| EditorError::Missing(format!("'{host_id}' in area '{area_id}'")))?;
    let hook = hook_key(template.hook())?;
    let scripts = host
        .as_object_mut()
        .map(|o| {
            o.entry("scripts")
                .or_insert_with(|| Value::Object(Map::new()))
        })
        .and_then(Value::as_object_mut)
        .ok_or_else(|| EditorError::Missing("scripts map".to_string()))?;
    if let Some(existing) = scripts.get(&hook).and_then(Value::as_str) {
        return Err(EditorError::Exists(format!(
            "'{host_id}' already runs '{existing}' on {hook}"
        )));
    }
    scripts.insert(hook, Value::from(script_id));
    project.seal_history();
    project.apply(
        vec![
            (script_key, Some(Value::from(source))),
            (area_key, Some(area)),
        ],
        None,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_script::{ScriptCommand, ScriptEvent, ScriptLibrary, ScriptWorld};

    /// A party with one of every item, no quests, and hopeless skills.
    struct World {
        stage: Option<usize>,
    }

    impl ScriptWorld for World {
        fn flag(&self, _: &str) -> bool {
            false
        }
        fn quest_stage(&self, _: &ContentId) -> Option<usize> {
            self.stage
        }
        fn item_count(&self, _: &ContentId) -> u32 {
            1
        }
        fn gold(&self) -> u64 {
            0
        }
        fn skill_value(&self, _: &ContentId) -> i32 {
            -100
        }
        fn stronghold_tier(&self, _: Option<&ContentId>) -> u32 {
            0
        }
    }

    #[test]
    fn test_generate_each_template_compiles_and_runs_its_effect()
    -> Result<(), Box<dyn std::error::Error>> {
        let s = |v: &str| v.to_string();
        type Check = fn(&ScriptCommand) -> bool;
        let cases: [(Template, Option<usize>, Check); 6] = [
            (
                Template::LockedDoorKey {
                    door: s("door"),
                    key_item: s("key"),
                },
                None,
                |c| matches!(c, ScriptCommand::SetDoorLocked { locked: false, .. }),
            ),
            (
                Template::TrapSkillCheck {
                    skill: s("perception"),
                    dc: 10,
                    condition: s("poisoned"),
                },
                None,
                |c| matches!(c, ScriptCommand::ApplyCondition { .. }),
            ),
            (
                Template::Ambush {
                    monster: s("goblin"),
                    waypoint: s("wp"),
                    count: 2,
                },
                None,
                |c| matches!(c, ScriptCommand::StartCombat { .. }),
            ),
            (
                Template::MerchantGreeting {
                    speaker: s("Bo \"the\" \\ Smith"),
                    line: s("a\nb"),
                },
                None,
                |c| matches!(c, ScriptCommand::Bark { .. }),
            ),
            (
                Template::QuestTrigger {
                    quest: s("q"),
                    from_stage: None,
                    line: s("go"),
                },
                None,
                |c| matches!(c, ScriptCommand::StartQuest { .. }),
            ),
            (
                Template::QuestTrigger {
                    quest: s("q"),
                    from_stage: Some(1),
                    line: s("on"),
                },
                Some(1),
                |c| matches!(c, ScriptCommand::AdvanceQuest { .. }),
            ),
        ];
        let id = ContentId::new("generated")?;
        for (template, stage, expected) in cases {
            let source = template.generate("generated")?;
            let mut library = ScriptLibrary::new();
            library.compile(id.clone(), &source)?;
            let event = ScriptEvent::new().with_str("other", "hero");
            let outcome = library.call_hook(&id, template.hook(), &event, &World { stage }, 1)?;
            assert!(
                outcome.commands.iter().any(expected),
                "{template:?}: {:?}\n{source}",
                outcome.commands
            );
        }
        Ok(())
    }

    #[test]
    fn test_generate_without_selections_is_refused() {
        for (name, template) in Template::catalog() {
            let complete = matches!(template, Template::MerchantGreeting { .. });
            assert_eq!(template.generate("x").is_ok(), complete, "{name}");
        }
    }
}
