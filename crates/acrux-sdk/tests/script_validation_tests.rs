// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Script validation: compile failures, hook bindings, and dialogue script calls.

use acrux_domain::dialogue::DialogueDatabase;
use acrux_domain::scripting::{ScriptBindings, ScriptHook};
use acrux_domain::types::ContentId;
use acrux_script::ScriptLibrary;
use acrux_sdk::{CampaignValidationError as E, ContentDatabase, Validator};
use std::path::PathBuf;
use tempfile::TempDir;

fn id(value: &str) -> ContentId {
    ContentId::new(value).unwrap_or_else(|e| panic!("invalid id {value}: {e}"))
}

/// Dialogue tree whose root node calls `fn` from script `lib` as condition and action.
fn dialogue(script: &str, function: &str) -> String {
    format!(
        r#"[(id: "t", speaker: "T", root: 0, nodes: {{ 0: (text: "hi",
            conditions: [Not(All([Script(script_id: "{script}", function: "{function}")]))],
            actions: [Script(script_id: "{script}", function: "{function}")]) }})]"#
    )
}

type Check = fn(&E) -> bool;
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    Option<(ScriptHook, &'static str)>,
    Option<String>,
    Check,
);

#[test]
fn test_validate_scripts_with_broken_bindings_reports_expected_finding() {
    let cases: [Case; 7] = [
        (
            "syntax error",
            &[("bad", "fn on_area_enter(ctx, event) {")],
            None,
            None,
            |e| matches!(e, E::ScriptCompileFailed { script_id, .. } if script_id.as_str() == "bad"),
        ),
        (
            "unknown script",
            &[],
            Some((ScriptHook::OnAreaEnter, "ghost")),
            None,
            |e| matches!(e, E::UnknownScriptReference { script_id, .. } if script_id.as_str() == "ghost"),
        ),
        (
            "missing hook function",
            &[("wrong", "fn on_used(ctx, event) {}")],
            Some((ScriptHook::OnAreaEnter, "wrong")),
            None,
            |e| {
                matches!(
                    e,
                    E::MissingHookFunction {
                        function: "on_area_enter",
                        ..
                    }
                )
            },
        ),
        (
            "wrong hook arity",
            &[("arity", "fn on_area_enter(ctx) {}")],
            Some((ScriptHook::OnAreaEnter, "arity")),
            None,
            |e| matches!(e, E::MissingHookFunction { arity: 2, .. }),
        ),
        (
            "dialogue unknown script",
            &[],
            None,
            Some(dialogue("ghost", "check")),
            |e| matches!(e, E::UnknownDialogueScript { script_id, .. } if script_id.as_str() == "ghost"),
        ),
        (
            "dialogue missing function",
            &[("lib", "fn other(ctx) { true }")],
            None,
            Some(dialogue("lib", "check")),
            |e| matches!(e, E::MissingDialogueFunction { function, .. } if function == "check"),
        ),
        (
            "dialogue event without a handler",
            &[("lib", "fn other(ctx) { true }")],
            None,
            Some(
                r#"[(id: "t", speaker: "T", root: 0, nodes: { 0: (text: "hi",
                    actions: [TriggerEvent("lib")]) })]"#
                    .to_string(),
            ),
            |e| matches!(e, E::MissingDialogueFunction { function, .. } if function == "on_event"),
        ),
    ];

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    for (name, files, binding, tree, expected) in cases {
        let mut db = ContentDatabase::load_campaign(&dir).unwrap_or_else(|e| panic!("{name}: {e}"));
        let tmp = TempDir::new().unwrap_or_else(|e| panic!("{name}: {e}"));
        for (stem, source) in files {
            std::fs::write(tmp.path().join(format!("{stem}.rhai")), source)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        db.scripts = ScriptLibrary::load_dir(tmp.path()).unwrap_or_else(|e| panic!("{name}: {e}"));
        if let Some((hook, script)) = binding {
            let area_id = db.metadata.starting_area.clone();
            let area = db
                .areas
                .get_mut(&area_id)
                .unwrap_or_else(|| panic!("{name}: no area"));
            area.scripts = ScriptBindings::new([(hook, id(script))]);
        }
        if let Some(text) = tree {
            db.rules.dialogues =
                DialogueDatabase::from_ron_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        }

        let findings = Validator::new(&db).validate_scripts();
        assert!(findings.iter().any(expected), "{name}: got {findings:#?}");
    }
}
