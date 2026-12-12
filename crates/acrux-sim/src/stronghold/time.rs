// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What `GameTime` does to the stronghold. It runs after every command, so any
//! way of passing time (walking, resting, inns, fighting) is covered.

use super::{day_of, event};
use crate::Simulation;
use crate::movement::MovementWorld;
use acrux_domain::stronghold::{MINUTES_PER_DAY, StrongholdDefinition, total_minutes};
use acrux_domain::types::WorldPos;
use acrux_protocol::GameEvent;
use acrux_protocol::stronghold::StrongholdEvent;
use rand::RngExt;

/// How far beyond a building pad people are set down.
const SITE_CLEARANCE_M: f32 = 0.6;

impl Simulation {
    /// Applies everything that has come due, then starts a pending siege if
    /// the party is at the keep.
    pub(crate) fn stronghold_tick(
        &mut self,
        advancing: bool,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(def) = rules.stronghold.as_ref() else {
            return;
        };
        if !self.stronghold.founded {
            return;
        }
        let before = self
            .stronghold
            .stats(def, &self.rules.levels.system.modifier);
        let now = total_minutes(self.time);
        let first_new = events.len();
        while self.stronghold.last_processed_day < self.time.day {
            let day = self.stronghold.last_processed_day + 1;
            // Work finished before this day began counts towards its income.
            self.complete_due(def, u64::from(day - 1) * MINUTES_PER_DAY, events);
            self.process_day(def, day, events);
            self.stronghold.last_processed_day = day;
        }
        self.complete_due(def, now, events);
        if self.at_stronghold() {
            self.clear_building_sites(def, world, first_new, events);
        }
        if advancing {
            self.engage_siege(def, world, events);
        }
        let stats = self
            .stronghold
            .stats(def, &self.rules.levels.system.modifier);
        if stats != before {
            events.push(event(StrongholdEvent::StatsChanged { stats }));
        }
    }

    /// Moves anyone standing where a building has just risen to the edge of
    /// its pad, so the new walls do not close around them.
    fn clear_building_sites(
        &mut self,
        def: &StrongholdDefinition,
        world: &dyn MovementWorld,
        first_new: usize,
        events: &mut Vec<GameEvent>,
    ) {
        let built: Vec<_> = events[first_new..]
            .iter()
            .filter_map(|e| match e {
                GameEvent::Stronghold(StrongholdEvent::ConstructionCompleted {
                    slot_id, ..
                }) => def.slot(slot_id),
                _ => None,
            })
            .collect();
        for slot in built {
            let members = self.party.iter().flat_map(|p| p.members());
            let inside: Vec<_> = members
                .map(|m| (m.uid, m.position))
                .chain(self.actors.iter().map(|a| (a.uid, a.position)))
                .filter_map(|(uid, at)| {
                    let (x, z) = (at.x() - slot.position.x(), at.z() - slot.position.z());
                    let distance = x.hypot(z);
                    if distance >= slot.pad_radius_m {
                        return None;
                    }
                    // Dead center has no outward direction; use +Z.
                    let (x, z) = if distance > 1e-3 {
                        (x / distance, z / distance)
                    } else {
                        (0.0, 1.0)
                    };
                    let reach = slot.pad_radius_m + SITE_CLEARANCE_M;
                    let edge = WorldPos::from_xyz(
                        slot.position.x() + x * reach,
                        slot.position.y(),
                        slot.position.z() + z * reach,
                    );
                    Some((uid, world.project_to_nav(edge).unwrap_or(edge)))
                })
                .collect();
            for (uid, position) in inside {
                self.orders.remove(&uid);
                if let Some(member) = self
                    .party
                    .as_mut()
                    .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == uid))
                {
                    member.position = position;
                }
                if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == uid) {
                    actor.position = position;
                    actor.route = None;
                    if let Some(interactable) = self.interactables.get_mut(&uid) {
                        interactable.position = position;
                    }
                }
                events.push(GameEvent::EntityMoved {
                    entity_uid: uid,
                    position,
                });
            }
        }
    }

    fn process_day(&mut self, def: &StrongholdDefinition, day: u32, events: &mut Vec<GameEvent>) {
        let income = self
            .stronghold
            .daily_income(def, day, &self.rules.levels.system.modifier);
        let upkeep = self.stronghold.daily_upkeep(def);
        let resources = self.stronghold.daily_resources(def);
        let state = &mut self.stronghold;
        state.treasury = state.treasury.saturating_add(income);
        let paid = upkeep.min(state.treasury);
        state.treasury -= paid;
        state.in_arrears = paid < upkeep;
        for (id, amount) in resources {
            let held = state.resources.entry(id).or_insert(0);
            *held = held.saturating_add(amount);
        }
        let signed = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        if income > 0 {
            state.record(day, "Income", signed(income));
        }
        if upkeep > 0 {
            let note = if state.in_arrears {
                "Upkeep (in arrears)"
            } else {
                "Upkeep"
            };
            state.record(day, note, -signed(paid));
        }
        events.push(event(StrongholdEvent::DayProcessed {
            day,
            income,
            upkeep,
            in_arrears: state.in_arrears,
        }));
        events.push(self.treasury_event());
        self.resolve_overdue_siege(def, day, events);
        self.schedule_siege(def, day, events);
    }

    /// Finishes construction, research, and missions due by `limit`.
    fn complete_due(
        &mut self,
        def: &StrongholdDefinition,
        limit: u64,
        events: &mut Vec<GameEvent>,
    ) {
        let (done, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.stronghold.projects)
            .into_iter()
            .partition(|p| p.complete_at <= limit);
        self.stronghold.projects = left;
        for project in done {
            self.stronghold
                .tiers
                .insert(project.slot.clone(), project.tier);
            let name = def
                .slot(&project.slot)
                .and_then(|s| s.tier(project.tier))
                .map_or_else(|| project.slot.to_string(), |t| t.name.clone());
            let day = day_of(project.complete_at);
            self.stronghold.record(day, format!("Finished {name}"), 0);
            events.push(event(StrongholdEvent::ConstructionCompleted {
                slot_id: project.slot,
                tier: project.tier,
            }));
        }
        self.complete_research(def, limit, events);
        self.complete_missions(def, limit, events);
    }

    fn complete_research(
        &mut self,
        def: &StrongholdDefinition,
        limit: u64,
        events: &mut Vec<GameEvent>,
    ) {
        while self
            .stronghold
            .research
            .first()
            .is_some_and(|o| o.complete_at <= limit)
        {
            let order = self.stronghold.research.remove(0);
            let Some(recipe) = def.recipe(&order.recipe_id) else {
                continue;
            };
            let goods = std::iter::repeat_n(recipe.item_id.clone(), recipe.quantity as usize);
            self.stronghold.stash.extend(goods);
            let day = day_of(order.complete_at);
            self.stronghold
                .record(day, format!("Finished {}", recipe.name), 0);
            events.push(event(StrongholdEvent::ResearchCompleted {
                recipe_id: order.recipe_id,
                item_id: recipe.item_id.clone(),
                quantity: recipe.quantity,
            }));
        }
    }

    fn complete_missions(
        &mut self,
        def: &StrongholdDefinition,
        limit: u64,
        events: &mut Vec<GameEvent>,
    ) {
        let (done, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.stronghold.missions)
            .into_iter()
            .partition(|m| m.complete_at <= limit);
        self.stronghold.missions = left;
        for active in done {
            let Some(mission) = def.mission(&active.mission_id) else {
                continue;
            };
            let rating = self.stronghold.rating(
                def,
                &active.agent,
                mission.role,
                &self.rules.levels.system.modifier,
            );
            let roll: u32 = self.rng.random_range(1..=20);
            let success = roll + rating >= mission.difficulty;
            let day = day_of(active.complete_at);
            if success {
                self.stronghold.grant(&mission.rewards);
                self.stronghold
                    .completed_missions
                    .insert(active.mission_id.clone());
                for flag in &mission.rewards.flags {
                    self.economy.flags.set(flag, true);
                }
                let gold = i64::from(mission.rewards.gold);
                self.stronghold
                    .record(day, format!("{} succeeded", mission.name), gold);
            } else {
                let lost = u64::from(mission.failure_gold_loss).min(self.stronghold.treasury);
                self.stronghold.treasury -= lost;
                self.stronghold.record(
                    day,
                    format!("{} failed", mission.name),
                    -i64::try_from(lost).unwrap_or(i64::MAX),
                );
            }
            events.push(event(StrongholdEvent::MissionResolved {
                mission_id: active.mission_id,
                agent: active.agent,
                success,
            }));
            events.push(self.treasury_event());
        }
    }
}
