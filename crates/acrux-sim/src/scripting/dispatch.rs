// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Turning simulation events into hook calls, and running them in layers.

use super::world::SimDialogueContext;
use super::{MAX_CHAIN_DEPTH, MAX_HOOK_CALLS};
use crate::Simulation;
use crate::movement::MovementWorld;
use acrux_domain::ai::AlertState;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::scripting::{ScriptBindings, ScriptHook};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::combat::{CombatEvent, EffectResult};
use acrux_protocol::economy::EconomyEvent;
use acrux_protocol::{GameEvent, ScriptNotice};
use acrux_script::ScriptEvent;
use rand::Rng;
use std::collections::BTreeSet;

/// A hook call waiting to run.
pub(crate) struct HookRequest {
    pub(crate) script: ContentId,
    pub(crate) hook: ScriptHook,
    pub(crate) event: ScriptEvent,
}

/// One unit of script work.
pub(crate) enum Work {
    Hook(HookRequest),
    Action { script: ContentId, function: String },
}

/// Limits and failures shared by one dispatch.
#[derive(Default)]
struct Budget {
    calls: usize,
    failed: BTreeSet<ContentId>,
    cap_reported: bool,
}

pub(crate) fn failed(script: &ContentId, hook: Option<ScriptHook>, message: String) -> GameEvent {
    GameEvent::Script(ScriptNotice::Failed {
        script: script.clone(),
        hook,
        message,
    })
}

fn kind_name(kind: InteractableKind) -> &'static str {
    match kind {
        InteractableKind::Npc => "npc",
        InteractableKind::Monster => "monster",
        InteractableKind::Door => "door",
        InteractableKind::Container => "container",
        InteractableKind::GroundItem => "ground_item",
        InteractableKind::Body => "body",
    }
}

fn request(
    bindings: Option<&ScriptBindings>,
    hook: ScriptHook,
    event: ScriptEvent,
) -> Option<HookRequest> {
    let script = bindings?.get(hook)?.clone();
    Some(HookRequest {
        script,
        hook,
        event,
    })
}

impl Simulation {
    /// The base event map: the current area.
    pub(crate) fn area_event(&self) -> ScriptEvent {
        let area = self.economy.area_id.as_ref().map_or("", ContentId::as_str);
        ScriptEvent::new().with_str("area_id", area)
    }

    /// Event map for a hook on one entity.
    pub(crate) fn entity_event(&self, uid: EntityUid) -> ScriptEvent {
        let tag = self
            .scripts
            .uid_tags
            .get(&uid)
            .map_or("", ContentId::as_str);
        self.area_event()
            .with_str("entity", uid.to_string())
            .with_str("tag", tag)
    }

    pub(crate) fn entity_request(
        &self,
        uid: EntityUid,
        hook: ScriptHook,
        event: ScriptEvent,
    ) -> Option<HookRequest> {
        request(self.scripts.entity.get(&uid), hook, event)
    }

    fn area_request(
        &self,
        area: &ContentId,
        hook: ScriptHook,
        event: ScriptEvent,
    ) -> Option<HookRequest> {
        request(self.scripts.area.get(area), hook, event)
    }

    /// The `OnAreaExit` request for leaving `area`.
    pub(crate) fn area_exit_work(&self, area: &ContentId) -> Vec<Work> {
        let event = ScriptEvent::new().with_str("area_id", area.as_str());
        self.area_request(area, ScriptHook::OnAreaExit, event)
            .map(Work::Hook)
            .into_iter()
            .collect()
    }

    fn current_area_request(&self, hook: ScriptHook, event: ScriptEvent) -> Option<HookRequest> {
        let area = self.economy.area_id.as_ref()?;
        self.area_request(area, hook, event)
    }

    fn trigger_request(
        &self,
        trigger: &ContentId,
        hook: ScriptHook,
        member: EntityUid,
    ) -> Option<HookRequest> {
        let event = self
            .area_event()
            .with_str("trigger_id", trigger.as_str())
            .with_str("other", member.to_string());
        request(self.scripts.trigger.get(trigger), hook, event)
    }

    fn is_combatant(&self, uid: EntityUid) -> bool {
        self.combat.monsters.contains_key(&uid)
            || self.combat.is_participant(uid)
            || self.party.as_ref().is_some_and(|p| p.member(uid).is_some())
    }

    /// Hooks that are due without any event: heartbeats and trigger exits.
    fn due_requests(&mut self) -> Vec<HookRequest> {
        let mut out = Vec::new();
        let exits = std::mem::take(&mut self.scripts.exited_triggers);
        for (trigger, member) in exits {
            out.extend(self.trigger_request(&trigger, ScriptHook::OnTriggerExit, member));
        }
        if std::mem::take(&mut self.scripts.heartbeat_due) {
            out.extend(self.current_area_request(ScriptHook::OnHeartbeat, self.area_event()));
            let uids: Vec<EntityUid> = self.scripts.entity.keys().copied().collect();
            for uid in uids {
                out.extend(self.entity_request(
                    uid,
                    ScriptHook::OnHeartbeat,
                    self.entity_event(uid),
                ));
            }
        }
        out
    }

    /// Hook requests for the events a command just produced.
    fn requests_from_events(&mut self, events: &[GameEvent]) -> Vec<HookRequest> {
        let mut out = Vec::new();
        for event in events {
            match event {
                GameEvent::AreaLoaded { area_id } => {
                    let event = ScriptEvent::new().with_str("area_id", area_id.as_str());
                    out.extend(self.area_request(area_id, ScriptHook::OnAreaEnter, event));
                }
                GameEvent::TriggerEntered {
                    trigger_id,
                    entity_uid,
                } => out.extend(self.trigger_request(
                    trigger_id,
                    ScriptHook::OnTriggerEnter,
                    *entity_uid,
                )),
                GameEvent::Interacted {
                    actor_uid,
                    target_uid,
                    kind,
                    ..
                } => {
                    let hook = if *kind == InteractableKind::Npc {
                        ScriptHook::OnDialogueStart
                    } else {
                        ScriptHook::OnUsed
                    };
                    let event = self
                        .entity_event(*target_uid)
                        .with_str("other", actor_uid.to_string())
                        .with_str("kind", kind_name(*kind));
                    out.extend(self.entity_request(*target_uid, hook, event));
                }
                GameEvent::DoorLocked {
                    actor_uid,
                    target_uid,
                    ..
                } => {
                    let event = self
                        .entity_event(*target_uid)
                        .with_str("other", actor_uid.to_string());
                    out.extend(self.entity_request(*target_uid, ScriptHook::OnLockTamper, event));
                }
                GameEvent::AlertChanged {
                    entity_uid,
                    alert,
                    target_uid,
                } if *alert != AlertState::Unaware => {
                    let other = target_uid.map_or_else(String::new, |t| t.to_string());
                    let event = self
                        .entity_event(*entity_uid)
                        .with_str("other", other)
                        .with_str("alert", format!("{alert:?}").to_lowercase());
                    out.extend(self.entity_request(*entity_uid, ScriptHook::OnPerception, event));
                }
                GameEvent::Combat(combat) => self.combat_requests(combat, &mut out),
                GameEvent::Economy(EconomyEvent::Rested { hours, .. }) => {
                    let event = self.area_event().with_int("hours", i64::from(*hours));
                    out.extend(self.current_area_request(ScriptHook::OnRest, event));
                }
                GameEvent::Economy(EconomyEvent::ItemUsed {
                    member,
                    target,
                    item_id,
                    ..
                }) => out.extend(self.item_request(item_id, *member, *target)),
                _ => {}
            }
        }
        out
    }

    fn item_request(
        &self,
        item: &ContentId,
        user: EntityUid,
        target: EntityUid,
    ) -> Option<HookRequest> {
        let bindings = &self.rules.items.get(item)?.scripts;
        let event = self
            .area_event()
            .with_str("item_id", item.as_str())
            .with_str("entity", user.to_string())
            .with_str("other", target.to_string())
            .with_str("kind", "item");
        request(Some(bindings), ScriptHook::OnUsed, event)
    }

    fn damaged(
        &self,
        target: EntityUid,
        source: Option<EntityUid>,
        damage: u32,
    ) -> Option<HookRequest> {
        let event = self
            .entity_event(target)
            .with_str("other", source.map_or_else(String::new, |s| s.to_string()))
            .with_int("damage", i64::from(damage));
        self.entity_request(target, ScriptHook::OnDamaged, event)
    }

    fn round_end_requests(&self, round: u32, out: &mut Vec<HookRequest>) {
        let event = self.area_event().with_int("round", i64::from(round));
        out.extend(self.current_area_request(ScriptHook::OnCombatRoundEnd, event));
        for uid in self
            .scripts
            .entity
            .keys()
            .copied()
            .filter(|u| self.is_combatant(*u))
        {
            let event = self.entity_event(uid).with_int("round", i64::from(round));
            out.extend(self.entity_request(uid, ScriptHook::OnCombatRoundEnd, event));
        }
    }

    fn combat_requests(&mut self, event: &CombatEvent, out: &mut Vec<HookRequest>) {
        match event {
            CombatEvent::Started { .. } => self.scripts.combat_round = 1,
            CombatEvent::RoundStarted { round } => {
                if *round > 1 {
                    self.round_end_requests(round - 1, out);
                }
                self.scripts.combat_round = *round;
            }
            CombatEvent::Ended { .. } => {
                let round = std::mem::take(&mut self.scripts.combat_round);
                if round > 0 {
                    self.round_end_requests(round, out);
                }
            }
            CombatEvent::AttackResolved {
                attacker,
                target,
                damage,
                ..
            } if *damage > 0 => out.extend(self.damaged(*target, Some(*attacker), *damage)),
            CombatEvent::SpellCast {
                caster, results, ..
            } => {
                for (uid, effects) in results {
                    for effect in effects {
                        if let EffectResult::Damage(n) = effect
                            && *n > 0
                        {
                            out.extend(self.damaged(*uid, Some(*caster), *n));
                        }
                    }
                }
            }
            CombatEvent::OverTime { uid, damage, .. } if *damage > 0 => {
                out.extend(self.damaged(*uid, None, *damage));
            }
            CombatEvent::ItemUsed {
                uid,
                item_id,
                target,
                ..
            } => out.extend(self.item_request(item_id, *uid, *target)),
            CombatEvent::ActorDied { uid } => {
                out.extend(self.entity_request(*uid, ScriptHook::OnDeath, self.entity_event(*uid)));
                // A fallen creature never fires again; its tag is freed too.
                self.scripts.forget(*uid);
            }
            _ => {}
        }
    }

    /// Runs `initial` work plus the hooks that `events[scan_from..]` and the
    /// due heartbeats and trigger exits call for, then everything those set
    /// off, in layers. Scripts never panic or abort the caller: failures
    /// become [`ScriptNotice::Failed`] events.
    pub(crate) fn dispatch_scripts(
        &mut self,
        initial: Vec<Work>,
        scan_from: usize,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let mut budget = Budget::default();
        let mut queue = initial;
        queue.extend(self.due_requests().into_iter().map(Work::Hook));
        let (mut cursor, mut depth) = (scan_from, 0);
        loop {
            let end = events.len();
            let scanned = self.requests_from_events(&events[cursor..end]);
            queue.extend(scanned.into_iter().map(Work::Hook));
            cursor = end;
            let Some(first) = queue.first() else {
                return;
            };
            if depth >= MAX_CHAIN_DEPTH {
                let (script, hook) = first.identity();
                events.push(failed(
                    &script,
                    hook,
                    format!("script chain deeper than {MAX_CHAIN_DEPTH} hooks was cut off"),
                ));
                return;
            }
            depth += 1;
            let mut next = Vec::new();
            for work in std::mem::take(&mut queue) {
                self.run_work(work, &mut budget, world, events, &mut next);
            }
            queue = next;
        }
    }

    fn run_work(
        &mut self,
        work: Work,
        budget: &mut Budget,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
        next: &mut Vec<Work>,
    ) {
        let (script, hook) = work.identity();
        if budget.failed.contains(&script) {
            return;
        }
        if budget.calls >= MAX_HOOK_CALLS {
            if !std::mem::replace(&mut budget.cap_reported, true) {
                events.push(failed(
                    &script,
                    hook,
                    format!("more than {MAX_HOOK_CALLS} script calls in one dispatch"),
                ));
            }
            return;
        }
        budget.calls += 1;
        let seed = self.rng.next_u64();
        let result = {
            let view = SimDialogueContext::new(self);
            let library = &self.scripts.library;
            match &work {
                Work::Hook(r) => library.call_hook(&r.script, r.hook, &r.event, &view, seed),
                Work::Action { script, function } => {
                    library.call_action(script, function, &view, seed)
                }
            }
        };
        match result {
            Ok(outcome) => {
                let mut spawned = Vec::new();
                for command in outcome.commands {
                    if let Err(message) =
                        self.apply_script_command(command, world, events, &mut spawned)
                    {
                        events.push(failed(&script, hook, message));
                    }
                }
                next.extend(spawned.into_iter().map(Work::Hook));
            }
            Err(error) => {
                budget.failed.insert(script.clone());
                events.push(failed(&script, hook, error.to_string()));
            }
        }
    }
}

impl Work {
    fn identity(&self) -> (ContentId, Option<ScriptHook>) {
        match self {
            Self::Hook(r) => (r.script.clone(), Some(r.hook)),
            Self::Action { script, .. } => (script.clone(), None),
        }
    }
}
