// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ending encounters, rewards, and monsters joining a fight in progress.

use super::combatant::SimDice;
use super::{Participant, Simulation};
use crate::simulation::BodyPurse;
use acrux_domain::combat::loot::LootDrop;
use acrux_domain::combat::math::roll_initiative;
use acrux_domain::combat::turn::TurnResources;
use acrux_domain::conditions::end_combat;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::inventory::Inventory;
use acrux_domain::quest::QuestEvent;
use acrux_domain::types::EntityUid;
use acrux_protocol::combat::{CombatEvent, CombatOutcome, CombatSummary};
use std::collections::BTreeMap;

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
        let mut carried = if outcome == CombatOutcome::Victory {
            if let Some(flag) = encounter.defeat_flag {
                self.economy.flags.set(&flag, true);
            }
            self.reward(&dead, &mut summary)
        } else {
            BTreeMap::new()
        };
        for uid in dead {
            if let Some(monster) = self.combat.monsters.get(&uid) {
                self.quest_events.push(QuestEvent::MonsterKilled {
                    monster_id: monster.monster_id.clone(),
                });
            }
            self.remember_defeat(uid);
            self.combat.monsters.remove(&uid);
            self.actors.retain(|a| a.uid != uid);
            self.leave_body(uid, carried.remove(&uid).unwrap_or_default());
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

    /// Pays out a won fight. Experience always goes to the party. Coin, gems,
    /// and items go to the party too, unless the campaign has them carried on
    /// the bodies, in which case what each monster carried is returned.
    fn reward(
        &mut self,
        dead: &[EntityUid],
        summary: &mut CombatSummary,
    ) -> BTreeMap<EntityUid, LootDrop> {
        let mut total = LootDrop::default();
        let mut carried = BTreeMap::new();
        for uid in dead {
            let Some(runtime) = self.combat.monsters.get(uid) else {
                continue;
            };
            let Some(def) = self.rules.monsters.get(&runtime.monster_id) else {
                continue;
            };
            let mut drop = def.loot.roll(&mut SimDice(&mut self.rng));
            if self.search_bodies {
                total.experience = total.experience.saturating_add(drop.experience);
                drop.experience = 0;
                carried.insert(*uid, drop);
            } else {
                total.merge(drop);
            }
        }
        self.pay_party(total, summary);
        carried
    }

    fn pay_party(&mut self, total: LootDrop, summary: &mut CombatSummary) {
        summary.experience = total.experience;
        summary.gold = total.gold;
        summary.items.clone_from(&total.items);
        if let Some(party) = self.party.as_mut() {
            party.gold = party.gold.saturating_add(u64::from(total.gold));
            party.gems = party.gems.saturating_add(total.gems);
        }
        summary.level_ups = self
            .award_party_experience(total.experience)
            .into_iter()
            .map(|(uid, gain)| (uid, gain.level))
            .collect();
        let Some(party) = self.party.as_mut() else {
            return;
        };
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

    /// Leaves a slain monster where it fell as a body that can be searched.
    /// What it carried waits in the body's container.
    fn leave_body(&mut self, uid: EntityUid, carried: LootDrop) {
        let Some(target) = self.interactables.get_mut(&uid) else {
            return;
        };
        target.kind = InteractableKind::Body;
        target.name = format!("Body of {}", target.name);
        let mut contents = Inventory::default();
        for item in carried.items {
            // A body holds as many items as a backpack; a drop never nears that.
            if contents.add(item, 0).is_err() {
                break;
            }
        }
        self.economy.containers.insert(uid, contents);
        self.note_body(uid);
        self.bodies.insert(
            uid,
            BodyPurse {
                gold: carried.gold,
                gems: carried.gems,
            },
        );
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
        if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == uid) {
            actor.speed_mps = 0.0;
            actor.route = None;
        }
        if let Some(slot) = self.slot(&entry) {
            out.push(CombatEvent::Joined {
                slot,
                order_index: index,
            });
        }
    }
}
