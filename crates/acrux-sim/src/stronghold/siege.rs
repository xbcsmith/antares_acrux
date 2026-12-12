// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Keep sieges: announcing, fighting them in the hub area with tactical
//! combat, and resolving the ones the party does not attend.

use super::event;
use crate::Simulation;
use crate::actors::ActorSpawn;
use crate::interact::SimInteractable;
use crate::movement::MovementWorld;
use crate::scripting::ScriptSubject;
use acrux_domain::ai::AiProfile;
use acrux_domain::interaction::ActorKind;
use acrux_domain::stronghold::{ActiveSiege, SiegeDefinition, StrongholdDefinition};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::combat::{CombatEvent, CombatOutcome};
use acrux_protocol::stronghold::{SiegeOutcome, SiegeSpawn, StrongholdEvent};
use acrux_protocol::{GameEvent, ScriptNotice};
use rand::RngExt;

impl Simulation {
    /// Announces a siege now. `None` picks the first one defined.
    pub(crate) fn trigger_siege(
        &mut self,
        siege_id: Option<&ContentId>,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let rules = std::sync::Arc::clone(&self.rules);
        let def = rules
            .stronghold
            .as_ref()
            .ok_or("this campaign has no stronghold")?;
        if self.stronghold.siege.is_some() {
            return Err("a siege is already under way".to_string());
        }
        let siege = match siege_id {
            Some(id) => def.siege(id),
            None => def.sieges.first(),
        }
        .ok_or("there is no such siege")?;
        let day = self.time.day;
        self.announce(siege, day, events);
        Ok(())
    }

    fn announce(&mut self, siege: &SiegeDefinition, day: u32, events: &mut Vec<GameEvent>) {
        let deadline_day = day.saturating_add(siege.warning_days);
        self.stronghold.siege = Some(ActiveSiege {
            siege_id: siege.id.clone(),
            deadline_day,
            engaged: false,
        });
        self.stronghold
            .record(day, format!("{} approaches", siege.name), 0);
        events.push(event(StrongholdEvent::SiegeAnnounced {
            siege_id: siege.id.clone(),
            deadline_day,
        }));
    }

    /// Announces the first scheduled siege that is due and allowed.
    pub(super) fn schedule_siege(
        &mut self,
        def: &StrongholdDefinition,
        day: u32,
        events: &mut Vec<GameEvent>,
    ) {
        if self.stronghold.siege.is_some() {
            return;
        }
        let due = def.sieges.iter().find(|s| {
            self.stronghold
                .siege_schedule
                .get(&s.id)
                .is_some_and(|d| *d <= day)
                && self.unmet_prerequisite(&s.prerequisites).is_none()
        });
        let Some(siege) = due else {
            return;
        };
        match siege.interval_days {
            Some(interval) => {
                self.stronghold
                    .siege_schedule
                    .insert(siege.id.clone(), day.saturating_add(interval));
            }
            None => {
                self.stronghold.siege_schedule.remove(&siege.id);
            }
        }
        self.announce(siege, day, events);
    }

    /// Settles a siege nobody came to: `d20 + security` against its strength.
    pub(super) fn resolve_overdue_siege(
        &mut self,
        def: &StrongholdDefinition,
        day: u32,
        events: &mut Vec<GameEvent>,
    ) {
        let overdue = self
            .stronghold
            .siege
            .as_ref()
            .is_some_and(|s| !s.engaged && day >= s.deadline_day);
        if !overdue {
            return;
        }
        let roll: i64 = self.rng.random_range(1..=20);
        let security = i64::from(
            self.stronghold
                .stats(def, &self.rules.levels.system.modifier)
                .security,
        );
        let strength = self
            .stronghold
            .siege
            .as_ref()
            .and_then(|s| def.siege(&s.siege_id))
            .map_or(0, |s| i64::from(s.strength));
        let outcome = if roll + security >= strength {
            SiegeOutcome::Repelled
        } else {
            SiegeOutcome::Sacked
        };
        self.settle_siege(def, outcome, events);
    }

    /// Brings the attackers into the hub area and starts tactical combat.
    pub(super) fn engage_siege(
        &mut self,
        def: &StrongholdDefinition,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(active) = self.stronghold.siege.as_ref().filter(|s| !s.engaged) else {
            return;
        };
        let Some(siege) = def.siege(&active.siege_id) else {
            self.stronghold.siege = None;
            return;
        };
        let able = self
            .party
            .as_ref()
            .is_some_and(|p| p.members().iter().any(|m| m.hp > 0));
        if !self.at_stronghold()
            || !able
            || self.combat_active()
            || self.dialogue_active()
            || !world.navigation_ready()
        {
            return;
        }
        let rules = std::sync::Arc::clone(&self.rules);
        let mut spawns = Vec::new();
        let mut scripted = Vec::new();
        for attacker in &siege.attackers {
            let Some(monster) = rules.monsters.get(&attacker.monster_id) else {
                continue;
            };
            let yaw_rad = attacker.yaw_deg.to_radians();
            let authored = attacker.position;
            // Stand on the host's ground rather than the authored height.
            let position = world
                .resolve_step(authored, authored.x(), authored.z())
                .unwrap_or(authored);
            let uid = self.register_interactable(SimInteractable {
                name: monster.name.clone(),
                kind: ActorKind::Monster.into(),
                position,
                radius_m: self.controls.interaction_radius_m,
            });
            self.register_actor(
                uid,
                ActorSpawn {
                    kind: ActorKind::Monster,
                    position,
                    yaw_rad,
                    profile: AiProfile::default(),
                    route: Vec::new(),
                    triggers: Vec::new(),
                },
            );
            self.bind_monster(uid, attacker.monster_id.clone());
            spawns.push(SiegeSpawn {
                uid,
                monster_id: attacker.monster_id.clone(),
                position,
                yaw_rad,
            });
            if !monster.scripts.is_empty() {
                scripted.push((uid, monster.scripts.clone()));
            }
        }
        let uids: Vec<EntityUid> = spawns.iter().map(|s| s.uid).collect();
        self.siege_attackers.clone_from(&uids);
        if let Some(state) = self.stronghold.siege.as_mut() {
            state.engaged = true;
        }
        // Hosts must know about the attackers before the fight names them.
        let started = events.len();
        events.push(event(StrongholdEvent::SiegeStarted {
            siege_id: siege.id.clone(),
            attackers: spawns,
        }));
        let mut out = Vec::new();
        // An empty list would mean "anyone hostile", so never pass one.
        let result = if uids.is_empty() {
            Err("the siege has no valid attackers".to_string())
        } else {
            self.cmd_start(world, &uids, &mut out)
        };
        if let Err(reason) = result {
            events.truncate(started);
            self.remove_attackers(&uids, &mut Vec::new());
            self.stronghold.siege = None;
            events.push(crate::simulation::rejected(&reason));
            return;
        }
        for (uid, bindings) in scripted {
            events.extend(self.bind_scripts(ScriptSubject::Entity(uid), bindings));
        }
        self.finish_combat_events(out, events);
        self.settle_fought_siege(events, started);
    }

    /// If the fight over an engaged siege ended among `events[from..]`, applies
    /// the result.
    pub(crate) fn settle_fought_siege(&mut self, events: &mut Vec<GameEvent>, from: usize) {
        if !self.stronghold.siege.as_ref().is_some_and(|s| s.engaged) {
            return;
        }
        let outcome = events.iter().skip(from).find_map(|e| match e {
            GameEvent::Combat(CombatEvent::Ended { outcome, .. }) => Some(*outcome),
            _ => None,
        });
        let Some(outcome) = outcome else {
            return;
        };
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(def) = rules.stronghold.as_ref() else {
            return;
        };
        let attackers = self.siege_attackers.clone();
        self.remove_attackers(&attackers, events);
        let result = if outcome == CombatOutcome::Victory {
            SiegeOutcome::Repelled
        } else {
            SiegeOutcome::Sacked
        };
        self.settle_siege(def, result, events);
    }

    /// Removes attackers still standing once the siege is over.
    fn remove_attackers(&mut self, uids: &[EntityUid], events: &mut Vec<GameEvent>) {
        for uid in uids {
            if !self.actors.iter().any(|a| a.uid == *uid) {
                continue;
            }
            self.actors.retain(|a| a.uid != *uid);
            self.interactables.remove(uid);
            self.combat.monsters.remove(uid);
            self.scripts.forget(*uid);
            events.push(GameEvent::Script(ScriptNotice::ActorDespawned {
                uid: *uid,
            }));
        }
        self.siege_attackers.clear();
    }

    fn settle_siege(
        &mut self,
        def: &StrongholdDefinition,
        outcome: SiegeOutcome,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(active) = self.stronghold.siege.take() else {
            return;
        };
        let Some(siege) = def.siege(&active.siege_id) else {
            return;
        };
        let day = self.time.day;
        let mut gold_lost = 0;
        match outcome {
            SiegeOutcome::Repelled => {
                self.stronghold.grant(&siege.rewards);
                for flag in &siege.rewards.flags {
                    self.economy.flags.set(flag, true);
                }
                let gold = i64::from(siege.rewards.gold);
                self.stronghold
                    .record(day, format!("{} repelled", siege.name), gold);
            }
            SiegeOutcome::Sacked => {
                gold_lost = u64::from(siege.defeat_gold_loss).min(self.stronghold.treasury);
                self.stronghold.treasury -= gold_lost;
                self.stronghold.record(
                    day,
                    format!("Sacked by {}", siege.name),
                    -i64::try_from(gold_lost).unwrap_or(i64::MAX),
                );
                self.damage_best_building(def, events);
            }
        }
        events.push(event(StrongholdEvent::SiegeResolved {
            siege_id: active.siege_id,
            outcome,
            gold_lost,
        }));
        events.push(self.treasury_event());
    }

    /// Knocks the highest building down a tier; the first listed wins ties.
    fn damage_best_building(&mut self, def: &StrongholdDefinition, events: &mut Vec<GameEvent>) {
        let mut best: Option<(&ContentId, u32)> = None;
        for slot in &def.building_slots {
            let tier = self.stronghold.tier(&slot.id);
            if tier > best.map_or(0, |(_, t)| t) {
                best = Some((&slot.id, tier));
            }
        }
        let Some((slot_id, tier)) = best else {
            return;
        };
        self.stronghold.tiers.insert(slot_id.clone(), tier - 1);
        // Work on the next tier is lost with the one it stood on.
        self.stronghold.projects.retain(|p| &p.slot != slot_id);
        events.push(event(StrongholdEvent::BuildingDamaged {
            slot_id: slot_id.clone(),
            tier: tier - 1,
        }));
    }
}
