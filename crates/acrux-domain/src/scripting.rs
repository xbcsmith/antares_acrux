// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Script lifecycle hooks and the `scripts` bindings authored on content.
//!
//! A campaign keeps its Rhai sources in `scripts/<script_id>.rhai`. Content
//! (areas, triggers, NPCs, monsters, items, interactables) binds a
//! [`ScriptHook`] to a script identifier. When the hook fires, the script's
//! function named by [`ScriptHook::function_name`] is called with a context
//! object and an event map.

use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Number of parameters every hook entry point takes: `(ctx, event)`.
pub const HOOK_FUNCTION_ARITY: usize = 2;

/// Function a dialogue `TriggerEvent` runs, taking only the script context.
pub const EVENT_FUNCTION: &str = "on_event";

/// A Neverwinter Nights style lifecycle event a script can answer.
///
/// # Examples
///
/// ```
/// use acrux_domain::scripting::ScriptHook;
///
/// assert_eq!(ScriptHook::OnAreaEnter.function_name(), "on_area_enter");
/// assert_eq!(ScriptHook::ALL.len(), 14);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ScriptHook {
    /// The party arrived in an area.
    OnAreaEnter,
    /// The party left an area.
    OnAreaExit,
    /// A party member entered a trigger volume.
    OnTriggerEnter,
    /// A party member left a trigger volume.
    OnTriggerExit,
    /// Periodic tick while the owner exists.
    OnHeartbeat,
    /// An actor or object came into existence.
    OnSpawn,
    /// An actor noticed a party member.
    OnPerception,
    /// A conversation with an NPC began.
    OnDialogueStart,
    /// A door, container, pickup, or item was used.
    OnUsed,
    /// Someone tried a locked door.
    OnLockTamper,
    /// A combatant took damage.
    OnDamaged,
    /// A combatant died.
    OnDeath,
    /// A combat round finished.
    OnCombatRoundEnd,
    /// The party rested.
    OnRest,
}

impl ScriptHook {
    /// Every hook, in declaration order.
    pub const ALL: [Self; 14] = [
        Self::OnAreaEnter,
        Self::OnAreaExit,
        Self::OnTriggerEnter,
        Self::OnTriggerExit,
        Self::OnHeartbeat,
        Self::OnSpawn,
        Self::OnPerception,
        Self::OnDialogueStart,
        Self::OnUsed,
        Self::OnLockTamper,
        Self::OnDamaged,
        Self::OnDeath,
        Self::OnCombatRoundEnd,
        Self::OnRest,
    ];

    /// Name of the script function that answers this hook.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::scripting::ScriptHook;
    ///
    /// assert_eq!(ScriptHook::OnCombatRoundEnd.function_name(), "on_combat_round_end");
    /// ```
    #[must_use]
    pub const fn function_name(self) -> &'static str {
        match self {
            Self::OnAreaEnter => "on_area_enter",
            Self::OnAreaExit => "on_area_exit",
            Self::OnTriggerEnter => "on_trigger_enter",
            Self::OnTriggerExit => "on_trigger_exit",
            Self::OnHeartbeat => "on_heartbeat",
            Self::OnSpawn => "on_spawn",
            Self::OnPerception => "on_perception",
            Self::OnDialogueStart => "on_dialogue_start",
            Self::OnUsed => "on_used",
            Self::OnLockTamper => "on_lock_tamper",
            Self::OnDamaged => "on_damaged",
            Self::OnDeath => "on_death",
            Self::OnCombatRoundEnd => "on_combat_round_end",
            Self::OnRest => "on_rest",
        }
    }
}

/// Hooks bound to script identifiers on one piece of content.
///
/// In RON: `scripts: { OnUsed: "pull_lever", OnHeartbeat: "torch_flicker" }`.
///
/// # Examples
///
/// ```
/// use acrux_domain::scripting::{ScriptBindings, ScriptHook};
///
/// let bindings: ScriptBindings = ron::from_str(r#"{ OnUsed: "lever" }"#).expect("valid RON");
/// assert_eq!(bindings.get(ScriptHook::OnUsed).map(|id| id.as_str()), Some("lever"));
/// assert!(bindings.get(ScriptHook::OnDeath).is_none());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScriptBindings(BTreeMap<ScriptHook, ContentId>);

impl ScriptBindings {
    /// Creates bindings from `(hook, script)` pairs.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::scripting::{ScriptBindings, ScriptHook};
    /// use acrux_domain::types::ContentId;
    ///
    /// let script = ContentId::new("trap").expect("valid slug");
    /// let bindings = ScriptBindings::new([(ScriptHook::OnUsed, script)]);
    /// assert!(!bindings.is_empty());
    /// ```
    #[must_use]
    pub fn new(pairs: impl IntoIterator<Item = (ScriptHook, ContentId)>) -> Self {
        Self(pairs.into_iter().collect())
    }

    /// The script bound to `hook`.
    #[must_use]
    pub fn get(&self, hook: ScriptHook) -> Option<&ContentId> {
        self.0.get(&hook)
    }

    /// Whether nothing is bound.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Bound hooks and their scripts, in hook order.
    pub fn iter(&self) -> impl Iterator<Item = (ScriptHook, &ContentId)> {
        self.0.iter().map(|(hook, id)| (*hook, id))
    }

    /// Adds every binding of `other`, replacing bindings for the same hook.
    pub fn merge(&mut self, other: &Self) {
        self.0
            .extend(other.0.iter().map(|(hook, id)| (*hook, id.clone())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_hook_function_name_is_snake_case_and_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for hook in ScriptHook::ALL {
            let name = hook.function_name();
            assert!(name.starts_with("on_"), "{name}");
            assert!(seen.insert(name), "duplicate {name}");
        }
    }

    #[test]
    fn test_script_bindings_parse_with_various_inputs_returns_expected() {
        let cases = [
            (r#"{}"#, true),
            (r#"{ OnUsed: "lever", OnRest: "camp" }"#, true),
            (r#"{ OnNothing: "lever" }"#, false),
            (r#"{ OnUsed: "Bad Name" }"#, false),
        ];
        for (input, expect_ok) in cases {
            let parsed = ron::from_str::<ScriptBindings>(input);
            assert_eq!(parsed.is_ok(), expect_ok, "input: {input:?}");
        }
    }

    #[test]
    fn test_script_bindings_merge_later_binding_wins() {
        let id = |s: &str| ContentId::new(s).unwrap_or_else(|e| panic!("bad test slug {s}: {e}"));
        let mut base = ScriptBindings::new([(ScriptHook::OnUsed, id("a"))]);
        base.merge(&ScriptBindings::new([
            (ScriptHook::OnUsed, id("b")),
            (ScriptHook::OnRest, id("c")),
        ]));
        assert_eq!(base.get(ScriptHook::OnUsed), Some(&id("b")));
        assert_eq!(base.get(ScriptHook::OnRest), Some(&id("c")));
    }
}
