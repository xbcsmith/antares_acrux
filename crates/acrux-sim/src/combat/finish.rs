// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ending encounters, rewards, and monsters joining a fight in progress.

use super::combatant::SimDice;
use super::{Participant, Simulation};
use acrux_domain::combat::loot::LootDrop;
use acrux_domain::combat::math::roll_initiative;
use acrux_domain::combat::turn::TurnResources;
use acrux_domain::conditions::end_combat;
use acrux_domain::progression::{ProgressionMode, award_experience};
use acrux_domain::types::EntityUid;
use acrux_protocol::combat::{CombatEvent, CombatOutcome, CombatSummary};
use rand::RngExt;

impl Simulation {
    /// Ends the encounter when one side is gone. Returns whether it ended.
    pub(crate) fn check_end(&mut self, out: &mut Vec<CombatEvent>) -> bool {
        let Some(encounter) = &self.combat.encounter else {
            return true;
        };
        let alive = |want_party: bool| {
            encounter.participants.iter().any(|(uid, p)| {
                p.is_party == want_party
                    && !p.fled
                    && self.combatant(*uid).is_some_and(|c| c.alive())
            })
        };
        let outcome = if !alive(true) {
            CombatOutcome::Defeat
        } else if !alive(false) {
            CombatOutcome::Victory
        } else {
            return false;
        };
        self.finish(outcome, out);
        true
    }

    /// Wraps up: rewards on victory, then back to exploration with all state
    /// (hit points, spell points, inventory, positions) already in place.
    pub(crate) fn finish(&mut self, outcome: CombatOutcome, out: &mut Vec<CombatEvent>) {
        let Some(encounter) = self.combat.encounter.take() else {
            return;
        };
        self.combat.maneuvers.clear();
        let mut summary = CombatSummary::default();
        let dead: Vec<EntityUid> = encounter
            .participants
            .iter()
            .filter(|(_, p)| !p.is_party)
            .map(|(uid, _)| *uid)
            .filter(|uid| self.combat.monsters.get(uid).is_some_and(|r| r.dead))
            .collect();
        if outcome == CombatOutcome::Victory {
            self.reward(&dead, &mut summary);
        }
        for uid in dead {
            self.remember_defeat(uid);
            self.combat.monsters.remove(&uid);
            self.actors.retain(|a| a.uid != uid);
            self.interactables.remove(&uid);
        }
        if let Some(party) = &mut self.party {
            for member in party.members_mut() {
                end_combat(&mut member.conditions);
            }
        }
        if outcome == CombatOutcome::Fled {
            self.combat.grace_secs = super::FLEE_GRACE_SECS;
        }
        out.push(CombatEvent::Ended {
            encounter_uid: encounter.uid,
            outcome,
            summary,
        });
    }

    fn reward(&mut self, dead: &[EntityUid], summary: &mut CombatSummary) {
        let mut total = LootDrop::default();
        for uid in dead {
            let Some(runtime) = self.combat.monsters.get(uid) else {
                continue;
            };
            let Some(def) = self.rules.monsters.get(&runtime.monster_id) else {
                continue;
            };
            total.merge(def.loot.roll(&mut SimDice(&mut self.rng)));
        }
        summary.experience = total.experience;
        summary.gold = total.gold;
        summary.items.clone_from(&total.items);
        let rules = self.rules.clone();
        let Some(party) = self.party.as_mut() else {
            return;
        };
        party.gold = party.gold.saturating_add(u64::from(total.gold));
        let living: Vec<EntityUid> = party
            .members()
            .iter()
            .filter(|m| m.hp > 0 && m.sheet.is_some())
            .map(|m| m.uid)
            .collect();
        let share = total.experience / u32::try_from(living.len().max(1)).unwrap_or(1);
        for member in party.members_mut() {
            if !living.contains(&member.uid) {
                continue;
            }
            let Some(sheet) = member.sheet.as_mut() else {
                continue;
            };
            let Some(class) = rules.classes.get(&sheet.class_id) else {
                continue;
            };
            let rng = &mut self.rng;
            let mut roll = |sides: u8| -> u8 {
                u8::try_from(rng.random_range(1..=u32::from(sides.max(1)))).unwrap_or(1)
            };
            if let Ok(gains) = award_experience(
                sheet,
                u64::from(share),
                ProgressionMode::Auto,
                class,
                &rules.levels,
                &mut roll,
            ) && let Some(last) = gains.last()
            {
                summary.level_ups.push((member.uid, last.level));
            }
            member.max_hp = u32::from(sheet.hp.base);
            member.hp = u32::from(sheet.hp.current);
        }
        for item in &total.items {
            let placed = party.members_mut().iter_mut().any(|m| {
                m.sheet
                    .as_mut()
                    .is_some_and(|s| s.inventory.add(item.clone(), 0).is_ok())
            });
            if !placed {
                summary.items.retain(|i| i != item);
            }
        }
    }

    /// Pulls roaming monsters into the fight once the party is within their
    /// perception radius, rolling their initiative into the order.
    pub(crate) fn check_reinforcements(&mut self, out: &mut Vec<CombatEvent>) {
        let Some(encounter) = &self.combat.encounter else {
            return;
        };
        let party: Vec<_> = encounter
            .participants
            .iter()
            .filter(|(_, p)| p.is_party)
            .filter_map(|(uid, _)| self.combatant(*uid))
            .filter(|c| c.alive())
            .map(|c| c.position)
            .collect();
        let joiners: Vec<EntityUid> = self
            .combat
            .monsters
            .iter()
            .filter(|(uid, r)| !r.dead && !encounter.participants.contains_key(uid))
            .filter(|(_, r)| {
                let radius = self
                    .rules
                    .monsters
                    .get(&r.monster_id)
                    .map_or(0.0, |d| d.perception_radius_m);
                radius > 0.0
            })
            .filter(|(uid, r)| {
                let radius = self
                    .rules
                    .monsters
                    .get(&r.monster_id)
                    .map_or(0.0, |d| d.perception_radius_m);
                self.combatant(**uid)
                    .is_some_and(|c| party.iter().any(|p| p.distance_xz(c.position) <= radius))
            })
            .map(|(uid, _)| *uid)
            .collect();
        for uid in joiners {
            self.join(uid, out);
        }
    }

    fn join(&mut self, uid: EntityUid, out: &mut Vec<CombatEvent>) {
        let Some(view) = self.combatant(uid) else {
            return;
        };
        let entry = roll_initiative(&mut SimDice(&mut self.rng), uid, view.speed);
        let Some(encounter) = self.combat.encounter.as_mut() else {
            return;
        };
        // Slot in among the combatants who have yet to act this round.
        let start = encounter.current + 1;
        let index = encounter
            .order
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, other)| other.total < entry.total)
            .map_or(encounter.order.len(), |(i, _)| i);
        encounter.order.insert(index, entry);
        encounter.participants.insert(
            uid,
            Participant {
                is_party: false,
                turn: TurnResources::new(0.0),
                fled: false,
            },
        );
        if let Some(slot) = self.slot(&entry) {
            out.push(CombatEvent::Joined {
                slot,
                order_index: index,
            });
        }
    }
}
