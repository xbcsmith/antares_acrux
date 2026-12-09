// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Attack rolls, damage, saving throws, and initiative.

use super::dice::{DiceRoller, d20, roll};
use crate::types::{DiceRoll, EntityUid};
use serde::{Deserialize, Serialize};

/// Outcome of one attack roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackRoll {
    /// The unmodified d20.
    pub natural: u8,
    /// d20 plus bonuses.
    pub total: i32,
    /// Whether the attack lands.
    pub hit: bool,
    /// Whether damage dice are doubled.
    pub critical: bool,
}

/// Rolls `d20 + bonus` against `armor_class`. A natural 20 always hits and is
/// critical; a natural 1 always misses.
pub fn resolve_attack(roller: &mut dyn DiceRoller, bonus: i32, armor_class: i32) -> AttackRoll {
    let natural = d20(roller);
    let total = i32::from(natural).saturating_add(bonus);
    let critical = natural == 20;
    let hit = critical || (natural != 1 && total >= armor_class);
    AttackRoll {
        natural,
        total,
        hit,
        critical,
    }
}

/// Rolls damage. A critical hit rolls the dice twice; the flat bonus counts once.
pub fn roll_damage(roller: &mut dyn DiceRoller, dice: DiceRoll, bonus: i32, critical: bool) -> u32 {
    let mut total = i64::from(roll(roller, dice)) + i64::from(bonus);
    if critical {
        total += i64::from(roll(roller, DiceRoll::new(dice.count, dice.sides, 0)));
    }
    total.max(0) as u32
}

/// Reduces `amount` by a resistance percentage, rounding down.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::math::apply_resistance;
///
/// assert_eq!(apply_resistance(11, 50), 5);
/// assert_eq!(apply_resistance(11, 200), 0);
/// ```
#[must_use]
pub fn apply_resistance(amount: u32, percent: u8) -> u32 {
    let kept = 100 - u64::from(percent.min(100));
    (u64::from(amount) * kept / 100) as u32
}

/// Whether `d20 + modifier` meets the difficulty class.
pub fn saving_throw(roller: &mut dyn DiceRoller, modifier: i32, difficulty: i32) -> bool {
    i32::from(d20(roller)).saturating_add(modifier) >= difficulty
}

/// One combatant's place in the turn order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitiativeEntry {
    /// Combatant.
    pub uid: EntityUid,
    /// d20 plus Speed modifier.
    pub total: i32,
    /// Speed attribute, the first tiebreaker.
    pub speed: u8,
}

/// Rolls initiative for one combatant.
pub fn roll_initiative(roller: &mut dyn DiceRoller, uid: EntityUid, speed: u8) -> InitiativeEntry {
    let modifier = (i32::from(speed) - 10).div_euclid(2);
    InitiativeEntry {
        uid,
        total: i32::from(d20(roller)) + modifier,
        speed,
    }
}

/// Sorts highest total first, then highest Speed, then lowest identifier.
pub fn sort_initiative(order: &mut [InitiativeEntry]) {
    order.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then(b.speed.cmp(&a.speed))
            .then(a.uid.cmp(&b.uid))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_attack_naturals_override_armor_class() {
        for (natural, bonus, ac, hit, crit) in [
            (20, -50, 40, true, true),
            (1, 50, 5, false, false),
            (10, 5, 15, true, false),
            (10, 4, 15, false, false),
        ] {
            let mut fixed = |_: u32, _: u32| natural;
            let result = resolve_attack(&mut fixed, bonus, ac);
            assert_eq!(
                (result.hit, result.critical),
                (hit, crit),
                "natural {natural}"
            );
        }
    }

    #[test]
    fn test_roll_damage_critical_doubles_dice_not_bonus() {
        let mut max = |_: u32, high: u32| high;
        assert_eq!(roll_damage(&mut max, DiceRoll::new(1, 8, 2), 1, false), 11);
        assert_eq!(roll_damage(&mut max, DiceRoll::new(1, 8, 2), 1, true), 19);
    }
}
