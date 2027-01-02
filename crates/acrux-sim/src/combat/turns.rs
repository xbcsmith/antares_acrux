// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Starting and ending encounters, turn order, monster turns, reinforcements,
//! and rewards.

use super::attack::in_range;
use super::combatant::{AttackProfile, SimDice};
use super::{Encounter, Participant, Simulation};
use crate::movement::MovementWorld;
use crate::simulation::rejected;
use acrux_domain::ai::AlertState;
use acrux_domain::combat::math::{roll_initiative, sort_initiative};
use acrux_domain::combat::turn::{TurnResources, movement_budget_m};
use acrux_domain::npc::CombatEventType;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameEvent;
use acrux_protocol::combat::{CombatEvent, SpellAim};

/// Upper bound on turns processed in one command, as a runaway guard.
const MAX_TURNS_PER_STEP: usize = 4096;

impl Simulation {
    /// Starts an encounter with the given hostiles, or every hostile monster
    /// when `hostiles` is empty.
    pub(crate) fn cmd_start(
        &mut self,
        world: &dyn MovementWorld,
        hostiles: &[EntityUid],
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        if self.combat_active() {
            return Err("a fight is already under way".to_string());
        }
        let foes: Vec<EntityUid> = if hostiles.is_empty() {
            self.actors
                .iter()
                .filter(|a| a.awareness.alert == AlertState::Hostile)
                .map(|a| a.uid)
                .filter(|uid| self.monster_alive(*uid))
                .collect()
        } else {
            hostiles
                .iter()
                .copied()
                .filter(|uid| self.monster_alive(*uid))
                .collect()
        };
        if foes.is_empty() {
            return Err("there is nobody to fight".to_string());
        }
        let party: Vec<EntityUid> = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .filter(|m| m.hp > 0)
            .map(|m| m.uid)
            .collect();
        if party.is_empty() {
            return Err("nobody in the party can fight".to_string());
        }
        self.combat.maneuvers.clear();
        // Everyone stops where they are.
        self.orders.clear();
        self.steer = [0.0; 2];
        self.velocities.clear();
        for actor in &mut self.actors {
            if foes.contains(&actor.uid) {
                actor.speed_mps = 0.0;
                actor.route = None;
            }
        }
        let mut entries = Vec::new();
        let mut participants = std::collections::BTreeMap::new();
        for (uid, is_party) in party
            .into_iter()
            .map(|u| (u, true))
            .chain(foes.into_iter().map(|u| (u, false)))
        {
            let Some(view) = self.combatant(uid) else {
                continue;
            };
            let mut entry = roll_initiative(&mut SimDice(&mut self.rng), uid, view.speed);
            entry.total += self.feat_initiative(uid);
            entries.push(entry);
            participants.insert(
                uid,
                Participant {
                    is_party,
                    turn: TurnResources::new(0.0),
                    fled: false,
                },
            );
        }
        sort_initiative(&mut entries);
        let encounter_uid = EntityUid::new();
        let order = entries.iter().filter_map(|e| self.slot(e)).collect();
        self.combat.encounter = Some(Encounter {
            uid: encounter_uid,
            round: 1,
            order: entries,
            current: 0,
            participants,
            defeat_flag: None,
            combat_type: CombatEventType::Normal,
        });
        out.push(CombatEvent::Started {
            encounter_uid,
            order,
        });
        out.push(CombatEvent::RoundStarted { round: 1 });
        self.begin_turn(out);
        self.run_until_player(world, out);
        Ok(())
    }

    pub(crate) fn monster_alive(&self, uid: EntityUid) -> bool {
        self.combat
            .monsters
            .get(&uid)
            .is_some_and(|r| !r.dead && r.hp > 0)
    }

    /// Starts the fight the party asked for by attacking a monster.
    pub(crate) fn start_ordered_attack(
        &mut self,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(target) = self.ordered_attack.take() else {
            return;
        };
        // Perception may have started the same fight earlier in this step.
        if self.combat_active() {
            return;
        }
        let mut out = Vec::new();
        match self.cmd_start(world, &[target], &mut out) {
            Ok(()) => self.finish_combat_events(out, events),
            Err(reason) => events.push(rejected(&reason)),
        }
    }

    /// Detects the start of combat from hostile monsters during exploration.
    pub(crate) fn detect_combat(
        &mut self,
        world: &dyn MovementWorld,
        dt: f32,
        events: &mut Vec<GameEvent>,
    ) {
        self.combat.grace_secs = (self.combat.grace_secs - dt).max(0.0);
        if self.combat_active() || self.combat.grace_secs > 0.0 {
            return;
        }
        let mut out = Vec::new();
        // Having nobody to fight is the normal case, not an error.
        if self.cmd_start(world, &[], &mut out).is_ok() {
            self.finish_combat_events(out, events);
        }
    }

    /// Begins the current combatant's turn.
    pub(crate) fn begin_turn(&mut self, out: &mut Vec<CombatEvent>) {
        let Some(uid) = self.current_combatant() else {
            return;
        };
        let Some(view) = self.combatant(uid) else {
            return;
        };
        let budget = movement_budget_m(
            view.movement_base_m,
            view.speed,
            view.mods.movement_multiplier,
        );
        let round = self.combat.encounter.as_ref().map_or(1, |e| e.round);
        if let Ok(turn) = self.turn_mut(uid) {
            turn.start_turn(budget);
        }
        let regeneration = self
            .combat
            .monsters
            .get(&uid)
            .and_then(|r| self.rules.monsters.get(&r.monster_id))
            .map_or(0, |d| u32::from(d.regeneration));
        if regeneration > 0 && view.alive() {
            self.heal(uid, regeneration, out);
        }
        out.push(CombatEvent::TurnStarted {
            uid,
            round,
            movement_budget_m: budget,
        });
        self.push_resources(uid, out);
    }

    /// Ends the current turn on a player's request and plays on.
    pub(crate) fn end_turn(&mut self, world: &dyn MovementWorld, out: &mut Vec<CombatEvent>) {
        self.advance_turn(out);
        if self.combat_active() {
            self.begin_turn(out);
            self.run_until_player(world, out);
        }
    }

    /// Plays monster turns and skips the incapacitated until a party member
    /// must choose.
    fn run_until_player(&mut self, world: &dyn MovementWorld, out: &mut Vec<CombatEvent>) {
        for _ in 0..MAX_TURNS_PER_STEP {
            let Some(uid) = self.current_combatant() else {
                return;
            };
            let Some(view) = self.combatant(uid) else {
                return;
            };
            let capable = view.alive() && !view.mods.incapacitated;
            if capable && view.is_party {
                return;
            }
            if capable {
                self.monster_turn(world, uid, out);
                if !self.combat_active() {
                    return;
                }
            }
            self.advance_turn(out);
            if !self.combat_active() {
                return;
            }
            self.begin_turn(out);
        }
    }

    /// Closes the current turn and moves to the next living combatant.
    fn advance_turn(&mut self, out: &mut Vec<CombatEvent>) {
        let Some(uid) = self.current_combatant() else {
            return;
        };
        out.push(CombatEvent::TurnEnded { uid });
        if let Ok(turn) = self.turn_mut(uid) {
            turn.end_turn();
        }
        self.tick_conditions(uid, out);
        if self.check_end(out) {
            return;
        }
        let Some(encounter) = self.combat.encounter.as_ref() else {
            return;
        };
        let (len, mut index, mut round) =
            (encounter.order.len(), encounter.current, encounter.round);
        for _ in 0..=len {
            index += 1;
            if index >= len {
                index = 0;
                round += 1;
                for runtime in self.combat.monsters.values_mut() {
                    runtime.cooldowns.tick_round();
                }
                self.combat.maneuvers.tick_round();
                // Combat conditions count in rounds, so only the clock moves.
                let spent = self.rules.levels.system.time.combat_seconds_per_round;
                self.time.advance_seconds(spent);
                out.push(CombatEvent::RoundStarted { round });
            }
            let next = self
                .combat
                .encounter
                .as_ref()
                .and_then(|e| e.order.get(index))
                .map(|e| e.uid);
            let usable = next.is_some_and(|n| {
                let fled = self
                    .combat
                    .encounter
                    .as_ref()
                    .and_then(|e| e.participants.get(&n))
                    .is_none_or(|p| p.fled);
                !fled && self.combatant(n).is_some_and(|c| c.alive())
            });
            if usable {
                break;
            }
        }
        if let Some(encounter) = self.combat.encounter.as_mut() {
            encounter.current = index;
            encounter.round = round;
        }
    }

    /// Applies damage and healing over time and expires conditions.
    fn tick_conditions(&mut self, uid: EntityUid, out: &mut Vec<CombatEvent>) {
        let Some(view) = self.combatant(uid) else {
            return;
        };
        if !view.alive() {
            return;
        }
        let rules = self.rules.clone();
        let Some(list) = self.conditions_mut(uid) else {
            return;
        };
        let mut active = std::mem::take(list);
        let tick = rules
            .conditions
            .tick_round(&mut active, &mut SimDice(&mut self.rng));
        if let Some(list) = self.conditions_mut(uid) {
            *list = active;
        }
        let damage: u32 = tick
            .damage
            .iter()
            .map(|(kind, amount)| {
                acrux_domain::combat::math::apply_resistance(
                    *amount,
                    view.resistances.percent(*kind),
                )
            })
            .sum();
        if damage > 0 || tick.healing > 0 {
            out.push(CombatEvent::OverTime {
                uid,
                damage,
                healing: tick.healing,
            });
            self.heal(uid, tick.healing, out);
            self.damage(uid, damage, out);
        }
        for condition_id in tick.expired {
            out.push(CombatEvent::ConditionChanged {
                uid,
                condition_id,
                applied: false,
            });
        }
    }

    /// Plays one monster turn: flee, cast, strike, or close the distance.
    fn monster_turn(
        &mut self,
        world: &dyn MovementWorld,
        uid: EntityUid,
        out: &mut Vec<CombatEvent>,
    ) {
        let rules = self.rules.clone();
        let Some(runtime) = self.combat.monsters.get(&uid) else {
            return;
        };
        let Some(def) = rules.monsters.get(&runtime.monster_id) else {
            return;
        };
        let Some(view) = self.combatant(uid) else {
            return;
        };
        if def.flee_below_percent > 0
            && view.hp * 100 < view.max_hp * u32::from(def.flee_below_percent)
        {
            if let Some(encounter) = self.combat.encounter.as_mut()
                && let Some(p) = encounter.participants.get_mut(&uid)
            {
                p.fled = true;
            }
            out.push(CombatEvent::ActorFled { uid });
            self.check_end(out);
            return;
        }
        for _ in 0..3 {
            let Some(me) = self.combatant(uid) else {
                return;
            };
            if !me.alive() || me.mods.incapacitated {
                return;
            }
            let Some(foe) = self.nearest_enemy(&me) else {
                return;
            };
            let distance = me.position.distance(foe.position);
            let cooldowns = self
                .combat
                .monsters
                .get(&uid)
                .map(|r| r.cooldowns.clone())
                .unwrap_or_default();
            if self.turn_resources(uid).is_some_and(|t| t.action) {
                for spell in &def.spells {
                    let Some(known) = rules.spells.get(&spell.spell_id) else {
                        continue;
                    };
                    if cooldowns.is_ready(known.id.as_str()) && known.range_m >= distance {
                        let aim = SpellAim::Entity(foe.uid);
                        if self
                            .cast_spell_resolved(world, uid, known, aim, out)
                            .is_ok()
                        {
                            if let Some(r) = self.combat.monsters.get_mut(&uid) {
                                r.cooldowns.start(known.id.as_str(), spell.cooldown_rounds);
                            }
                            self.check_end(out);
                            return;
                        }
                    }
                }
                if let Some(attack) = def.choose_attack(distance, &cooldowns) {
                    let profile = AttackProfile::from_monster(attack);
                    if in_range(&me, &foe, &profile) {
                        let done = if profile.aoe.is_some() {
                            self.area_attack(uid, foe.uid, &profile, out)
                        } else {
                            self.strike(world, uid, foe.uid, &profile, out)
                        };
                        if done.is_ok() {
                            if let Ok(turn) = self.turn_mut(uid) {
                                // The action was checked as available above.
                                turn.action = false;
                            }
                            if let Some(r) = self.combat.monsters.get_mut(&uid) {
                                r.cooldowns
                                    .start(profile.name.clone(), profile.cooldown_rounds);
                            }
                            self.push_resources(uid, out);
                            self.check_end(out);
                            return;
                        }
                    }
                }
            }
            // Close in to the reach of the monster's best attack.
            let stop = def
                .attacks
                .iter()
                .map(|a| AttackProfile::from_monster(a).max_distance_m())
                .fold(0.0_f32, f32::max)
                .mul_add(0.8, 0.0)
                .max(0.5);
            let dx = foe.position.x() - me.position.x();
            let dz = foe.position.z() - me.position.z();
            let length = dx.hypot(dz).max(f32::EPSILON);
            let keep = stop.min(length);
            let goal = acrux_domain::types::WorldPos::from_xyz(
                foe.position.x() - dx / length * keep,
                foe.position.y(),
                foe.position.z() - dz / length * keep,
            );
            let before = me.position;
            if self.walk_to(world, uid, goal, out).is_err()
                || self.combatant(uid).is_none_or(|c| c.position == before)
                || !self.combat_active()
            {
                return;
            }
        }
    }

    fn nearest_enemy(
        &self,
        me: &super::combatant::Combatant,
    ) -> Option<super::combatant::Combatant> {
        let encounter = self.combat.encounter.as_ref()?;
        encounter
            .participants
            .iter()
            .filter(|(_, p)| p.is_party != me.is_party && !p.fled)
            .filter_map(|(uid, _)| self.combatant(*uid))
            .filter(super::combatant::Combatant::alive)
            .min_by(|a, b| {
                me.position
                    .distance_xz(a.position)
                    .total_cmp(&me.position.distance_xz(b.position))
                    .then(a.uid.cmp(&b.uid))
            })
    }
}
