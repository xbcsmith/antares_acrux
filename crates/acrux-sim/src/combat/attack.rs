// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Attack rolls with cover and elevation, area attacks, and Opportunity Attacks.

use super::Simulation;
use super::combatant::{AttackProfile, Combatant, SimDice};
use crate::ai::EYE_HEIGHT_M;
use crate::movement::MovementWorld;
use acrux_domain::combat::aoe::{Body, intersects};
use acrux_domain::combat::cover::elevation_attack_bonus;
use acrux_domain::combat::dice::chance;
use acrux_domain::combat::math::{apply_resistance, resolve_attack, roll_damage};
use acrux_domain::combat::opportunity::MELEE_VERTICAL_LIMIT_M;
use acrux_domain::tactics::ActionCost;
use acrux_domain::types::{DiceRoll, EntityUid, WorldPos};
use acrux_protocol::combat::CombatEvent;

/// Height of a creature's chest, where area templates are measured from.
pub(crate) const CHEST_HEIGHT_M: f32 = 1.2;

pub(crate) fn raised(point: WorldPos, by: f32) -> WorldPos {
    WorldPos::from_xyz(point.x(), point.y() + by, point.z())
}

/// Whether `target` is within the attack's reach or range.
pub(crate) fn in_range(a: &Combatant, t: &Combatant, profile: &AttackProfile) -> bool {
    match profile.range_m {
        Some(range) => a.position.distance(t.position) <= range + t.radius_m,
        None => {
            a.position.distance_xz(t.position) <= profile.reach_m + t.radius_m
                && (a.position.y() - t.position.y()).abs() <= MELEE_VERTICAL_LIMIT_M
        }
    }
}

impl Simulation {
    /// Whether `a` and `b` fight on opposite sides.
    pub(crate) fn opposed(&self, a: EntityUid, b: EntityUid) -> bool {
        let side = |uid| {
            self.combat
                .encounter
                .as_ref()
                .and_then(|e| e.participants.get(&uid))
                .map(|p| p.is_party)
        };
        matches!((side(a), side(b)), (Some(x), Some(y)) if x != y)
    }

    /// Rolls one attack and applies it. Spends no turn resources.
    pub(crate) fn strike(
        &mut self,
        world: &dyn MovementWorld,
        attacker: EntityUid,
        target: EntityUid,
        profile: &AttackProfile,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        self.strike_with(world, attacker, target, profile, None, out)
            .map(|_| ())
    }

    /// Like [`Self::strike`], with extra damage dice rolled on a hit (sneak
    /// attack). Returns whether the attack hit.
    pub(crate) fn strike_with(
        &mut self,
        world: &dyn MovementWorld,
        attacker: EntityUid,
        target: EntityUid,
        profile: &AttackProfile,
        extra_dice: Option<DiceRoll>,
        out: &mut Vec<CombatEvent>,
    ) -> Result<bool, String> {
        let a = self.combatant(attacker).ok_or("unknown attacker")?;
        let t = self.combatant(target).ok_or("unknown target")?;
        let eye = raised(a.position, EYE_HEIGHT_M);
        let cover = world.cover_level(eye, t.position, t.radius_m, t.height_m);
        if !cover.has_line_of_sight() {
            return Err("there is no line of sight to the target".to_string());
        }
        let ranged = profile.range_m.is_some();
        let elevation_bonus = elevation_attack_bonus(a.position, t.position, ranged);
        let cover_bonus = cover.defense_bonus();
        let monster_bonus = if a.is_party { 0 } else { a.mods.attack };
        let armor_class = t.armor_class + cover_bonus;
        let roll = resolve_attack(
            &mut SimDice(&mut self.rng),
            profile.attack_bonus + elevation_bonus + monster_bonus,
            armor_class,
        );
        let mut damage = 0;
        if roll.hit {
            let mut raw = roll_damage(
                &mut SimDice(&mut self.rng),
                profile.damage,
                profile.damage_bonus,
                roll.critical,
            );
            if let Some(dice) = extra_dice {
                raw += roll_damage(&mut SimDice(&mut self.rng), dice, 0, roll.critical);
            }
            damage = apply_resistance(raw, t.resistances.percent(profile.damage_type));
        }
        out.push(CombatEvent::AttackResolved {
            attacker,
            target,
            weapon: profile.name.clone(),
            natural: roll.natural,
            total: roll.total,
            armor_class,
            hit: roll.hit,
            critical: roll.critical,
            damage,
            cover_bonus,
            elevation_bonus,
            ranged: profile.range_m.is_some(),
        });
        if roll.hit {
            self.damage(target, damage, out);
            self.apply_on_hit(target, profile, out);
        }
        Ok(roll.hit)
    }

    fn apply_on_hit(
        &mut self,
        target: EntityUid,
        profile: &AttackProfile,
        out: &mut Vec<CombatEvent>,
    ) {
        let Some((condition, percent)) = &profile.on_hit else {
            return;
        };
        let alive = self.combatant(target).is_some_and(|c| c.alive());
        if alive && chance(&mut SimDice(&mut self.rng), *percent) {
            self.inflict(target, condition, 2, out);
        }
    }

    /// A breath or similar template attack: one damage roll, no attack roll,
    /// everyone inside the shape takes it.
    pub(crate) fn area_attack(
        &mut self,
        attacker: EntityUid,
        aim: EntityUid,
        profile: &AttackProfile,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let shape = profile.aoe.ok_or("that attack has no area")?;
        let a = self.combatant(attacker).ok_or("unknown attacker")?;
        let t = self.combatant(aim).ok_or("unknown target")?;
        let origin = raised(a.position, CHEST_HEIGHT_M);
        let aim_point = raised(t.position, CHEST_HEIGHT_M);
        let raw = roll_damage(
            &mut SimDice(&mut self.rng),
            profile.damage,
            profile.damage_bonus,
            false,
        );
        let uids: Vec<EntityUid> = self
            .combat
            .encounter
            .as_ref()
            .map(|e| e.participants.keys().copied().collect())
            .unwrap_or_default();
        for uid in uids {
            let Some(body) = self.combatant(uid) else {
                continue;
            };
            let shape_body = Body {
                feet: body.position,
                radius_m: body.radius_m,
                height_m: body.height_m,
            };
            if uid == attacker || !body.alive() || !intersects(shape, origin, aim_point, shape_body)
            {
                continue;
            }
            let damage = apply_resistance(raw, body.resistances.percent(profile.damage_type));
            out.push(CombatEvent::AttackResolved {
                attacker,
                target: uid,
                weapon: profile.name.clone(),
                natural: 0,
                total: 0,
                armor_class: body.armor_class,
                hit: true,
                critical: false,
                damage,
                cover_bonus: 0,
                elevation_bonus: 0,
                ranged: profile.range_m.is_some(),
            });
            self.damage(uid, damage, out);
            self.apply_on_hit(uid, profile, out);
        }
        Ok(())
    }

    /// The current party member attacks `target_uid` with their weapon.
    pub(crate) fn cmd_attack(
        &mut self,
        world: &dyn MovementWorld,
        actor: EntityUid,
        target_uid: EntityUid,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        if !self.opposed(actor, target_uid) {
            return Err("that is not an enemy".to_string());
        }
        let a = self.combatant(actor).ok_or("unknown attacker")?;
        let t = self.combatant(target_uid).ok_or("unknown target")?;
        if !t.alive() {
            return Err("that enemy is already down".to_string());
        }
        let profile = self
            .party_attack(actor)
            .ok_or("that member cannot attack")?;
        if a.mods.incapacitated {
            return Err("you cannot act".to_string());
        }
        if !self.turn_mut(actor)?.can_spend(profile.action_cost) {
            return Err("no action left".to_string());
        }
        if !in_range(&a, &t, &profile) {
            return Err("the target is out of reach".to_string());
        }
        self.strike(world, actor, target_uid, &profile, out)?;
        self.turn_mut(actor)?
            .spend(profile.action_cost)
            .map_err(|e| e.to_string())?;
        self.push_resources(actor, out);
        self.check_end(out);
        Ok(())
    }

    /// A free swing by `attacker` at `target` as it leaves their reach.
    pub(crate) fn opportunity_attack(
        &mut self,
        world: &dyn MovementWorld,
        attacker: EntityUid,
        target: EntityUid,
        out: &mut Vec<CombatEvent>,
    ) {
        let Some(profile) = self.melee_attack(attacker) else {
            return;
        };
        if self
            .turn_mut(attacker)
            .and_then(|t| t.spend(ActionCost::Reaction).map_err(|e| e.to_string()))
            .is_err()
        {
            return;
        }
        out.push(CombatEvent::OpportunityAttack { attacker, target });
        // Walls between the two simply waste the reaction.
        if self.strike(world, attacker, target, &profile, out).is_err() {
            return;
        }
        self.push_resources(attacker, out);
    }
}
