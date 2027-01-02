// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Gridless turn-based tactical combat inside the running world.
//!
//! An encounter starts where everyone already stands. Each combatant gets
//! movement in meters, an Action, a Bonus Action, and a Reaction every round.
//! Commands act for whoever holds the current turn; monster turns play
//! themselves out deterministically.

mod attack;
mod combatant;
mod finish;
mod maneuvers;
mod movement;
mod npc_switch;
mod spells;
mod turns;

#[cfg(test)]
mod tests;

pub use movement::MovePreview;

use crate::Simulation;
use crate::movement::MovementWorld;
use crate::simulation::rejected;
use acrux_domain::combat::math::InitiativeEntry;
use acrux_domain::combat::monster::Cooldowns;
use acrux_domain::combat::movement::SlopeRules;
use acrux_domain::combat::turn::TurnResources;
use acrux_domain::conditions::ActiveCondition;
use acrux_domain::npc::CombatEventType;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::combat::{CombatCommand, CombatEvent, InitiativeSlot};
use std::collections::BTreeMap;

/// Seconds after fleeing during which no new encounter starts on its own.
pub const FLEE_GRACE_SECS: f32 = 5.0;

/// One fighter in an encounter.
#[derive(Debug, Clone)]
pub(crate) struct Participant {
    pub(crate) is_party: bool,
    pub(crate) turn: TurnResources,
    pub(crate) fled: bool,
}

/// An ongoing encounter.
#[derive(Debug, Clone)]
pub(crate) struct Encounter {
    pub(crate) uid: EntityUid,
    pub(crate) round: u32,
    pub(crate) order: Vec<InitiativeEntry>,
    pub(crate) current: usize,
    pub(crate) participants: BTreeMap<EntityUid, Participant>,
    pub(crate) defeat_flag: Option<String>,
    pub(crate) combat_type: CombatEventType,
}

/// Combat stats of a bound monster actor.
#[derive(Debug, Clone)]
pub(crate) struct MonsterRuntime {
    pub(crate) monster_id: ContentId,
    pub(crate) hp: u32,
    pub(crate) conditions: Vec<ActiveCondition>,
    pub(crate) cooldowns: Cooldowns,
    pub(crate) dead: bool,
}

/// Combat state owned by the [`Simulation`].
#[derive(Debug, Clone, Default)]
pub(crate) struct CombatState {
    pub(crate) encounter: Option<Encounter>,
    pub(crate) monsters: BTreeMap<EntityUid, MonsterRuntime>,
    pub(crate) grace_secs: f32,
    pub(crate) slope: SlopeRules,
    pub(crate) maneuvers: maneuvers::ManeuverState,
}

impl CombatState {
    /// Whether `uid` is fighting in the current encounter.
    pub(crate) fn is_participant(&self, uid: EntityUid) -> bool {
        self.encounter
            .as_ref()
            .is_some_and(|e| e.participants.contains_key(&uid))
    }
}

impl Simulation {
    /// Whether the party is permitted to flee from the active encounter.
    ///
    /// Returns `false` when no combat is active or when the active encounter
    /// is a [`CombatEventType::Boss`] fight.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(!Simulation::new(1).can_flee());
    /// ```
    #[must_use]
    pub fn can_flee(&self) -> bool {
        self.combat
            .encounter
            .as_ref()
            .is_some_and(|e| e.combat_type.allows_flee())
    }

    /// Makes an ambient actor fight as the monster `monster_id` from
    /// `monsters.ron`. Returns `false` when the actor or the definition does
    /// not exist.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::{ContentId, EntityUid};
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let goblin = ContentId::new("goblin").expect("valid slug");
    /// assert!(!sim.bind_monster(EntityUid::new(), goblin));
    /// ```
    pub fn bind_monster(&mut self, uid: EntityUid, monster_id: ContentId) -> bool {
        let Some(def) = self.rules.monsters.get(&monster_id) else {
            return false;
        };
        if !self.actors.iter().any(|a| a.uid == uid) {
            return false;
        }
        let hp = u32::from(def.max_hp);
        self.combat
            .monsters
            .insert(uid, MonsterRuntime::new(monster_id, hp));
        true
    }

    /// Whether a tactical encounter is under way.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(!Simulation::new(1).combat_active());
    /// ```
    #[must_use]
    pub fn combat_active(&self) -> bool {
        self.combat.encounter.is_some()
    }

    /// Whose turn it is, while an encounter is under way.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).current_combatant().is_none());
    /// ```
    #[must_use]
    pub fn current_combatant(&self) -> Option<EntityUid> {
        let encounter = self.combat.encounter.as_ref()?;
        encounter.order.get(encounter.current).map(|e| e.uid)
    }

    /// The current round, from 1.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert_eq!(Simulation::new(1).combat_round(), None);
    /// ```
    #[must_use]
    pub fn combat_round(&self) -> Option<u32> {
        self.combat.encounter.as_ref().map(|e| e.round)
    }

    /// The initiative order of the current encounter.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).combat_order().is_empty());
    /// ```
    #[must_use]
    pub fn combat_order(&self) -> Vec<InitiativeSlot> {
        let Some(encounter) = &self.combat.encounter else {
            return Vec::new();
        };
        encounter
            .order
            .iter()
            .filter_map(|entry| self.slot(entry))
            .collect()
    }

    /// Remaining turn resources of a combatant.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).turn_resources(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn turn_resources(
        &self,
        uid: EntityUid,
    ) -> Option<acrux_domain::combat::turn::TurnResources> {
        self.combat
            .encounter
            .as_ref()?
            .participants
            .get(&uid)
            .map(|p| p.turn)
    }

    /// Current and maximum hit points of a party member or bound monster, for
    /// overhead plates.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).combatant_health(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn combatant_health(&self, uid: EntityUid) -> Option<(u32, u32)> {
        self.combatant(uid).map(|c| (c.hp, c.max_hp))
    }

    /// Where a party member or bound monster stands, for markers and plates.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).combatant_position(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn combatant_position(&self, uid: EntityUid) -> Option<acrux_domain::types::WorldPos> {
        self.combatant(uid).map(|c| c.position)
    }

    /// Melee reach rings to draw on the ground: every living combatant and its
    /// reach in meters.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).threat_rings().is_empty());
    /// ```
    #[must_use]
    pub fn threat_rings(&self) -> Vec<(EntityUid, f32)> {
        let Some(encounter) = &self.combat.encounter else {
            return Vec::new();
        };
        encounter
            .participants
            .iter()
            .filter(|(uid, p)| !p.fled && self.combatant(**uid).is_some_and(|c| c.alive()))
            .map(|(uid, _)| (*uid, self.melee_reach_m(*uid)))
            .collect()
    }

    pub(crate) fn slot(&self, entry: &InitiativeEntry) -> Option<InitiativeSlot> {
        let view = self.combatant(entry.uid)?;
        Some(InitiativeSlot {
            uid: entry.uid,
            name: view.name,
            initiative: entry.total,
            is_party: view.is_party,
        })
    }

    /// Handles one combat command.
    pub(crate) fn handle_combat(
        &mut self,
        command: CombatCommand,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let mut out = Vec::new();
        let result = match command {
            CombatCommand::Start { hostiles } => self.cmd_start(world, &hostiles, &mut out),
            other => self.cmd_turn(other, world, &mut out),
        };
        if let Err(reason) = result {
            events.push(rejected(&reason));
        }
        self.finish_combat_events(out, events);
    }

    /// Wraps combat events, adding movement notices existing listeners use.
    /// Time passing during an encounter: bystanders keep living and may join.
    pub(crate) fn advance_combat(
        &mut self,
        dt: f32,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        self.velocities.clear();
        self.advance_actors(dt, world, events);
        let mut out = Vec::new();
        self.check_reinforcements(&mut out);
        self.finish_combat_events(out, events);
    }

    pub(crate) fn finish_combat_events(&self, out: Vec<CombatEvent>, events: &mut Vec<GameEvent>) {
        for event in out {
            if let CombatEvent::Moved { uid, path, .. } = &event
                && let Some(last) = path.last()
            {
                events.push(GameEvent::EntityMoved {
                    entity_uid: *uid,
                    position: *last,
                });
            }
            events.push(GameEvent::Combat(event));
        }
    }

    fn cmd_turn(
        &mut self,
        command: CombatCommand,
        world: &dyn MovementWorld,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let actor = self.player_turn()?;
        let result = match command {
            CombatCommand::Move { target } => self.walk_to(world, actor, target, out),
            CombatCommand::Dash => self.cmd_dash(actor, out),
            CombatCommand::Disengage => self.cmd_disengage(actor, out),
            CombatCommand::Attack { target_uid } => self.cmd_attack(world, actor, target_uid, out),
            CombatCommand::CastSpell {
                spell_id,
                aim,
                metamagic,
            } => self.cmd_cast(world, actor, &spell_id, aim, &metamagic, out),
            CombatCommand::UseManeuver {
                maneuver,
                target_uid,
            } => self.cmd_maneuver(world, actor, maneuver, target_uid, out),
            CombatCommand::ToggleStance { maneuver } => self.cmd_stance(actor, maneuver, out),
            CombatCommand::UseItem {
                inventory_index,
                target_uid,
            } => self.cmd_use_item(actor, inventory_index, target_uid, out),
            CombatCommand::EndTurn => {
                self.end_turn(world, out);
                return Ok(());
            }
            CombatCommand::Flee => self.cmd_flee(actor, out),
            CombatCommand::Start { .. } => return Ok(()),
        };
        if self.combat_active()
            && self.current_combatant() == Some(actor)
            && self
                .combatant(actor)
                .is_none_or(|c| !c.alive() || c.mods.incapacitated)
        {
            self.end_turn(world, out);
        }
        result
    }

    /// The party member whose turn it is, or why nobody may act.
    fn player_turn(&self) -> Result<EntityUid, String> {
        let uid = self
            .current_combatant()
            .ok_or_else(|| "there is no combat".to_string())?;
        let is_party = self
            .combat
            .encounter
            .as_ref()
            .and_then(|e| e.participants.get(&uid))
            .is_some_and(|p| p.is_party);
        if is_party {
            Ok(uid)
        } else {
            Err("it is not a party member's turn".to_string())
        }
    }

    fn cmd_dash(&mut self, actor: EntityUid, out: &mut Vec<CombatEvent>) -> Result<(), String> {
        let turn = self.turn_mut(actor)?;
        turn.dash(acrux_domain::tactics::ActionCost::Action)
            .map_err(|e| e.to_string())?;
        self.push_resources(actor, out);
        Ok(())
    }

    fn cmd_disengage(
        &mut self,
        actor: EntityUid,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let turn = self.turn_mut(actor)?;
        turn.disengage(acrux_domain::tactics::ActionCost::Action)
            .map_err(|e| e.to_string())?;
        self.push_resources(actor, out);
        Ok(())
    }

    pub(crate) fn turn_mut(&mut self, uid: EntityUid) -> Result<&mut TurnResources, String> {
        self.combat
            .encounter
            .as_mut()
            .and_then(|e| e.participants.get_mut(&uid))
            .map(|p| &mut p.turn)
            .ok_or_else(|| "that creature is not in the encounter".to_string())
    }

    pub(crate) fn push_resources(&self, uid: EntityUid, out: &mut Vec<CombatEvent>) {
        if let Some(turn) = self.turn_resources(uid) {
            out.push(CombatEvent::ResourcesChanged {
                uid,
                movement_remaining_m: turn.remaining_movement_m(),
                action: turn.action,
                bonus_action: turn.bonus_action,
                reaction: turn.reaction,
            });
        }
    }
}
