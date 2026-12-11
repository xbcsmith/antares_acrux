// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Rhai script checks: compile failures, hook bindings, dialogue script calls,
//! and unreferenced scripts.

use crate::database::ContentDatabase;
use crate::validation_error::CampaignValidationError;
use acrux_domain::dialogue::{DialogueAction, DialogueCondition};
use acrux_domain::scripting::{EVENT_FUNCTION, HOOK_FUNCTION_ARITY, ScriptBindings};
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;

/// Arity of dialogue script condition and action functions: `(ctx)`.
const DIALOGUE_FUNCTION_ARITY: usize = 1;

struct Checker<'a> {
    db: &'a ContentDatabase,
    used: BTreeSet<ContentId>,
    out: Vec<CampaignValidationError>,
}

impl Checker<'_> {
    fn bindings(&mut self, owner: &str, bindings: &ScriptBindings) {
        for (hook, script_id) in bindings.iter() {
            self.used.insert(script_id.clone());
            if !self.db.scripts.contains(script_id) {
                // A script that failed to compile is already reported once.
                if !self.db.scripts.failures().contains_key(script_id) {
                    self.out
                        .push(CampaignValidationError::UnknownScriptReference {
                            owner: owner.to_string(),
                            hook: hook.function_name(),
                            script_id: script_id.clone(),
                        });
                }
                continue;
            }
            let function = hook.function_name();
            if !self
                .db
                .scripts
                .has_function(script_id, function, HOOK_FUNCTION_ARITY)
            {
                self.out.push(CampaignValidationError::MissingHookFunction {
                    owner: owner.to_string(),
                    hook: function,
                    script_id: script_id.clone(),
                    function,
                    arity: HOOK_FUNCTION_ARITY,
                });
            }
        }
    }

    fn dialogue_call(&mut self, dialogue_id: &ContentId, script_id: &ContentId, function: &str) {
        self.used.insert(script_id.clone());
        if self.db.scripts.failures().contains_key(script_id) {
            return;
        }
        if !self.db.scripts.contains(script_id) {
            self.out
                .push(CampaignValidationError::UnknownDialogueScript {
                    dialogue_id: dialogue_id.clone(),
                    script_id: script_id.clone(),
                });
        } else if !self
            .db
            .scripts
            .has_function(script_id, function, DIALOGUE_FUNCTION_ARITY)
        {
            self.out
                .push(CampaignValidationError::MissingDialogueFunction {
                    dialogue_id: dialogue_id.clone(),
                    script_id: script_id.clone(),
                    function: function.to_string(),
                });
        }
    }

    fn condition(&mut self, dialogue_id: &ContentId, condition: &DialogueCondition) {
        match condition {
            DialogueCondition::Script {
                script_id,
                function,
            } => self.dialogue_call(dialogue_id, script_id, function),
            DialogueCondition::All(list) | DialogueCondition::Any(list) => {
                for inner in list {
                    self.condition(dialogue_id, inner);
                }
            }
            DialogueCondition::Not(inner) => self.condition(dialogue_id, inner),
            _ => {}
        }
    }

    fn action(&mut self, dialogue_id: &ContentId, action: &DialogueAction) {
        match action {
            DialogueAction::Script {
                script_id,
                function,
            } => self.dialogue_call(dialogue_id, script_id, function),
            DialogueAction::TriggerEvent(name) => match ContentId::new(name.as_str()) {
                Ok(script_id) => self.dialogue_call(dialogue_id, &script_id, EVENT_FUNCTION),
                Err(_) => self.out.push(CampaignValidationError::InvalidEventName {
                    dialogue_id: dialogue_id.clone(),
                    name: name.clone(),
                }),
            },
            _ => {}
        }
    }
}

pub(crate) fn validate_scripts(db: &ContentDatabase) -> Vec<CampaignValidationError> {
    let mut c = Checker {
        db,
        used: BTreeSet::new(),
        out: Vec::new(),
    };

    for (script_id, error) in db.scripts.failures() {
        c.out.push(CampaignValidationError::ScriptCompileFailed {
            script_id: script_id.clone(),
            message: error.to_string(),
        });
    }

    for (area_id, area) in &db.areas {
        c.bindings(&format!("area '{area_id}'"), &area.scripts);
        for trigger in &area.triggers {
            let owner = format!("trigger '{}' in area '{area_id}'", trigger.id);
            c.bindings(&owner, &trigger.scripts);
        }
        for prop in &area.interactables {
            let owner = format!("interactable '{}' in area '{area_id}'", prop.id);
            c.bindings(&owner, &prop.scripts);
        }
    }
    for npc in db.rules.npcs.iter() {
        c.bindings(&format!("npc '{}'", npc.id), &npc.scripts);
    }
    for monster in db.rules.monsters.iter() {
        c.bindings(&format!("monster '{}'", monster.id), &monster.scripts);
    }
    for item in db.rules.items.iter() {
        c.bindings(&format!("item '{}'", item.id), &item.scripts);
    }

    for tree in db.rules.dialogues.iter() {
        for node in tree.nodes.values() {
            for condition in &node.conditions {
                c.condition(&tree.id, condition);
            }
            for action in &node.actions {
                c.action(&tree.id, action);
            }
            for choice in &node.choices {
                for condition in &choice.conditions {
                    c.condition(&tree.id, condition);
                }
                for action in &choice.actions {
                    c.action(&tree.id, action);
                }
            }
        }
    }

    let unreferenced: Vec<ContentId> = db
        .scripts
        .ids()
        .filter(|id| !c.used.contains(*id))
        .cloned()
        .collect();
    for script_id in unreferenced {
        c.out
            .push(CampaignValidationError::UnreferencedScript { script_id });
    }
    c.out
}
