// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Feat maneuvers in combat: power attack, knockdown, cleave, sneak attack,
//! and the defensive stance.
//!
//! Every attack maneuver is one command that makes a weapon attack with the
//! maneuver's modifiers (`ManeuverKind::profile`). It costs the maneuver's
//! action cost, or the weapon's own when the maneuver is free. The stance is
//! a toggle that costs a Bonus Action to enter and nothing to leave, and lasts
//! until toggled off or the encounter ends.

use super::Simulation;
use super::attack::in_range;
use super::combatant::Combatant;
use crate::movement::MovementWorld;
use acrux_domain::feats::ManeuverKind;
use acrux_domain::tactics::ActionCost;
use acrux_domain::types::{DiceRoll, EntityUid};
use acrux_protocol::combat::CombatEvent;
use std::collections::BTreeSet;

/// Rounds a condition from a maneuver lasts.
const MANEUVER_CONDITION_ROUNDS: u16 = 2;
/// Faces of each sneak attack die.
const SNEAK_DIE_SIDES: u8 = 6;

/// Cooldowns and active stances of the current encounter.
#[derive(Debug, Clone, Default)]
pub(crate) struct ManeuverState {
    cooldowns: Vec<(EntityUid, ManeuverKind, u8)>,
    /// Combatants in a defensive stance.
    pub(crate) stances: BTreeSet<EntityUid>,
}

impl ManeuverState {
    /// Rounds before `uid` may use `kind` again.
    fn remaining(&self, uid: EntityUid, kind: ManeuverKind) -> u8 {
        self.cooldowns
            .iter()
            .find(|(u, k, _)| *u == uid && *k == kind)
            .map_or(0, |(_, _, rounds)| *rounds)
    }

    fn start(&mut self, uid: EntityUid, kind: ManeuverKind, rounds: u8) {
        if rounds == 0 {
            return;
        }
        self.cooldowns
            .retain(|(u, k, _)| !(*u == uid && *k == kind));
        self.cooldowns.push((uid, kind, rounds));
    }

    /// A new round began: every cooldown drops by one.
    pub(crate) fn tick_round(&mut self) {
        for (_, _, rounds) in &mut self.cooldowns {
            *rounds = rounds.saturating_sub(1);
        }
        self.cooldowns.retain(|(_, _, rounds)| *rounds > 0);
    }

    /// Forgets everything; called when an encounter starts or ends.
    pub(crate) fn clear(&mut self) {
        self.cooldowns.clear();
        self.stances.clear();
    }
}

impl Simulation {
    /// The condition a known maneuver applies, when the character holds a feat
    /// for it. The outer `None` means the maneuver is not known.
    fn known_maneuver(
        &self,
        actor: EntityUid,
        maneuver: ManeuverKind,
    ) -> Result<Option<acrux_domain::types::ContentId>, String> {
        let sheet = self
            .party
            .as_ref()
            .and_then(|p| p.member(actor))
            .and_then(|m| m.sheet.as_ref())
            .ok_or("that member has no feats")?;
        self.rules
            .feats
            .maneuvers_known(sheet)
            .into_iter()
            .find(|known| known.kind == maneuver)
            .map(|known| known.condition)
            .ok_or_else(|| format!("{} does not know {maneuver:?}", sheet.name))
    }

    /// Whether an ally of `a` stands within reach of `t` on its far side.
    ///
    /// Flanked means a living ally (not the attacker) is within its own melee
    /// reach of the target and the attacker and ally lie on opposite sides of
    /// it (the angle between them as seen from the target exceeds 90 degrees).
    pub(crate) fn is_flanked(&self, a: &Combatant, t: &Combatant) -> bool {
        let Some(encounter) = self.combat.encounter.as_ref() else {
            return false;
        };
        encounter
            .participants
            .iter()
            .filter(|(uid, p)| **uid != a.uid && p.is_party == a.is_party && !p.fled)
            .filter_map(|(uid, _)| self.combatant(*uid))
            .filter(Combatant::alive)
            .any(|ally| {
                let reach = self.melee_reach_m(ally.uid) + t.radius_m;
                let dot = (a.position.x() - t.position.x()) * (ally.position.x() - t.position.x())
                    + (a.position.z() - t.position.z()) * (ally.position.z() - t.position.z());
                ally.position.distance_xz(t.position) <= reach && dot < 0.0
            })
    }

    /// The nearest other enemy within the attacker's reach and adjacent to
    /// the primary target.
    fn cleave_victim(
        &self,
        a: &Combatant,
        primary: &Combatant,
        profile: &super::combatant::AttackProfile,
    ) -> Option<EntityUid> {
        let encounter = self.combat.encounter.as_ref()?;
        encounter
            .participants
            .iter()
            .filter(|(uid, p)| **uid != primary.uid && p.is_party != a.is_party && !p.fled)
            .filter_map(|(uid, _)| self.combatant(*uid))
            .filter(|c| {
                c.alive()
                    && in_range(a, c, profile)
                    && primary.position.distance_xz(c.position) <= profile.reach_m + c.radius_m
            })
            .min_by(|x, y| {
                primary
                    .position
                    .distance_xz(x.position)
                    .total_cmp(&primary.position.distance_xz(y.position))
                    .then(x.uid.cmp(&y.uid))
            })
            .map(|c| c.uid)
    }

    /// Makes an attack with a feat maneuver.
    pub(crate) fn cmd_maneuver(
        &mut self,
        world: &dyn MovementWorld,
        actor: EntityUid,
        maneuver: ManeuverKind,
        target_uid: Option<EntityUid>,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        if maneuver == ManeuverKind::DefensiveStance {
            return Err("a stance is switched with ToggleStance".to_string());
        }
        let condition = self.known_maneuver(actor, maneuver)?;
        let target_uid = target_uid.ok_or("that maneuver needs a target")?;
        if !self.opposed(actor, target_uid) {
            return Err("that is not an enemy".to_string());
        }
        let a = self.combatant(actor).ok_or("unknown attacker")?;
        let t = self.combatant(target_uid).ok_or("unknown target")?;
        if !t.alive() {
            return Err("that enemy is already down".to_string());
        }
        if a.mods.incapacitated {
            return Err("you cannot act".to_string());
        }
        if self.combat.maneuvers.remaining(actor, maneuver) > 0 {
            return Err(format!("{maneuver:?} is on cooldown"));
        }
        let rules = maneuver.profile();
        let mut profile = self
            .party_attack(actor)
            .ok_or("that member cannot attack")?;
        let cost = if rules.action_cost == ActionCost::Free {
            profile.action_cost
        } else {
            rules.action_cost
        };
        if !self.turn_mut(actor)?.can_spend(cost) {
            return Err("no action left".to_string());
        }
        profile.attack_bonus += rules.attack_modifier;
        profile.damage_bonus += rules.damage_bonus;
        if !in_range(&a, &t, &profile) {
            return Err("the target is out of reach".to_string());
        }
        let sneak = if rules.sneak_dice > 0 {
            if !(self.is_flanked(&a, &t) || self.has_condition(target_uid)) {
                return Err("the target is neither flanked nor afflicted".to_string());
            }
            Some(DiceRoll::new(rules.sneak_dice, SNEAK_DIE_SIDES, 0))
        } else {
            None
        };
        let extra = if rules.extra_targets > 0 {
            self.cleave_victim(&a, &t, &profile)
        } else {
            None
        };

        let mut attack = Vec::new();
        let hit = self.strike_with(world, actor, target_uid, &profile, sneak, &mut attack)?;
        out.push(CombatEvent::ManeuverUsed {
            uid: actor,
            maneuver,
            target: Some(target_uid),
        });
        out.append(&mut attack);
        if hit
            && rules.applies_condition
            && let Some(condition) = &condition
            && self.combatant(target_uid).is_some_and(|c| c.alive())
        {
            self.inflict(target_uid, condition, MANEUVER_CONDITION_ROUNDS, out);
        }
        if let Some(extra) = extra {
            // A wall between the two simply wastes the swing.
            let mut swing = Vec::new();
            if self
                .strike_with(world, actor, extra, &profile, None, &mut swing)
                .is_ok()
            {
                out.push(CombatEvent::ManeuverUsed {
                    uid: actor,
                    maneuver,
                    target: Some(extra),
                });
                out.append(&mut swing);
            }
        }
        self.turn_mut(actor)?
            .spend(cost)
            .map_err(|e| e.to_string())?;
        self.combat
            .maneuvers
            .start(actor, maneuver, rules.cooldown_rounds);
        self.push_resources(actor, out);
        self.check_end(out);
        Ok(())
    }

    /// Switches the defensive stance on or off.
    pub(crate) fn cmd_stance(
        &mut self,
        actor: EntityUid,
        maneuver: ManeuverKind,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        if maneuver != ManeuverKind::DefensiveStance {
            return Err(format!("{maneuver:?} is not a stance"));
        }
        self.known_maneuver(actor, maneuver)?;
        let active = if self.combat.maneuvers.stances.remove(&actor) {
            false
        } else {
            let cost = maneuver.profile().action_cost;
            self.turn_mut(actor)?
                .spend(cost)
                .map_err(|e| e.to_string())?;
            self.combat.maneuvers.stances.insert(actor);
            true
        };
        out.push(CombatEvent::StanceChanged {
            uid: actor,
            maneuver,
            active,
        });
        self.push_resources(actor, out);
        Ok(())
    }
}
