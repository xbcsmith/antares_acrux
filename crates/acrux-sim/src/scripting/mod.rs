// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Script hook dispatch (Phase 5).
//!
//! Content binds [`ScriptHook`]s to Rhai scripts. The host registers those
//! bindings with [`Simulation::bind_scripts`] and
//! [`Simulation::register_area_scripts`], and supplies the compiled scripts
//! with [`Simulation::set_script_library`]. After every command the simulation
//! turns what happened into hook calls, runs them, and applies the commands the
//! scripts queued.
//!
//! # Event maps
//!
//! Every event map holds `area_id` (the current area, or `""`). Entity hooks
//! also hold `entity` (runtime uid string) and `tag` (authored tag, or `""`).
//!
//! | Hook | Fires from | Extra keys |
//! | --- | --- | --- |
//! | `OnAreaEnter` | `LoadArea`, after `AreaLoaded` | none |
//! | `OnAreaExit` | `LoadArea`, before the area changes | `area_id` is the area being left |
//! | `OnTriggerEnter` | party member enters a trigger volume | `trigger_id`, `other` (member uid) |
//! | `OnTriggerExit` | party member leaves a trigger volume | `trigger_id`, `other` |
//! | `OnHeartbeat` | every 6 seconds of exploration time | area and entity subjects |
//! | `OnSpawn` | an entity with bindings is bound or spawned | none |
//! | `OnPerception` | an actor turns Suspicious or Hostile | `other` (party member), `alert` |
//! | `OnDialogueStart` | the party interacts with an NPC | `other` (acting member) |
//! | `OnUsed` | door, container, or pickup interaction; item use | `other` (user), `kind`, and `item_id` for items |
//! | `OnLockTamper` | someone tries a locked door | `other` (acting member) |
//! | `OnDamaged` | attack, spell, or damage over time hurts a combatant | `damage`, `other` (source, or `""`) |
//! | `OnDeath` | a combatant falls | none |
//! | `OnCombatRoundEnd` | a round finishes, and when combat ends | `round` |
//! | `OnRest` | the party rests (field or inn) | `hours`, area subject |
//!
//! # Safety
//!
//! A script failure never panics or aborts a frame. It becomes a
//! [`ScriptNotice::Failed`](acrux_protocol::ScriptNotice::Failed) event and the
//! script is not retried within that dispatch. Hooks chained by script effects
//! run in layers, at most [`MAX_CHAIN_DEPTH`] deep and [`MAX_HOOK_CALLS`] per
//! dispatch. Each invocation draws its seed from the simulation RNG, so runs
//! with the same seed replay identically. Bindings are runtime state and are
//! not saved; the host rebinds them when it loads an area.

mod apply;
mod dispatch;
mod world;

#[cfg(test)]
mod tests;

pub use world::SimDialogueContext;

use crate::Simulation;
use crate::movement::FlatGround;
use acrux_domain::dialogue::DialogueAction;
use acrux_domain::interaction::ActorKind;
use acrux_domain::scripting::EVENT_FUNCTION;
use acrux_domain::scripting::{ScriptBindings, ScriptHook};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_script::{ScriptError, ScriptLibrary};
use dispatch::Work;
use std::collections::BTreeMap;

/// Seconds of exploration time between `OnHeartbeat` hooks.
pub const HEARTBEAT_SECS: f32 = 6.0;
/// Deepest chain of hooks that script effects may set off in one dispatch.
pub const MAX_CHAIN_DEPTH: usize = 8;
/// Most script invocations one dispatch may run.
pub const MAX_HOOK_CALLS: usize = 64;

/// What a set of bindings is attached to.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::ContentId;
/// use acrux_sim::ScriptSubject;
///
/// let area = ScriptSubject::Area(ContentId::new("village").expect("valid slug"));
/// assert!(matches!(area, ScriptSubject::Area(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptSubject {
    /// An area, by authored id. Survives [`Simulation::clear_area`].
    Area(ContentId),
    /// A trigger volume, by authored id.
    Trigger(ContentId),
    /// A runtime actor or interactable.
    Entity(EntityUid),
}

/// Runtime scripting state owned by the [`Simulation`].
#[derive(Debug, Default)]
pub(crate) struct ScriptState {
    pub(crate) library: ScriptLibrary,
    area: BTreeMap<ContentId, ScriptBindings>,
    trigger: BTreeMap<ContentId, ScriptBindings>,
    entity: BTreeMap<EntityUid, ScriptBindings>,
    tags: BTreeMap<ContentId, EntityUid>,
    uid_tags: BTreeMap<EntityUid, ContentId>,
    heartbeat_secs: f32,
    heartbeat_due: bool,
    exited_triggers: Vec<(ContentId, EntityUid)>,
    combat_round: u32,
}

impl ScriptState {
    /// Drops everything scoped to the area being left.
    pub(crate) fn clear_area(&mut self) {
        self.trigger.clear();
        self.entity.clear();
        self.tags.clear();
        self.uid_tags.clear();
        self.heartbeat_secs = 0.0;
        self.heartbeat_due = false;
        self.exited_triggers.clear();
    }

    /// Forgets one entity: bindings and tag.
    pub(crate) fn forget(&mut self, uid: EntityUid) {
        self.entity.remove(&uid);
        if let Some(tag) = self.uid_tags.remove(&uid) {
            self.tags.remove(&tag);
        }
    }

    /// Counts exploration time; marks a heartbeat once [`HEARTBEAT_SECS`] pass.
    pub(crate) fn tick(&mut self, dt: f32) {
        self.heartbeat_secs += dt;
        if self.heartbeat_secs >= HEARTBEAT_SECS {
            self.heartbeat_secs -= HEARTBEAT_SECS;
            self.heartbeat_due = true;
        }
    }

    pub(crate) fn note_trigger_exit(&mut self, trigger: ContentId, uid: EntityUid) {
        self.exited_triggers.push((trigger, uid));
    }
}

impl Simulation {
    /// Supplies the compiled campaign scripts.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_script::ScriptLibrary;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// sim.set_script_library(ScriptLibrary::default());
    /// ```
    pub fn set_script_library(&mut self, library: ScriptLibrary) {
        self.scripts.library = library;
    }

    /// The compiled campaign scripts.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// assert!(!sim.script_library().contains(&ContentId::new("any").expect("slug")));
    /// ```
    #[must_use]
    pub fn script_library(&self) -> &ScriptLibrary {
        &self.scripts.library
    }

    /// Registers the hooks authored on an area. They persist across
    /// [`Simulation::clear_area`] and apply whenever that area is current.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::scripting::ScriptBindings;
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let area = ContentId::new("village").expect("valid slug");
    /// sim.register_area_scripts(area, ScriptBindings::default());
    /// ```
    pub fn register_area_scripts(&mut self, area_id: ContentId, bindings: ScriptBindings) {
        self.scripts
            .area
            .entry(area_id)
            .or_default()
            .merge(&bindings);
    }

    /// Binds hooks to a subject, replacing earlier bindings for the same hooks.
    ///
    /// Binding an entity that already exists as an actor, interactable, or
    /// party member fires its `OnSpawn` hook at once; the returned events
    /// carry what the script did. Other bindings return no events. Scripts run
    /// on open flat ground; use the command path for world-aware effects.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::scripting::{ScriptBindings, ScriptHook};
    /// use acrux_domain::types::{ContentId, EntityUid};
    /// use acrux_sim::{ScriptSubject, Simulation};
    ///
    /// let mut sim = Simulation::new(1);
    /// let script = ContentId::new("lever").expect("valid slug");
    /// let bindings = ScriptBindings::new([(ScriptHook::OnUsed, script)]);
    /// let events = sim.bind_scripts(ScriptSubject::Entity(EntityUid::new()), bindings);
    /// assert!(events.is_empty());
    /// ```
    pub fn bind_scripts(
        &mut self,
        subject: ScriptSubject,
        bindings: ScriptBindings,
    ) -> Vec<GameEvent> {
        match subject {
            ScriptSubject::Area(id) => {
                self.register_area_scripts(id, bindings);
                Vec::new()
            }
            ScriptSubject::Trigger(id) => {
                self.scripts.trigger.entry(id).or_default().merge(&bindings);
                Vec::new()
            }
            ScriptSubject::Entity(uid) => {
                let fires_spawn = bindings.get(ScriptHook::OnSpawn).is_some();
                self.scripts.entity.entry(uid).or_default().merge(&bindings);
                let exists = self.entity_exists(uid);
                let mut events = Vec::new();
                if fires_spawn && exists {
                    let work =
                        self.entity_request(uid, ScriptHook::OnSpawn, self.entity_event(uid));
                    self.dispatch_scripts(
                        work.into_iter().map(Work::Hook).collect(),
                        0,
                        &FlatGround,
                        &mut events,
                    );
                }
                events
            }
        }
    }

    /// Gives an entity an authored tag that scripts use to refer to it. A
    /// later tag replaces an earlier one for the same entity or tag.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::{ContentId, EntityUid};
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let (uid, tag) = (EntityUid::new(), ContentId::new("guard").expect("valid slug"));
    /// sim.set_tag(uid, tag.clone());
    /// assert_eq!(sim.uid_for_tag(&tag), Some(uid));
    /// ```
    pub fn set_tag(&mut self, uid: EntityUid, tag: ContentId) {
        if let Some(old) = self.scripts.uid_tags.insert(uid, tag.clone()) {
            self.scripts.tags.remove(&old);
        }
        if let Some(previous) = self.scripts.tags.insert(tag.clone(), uid)
            && previous != uid
        {
            self.scripts.uid_tags.remove(&previous);
        }
    }

    /// The entity carrying `tag`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// assert!(sim.uid_for_tag(&ContentId::new("nobody").expect("slug")).is_none());
    /// ```
    #[must_use]
    pub fn uid_for_tag(&self, tag: &ContentId) -> Option<EntityUid> {
        self.scripts.tags.get(tag).copied()
    }

    /// Binds the hooks authored on the monster or NPC definition `definition_id`
    /// to `uid`, merging with existing bindings, and fires `OnSpawn` if the
    /// definition has one. Unknown definitions bind nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::interaction::ActorKind;
    /// use acrux_domain::types::{ContentId, EntityUid};
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let id = ContentId::new("goblin").expect("valid slug");
    /// assert!(sim.bind_actor_definition(EntityUid::new(), ActorKind::Monster, &id).is_empty());
    /// ```
    pub fn bind_actor_definition(
        &mut self,
        uid: EntityUid,
        kind: ActorKind,
        definition_id: &ContentId,
    ) -> Vec<GameEvent> {
        if kind == ActorKind::Npc {
            self.note_npc_definition(uid, definition_id);
        }
        let bindings = match kind {
            ActorKind::Monster => self
                .rules
                .monsters
                .get(definition_id)
                .map(|d| d.scripts.clone()),
            ActorKind::Npc => self
                .rules
                .npcs
                .get(definition_id)
                .map(|d| d.scripts.clone()),
        };
        bindings.map_or_else(Vec::new, |b| {
            self.bind_scripts(ScriptSubject::Entity(uid), b)
        })
    }

    /// Evaluates a script condition function against the current state.
    ///
    /// Rolls inside the condition are seeded from the game clock, so the
    /// answer is stable for one game minute.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptError`] if the script is unknown, lacks the function,
    /// hits a limit, or fails.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// let missing = ContentId::new("missing").expect("valid slug");
    /// assert!(sim.script_condition(&missing, "check").is_err());
    /// ```
    pub fn script_condition(
        &self,
        script_id: &ContentId,
        function: &str,
    ) -> Result<bool, ScriptError> {
        let view = SimDialogueContext::new(self);
        self.scripts
            .library
            .call_condition(script_id, function, &view, view.condition_seed())
    }

    /// Runs a script action function and applies what it queued.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_protocol::{GameEvent, ScriptNotice};
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let missing = ContentId::new("missing").expect("valid slug");
    /// let events = sim.run_dialogue_script(&missing, "act");
    /// assert!(matches!(
    ///     events.as_slice(),
    ///     [GameEvent::Script(ScriptNotice::Failed { .. })]
    /// ));
    /// ```
    pub fn run_dialogue_script(&mut self, script_id: &ContentId, function: &str) -> Vec<GameEvent> {
        let mut events = Vec::new();
        let work = Work::Action {
            script: script_id.clone(),
            function: function.to_string(),
        };
        self.dispatch_scripts(vec![work], 0, &FlatGround, &mut events);
        events
    }

    /// Applies dialogue actions in order. Failures become `CommandRejected`.
    ///
    /// Handled: quests, items, gold, flags, reputation, approval, experience,
    /// spells, `Script`, and `TriggerEvent`, which runs `on_event(ctx)` in
    /// `scripts/<name>.rhai`. Ignored here:
    /// and the `Open*` screens.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::dialogue::DialogueAction;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let flag = DialogueAction::SetFlag { flag: "met".to_string(), value: true };
    /// sim.apply_dialogue_actions(&[flag]);
    /// assert!(sim.flags().get("met"));
    /// ```
    pub fn apply_dialogue_actions(&mut self, actions: &[DialogueAction]) -> Vec<GameEvent> {
        let mut events = Vec::new();
        for action in actions {
            let call = match action {
                DialogueAction::Script {
                    script_id,
                    function,
                } => Some((script_id.clone(), function.clone())),
                DialogueAction::TriggerEvent(name) => match ContentId::new(name.as_str()) {
                    Ok(script_id) => Some((script_id, EVENT_FUNCTION.to_string())),
                    Err(error) => {
                        events.push(crate::simulation::rejected(&format!(
                            "bad event name '{name}': {error}"
                        )));
                        continue;
                    }
                },
                _ => None,
            };
            if let Some((script, function)) = call {
                let work = Work::Action { script, function };
                let from = events.len();
                self.dispatch_scripts(vec![work], from, &FlatGround, &mut events);
            } else if let Err(reason) = self.apply_dialogue_action(action, &mut events) {
                events.push(crate::simulation::rejected(&reason));
            }
        }
        events
    }

    fn entity_exists(&self, uid: EntityUid) -> bool {
        self.actors.iter().any(|a| a.uid == uid)
            || self.interactables.contains_key(&uid)
            || self.party.as_ref().is_some_and(|p| p.member(uid).is_some())
    }
}
