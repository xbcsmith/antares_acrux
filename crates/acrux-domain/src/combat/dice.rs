// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The random number seam used by all combat and magic rules.

use crate::types::DiceRoll;

/// Source of uniformly distributed integers, implemented by the simulation's
/// seeded RNG and by scripted closures in tests.
pub trait DiceRoller {
    /// Returns a value in `low..=high`. Callers guarantee `low <= high`.
    fn roll_range(&mut self, low: u32, high: u32) -> u32;
}

impl<F: FnMut(u32, u32) -> u32> DiceRoller for F {
    fn roll_range(&mut self, low: u32, high: u32) -> u32 {
        self(low, high)
    }
}

/// Rolls one die with `sides` faces; a die with no faces contributes `0`.
pub fn die(roller: &mut dyn DiceRoller, sides: u8) -> u32 {
    if sides == 0 {
        0
    } else {
        roller.roll_range(1, u32::from(sides))
    }
}

/// Rolls a twenty-sided die.
pub fn d20(roller: &mut dyn DiceRoller) -> u8 {
    die(roller, 20).min(20) as u8
}

/// True with `percent` chance. `0` and `100` consume no randomness.
pub fn chance(roller: &mut dyn DiceRoller, percent: u8) -> bool {
    match percent {
        0 => false,
        100.. => true,
        _ => roller.roll_range(1, 100) <= u32::from(percent),
    }
}

/// Rolls a dice expression, never returning less than `0`.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::dice::roll;
/// use acrux_domain::types::DiceRoll;
///
/// let mut maximum = |_low: u32, high: u32| high;
/// assert_eq!(roll(&mut maximum, DiceRoll::new(2, 6, 3)), 15);
/// ```
pub fn roll(roller: &mut dyn DiceRoller, dice: DiceRoll) -> u32 {
    let sum: i64 = (0..dice.count)
        .map(|_| i64::from(die(roller, dice.sides)))
        .sum();
    (sum + i64::from(dice.bonus)).max(0) as u32
}
