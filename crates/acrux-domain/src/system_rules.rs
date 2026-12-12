// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign-level rules for stats and leveling.
//!
//! These numbers were constants in the engine. A campaign sets them in the
//! `rules` section of `campaign.ron` so it can follow a different tabletop
//! ruleset. Every default matches the original behavior.

use crate::progression::ProgressionMode;
use crate::stats::{AttributePair, Stats};
use crate::types::Calendar;
use serde::{Deserialize, Serialize};

/// The smallest, largest, and default value of an attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatRules {
    /// Smallest value an attribute can have.
    pub min: u8,
    /// Largest value an attribute can have.
    pub max: u8,
    /// Value of a new character's attributes.
    pub default: u8,
}

impl Default for StatRules {
    fn default() -> Self {
        Self {
            min: 0,
            max: u8::MAX,
            default: 10,
        }
    }
}

impl StatRules {
    /// Brings `value` inside the range.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::system_rules::StatRules;
    ///
    /// let rules = StatRules { min: 3, max: 18, default: 10 };
    /// assert_eq!(rules.clamp(1), 3);
    /// assert_eq!(rules.clamp(40), 18);
    /// ```
    #[must_use]
    pub fn clamp(&self, value: u8) -> u8 {
        value.clamp(self.min, self.max.max(self.min))
    }

    /// Whether `value` is inside the range.
    #[must_use]
    pub fn contains(&self, value: u8) -> bool {
        (self.min..=self.max).contains(&value)
    }

    /// Brings every attribute of `stats` inside the range.
    pub fn clamp_stats(&self, stats: &mut Stats) {
        for pair in [
            &mut stats.might,
            &mut stats.intellect,
            &mut stats.personality,
            &mut stats.endurance,
            &mut stats.speed,
            &mut stats.accuracy,
            &mut stats.luck,
        ] {
            pair.base = self.clamp(pair.base);
            pair.current = self.clamp(pair.current);
        }
    }

    /// Stats with every attribute at the default value.
    #[must_use]
    pub fn default_stats(&self) -> Stats {
        let pair = AttributePair::new(self.clamp(self.default));
        Stats {
            might: pair,
            intellect: pair,
            personality: pair,
            endurance: pair,
            speed: pair,
            accuracy: pair,
            luck: pair,
        }
    }
}

/// How an attribute turns into a bonus: `floor((value - base) / divisor)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModifierRule {
    /// The value that gives no bonus.
    pub base: i32,
    /// Points of attribute per point of bonus. 0 means attributes give no bonus.
    pub divisor: i32,
}

impl Default for ModifierRule {
    fn default() -> Self {
        Self {
            base: 10,
            divisor: 2,
        }
    }
}

impl ModifierRule {
    /// The bonus for the current value of `pair`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::stats::AttributePair;
    /// use acrux_domain::system_rules::ModifierRule;
    ///
    /// let rule = ModifierRule::default();
    /// assert_eq!(rule.of(AttributePair::new(16)), 3);
    /// let none = ModifierRule { base: 10, divisor: 0 };
    /// assert_eq!(none.of(AttributePair::new(16)), 0);
    /// ```
    #[must_use]
    pub const fn of(&self, pair: AttributePair) -> i32 {
        if self.divisor == 0 {
            return 0;
        }
        (pair.current as i32 - self.base).div_euclid(self.divisor)
    }
}

/// How many hit points a level-up gives from the class's hit die.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HpGain {
    /// Roll the die.
    #[default]
    Roll,
    /// Half the die, rounded up.
    Average,
    /// The highest face.
    Max,
}

/// Starting level, level cap, experience curve, and hit points per level.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelRules {
    /// Level of a new character.
    pub starting_level: u32,
    /// Highest reachable level.
    pub max_level: u32,
    /// Automatic level-ups or an NPC trainer.
    pub mode: ProgressionMode,
    /// When set, the base training fee for every trainer instead of each NPC's.
    pub trainer_base_cost: Option<u32>,
    /// Experience for level 2 on the fallback curve.
    pub base_xp: u64,
    /// Exponent of the fallback curve: `base_xp * (level - 1) ^ xp_multiplier`.
    pub xp_multiplier: f64,
    /// How the hit die is used.
    pub hp_gain: HpGain,
    /// Whether the modifier of Endurance is added to the hit points gained.
    pub hp_uses_modifier: bool,
}

impl Default for LevelRules {
    fn default() -> Self {
        Self {
            starting_level: 1,
            max_level: 200,
            mode: ProgressionMode::Auto,
            trainer_base_cost: None,
            base_xp: 1000,
            xp_multiplier: 1.5,
            hp_gain: HpGain::Roll,
            hp_uses_modifier: true,
        }
    }
}

impl LevelRules {
    /// Experience needed for `level` on the fallback curve.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::system_rules::LevelRules;
    ///
    /// let rules = LevelRules::default();
    /// assert_eq!(rules.xp_for_level(1), 0);
    /// assert_eq!(rules.xp_for_level(2), 1000);
    /// ```
    #[must_use]
    pub fn xp_for_level(&self, level: u32) -> u64 {
        if level <= 1 {
            return 0;
        }
        // Float to integer casts saturate, so very high levels cannot wrap.
        (self.base_xp as f64 * f64::from(level - 1).powf(self.xp_multiplier)) as u64
    }

    /// Hit points a level-up gives for a hit die of `sides` once `rolled` has
    /// been rolled, with `modifier` from Endurance. Never below 1.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::system_rules::{HpGain, LevelRules};
    ///
    /// let rules = LevelRules { hp_gain: HpGain::Average, ..LevelRules::default() };
    /// assert_eq!(rules.hp_for_level(10, 1, 2), 8);
    /// ```
    #[must_use]
    pub fn hp_for_level(&self, sides: u8, rolled: u8, modifier: i32) -> i32 {
        let die = match self.hp_gain {
            HpGain::Roll => i32::from(rolled.clamp(1, sides.max(1))),
            HpGain::Average => i32::from(sides) / 2 + 1,
            HpGain::Max => i32::from(sides),
        };
        let bonus = if self.hp_uses_modifier { modifier } else { 0 };
        (die + bonus).max(1)
    }
}

/// How fast the game clock runs and how days are grouped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeRules {
    /// Game minutes that pass per real second while the world is running.
    /// `0.0` stops the clock, so time only moves when something spends it
    /// (resting, training, scripts).
    pub minutes_per_second: f32,
    /// Game seconds one combat round takes. The real-time clock stands still
    /// during combat, so each round that begins spends this much instead.
    /// `0` makes fights free.
    pub combat_seconds_per_round: u32,
    /// Game minutes spent crossing from one area to another. `0` makes
    /// travel free.
    pub travel_minutes: u32,
    /// Months and years.
    pub calendar: Calendar,
}

impl Default for TimeRules {
    fn default() -> Self {
        Self {
            minutes_per_second: 1.0,
            combat_seconds_per_round: 6,
            travel_minutes: 10,
            calendar: Calendar::default(),
        }
    }
}

/// Every campaign-level rule for stats, leveling, and time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemRules {
    /// The clock and calendar.
    pub time: TimeRules,
    /// Attribute limits.
    pub stats: StatRules,
    /// Attribute bonus formula.
    pub modifier: ModifierRule,
    /// Leveling.
    pub leveling: LevelRules,
}

impl SystemRules {
    /// The bonus of `attribute` for `stats`.
    #[must_use]
    pub fn bonus(&self, pair: AttributePair) -> i32 {
        self.modifier.of(pair)
    }

    /// Problems that make the rules unusable, empty when they are fine.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        if self.stats.min > self.stats.max {
            found.push("stats.min is above stats.max".to_string());
        }
        if !self.stats.contains(self.stats.default) {
            found.push("stats.default is outside stats.min..=stats.max".to_string());
        }
        if self.modifier.divisor < 0 {
            found.push("modifier.divisor cannot be negative".to_string());
        }
        let l = &self.leveling;
        if l.starting_level == 0 || l.starting_level > l.max_level {
            found.push("leveling.starting_level must be between 1 and max_level".to_string());
        }
        if l.max_level == 0 {
            found.push("leveling.max_level must be at least 1".to_string());
        }
        if !l.xp_multiplier.is_finite() || l.xp_multiplier <= 0.0 {
            found.push("leveling.xp_multiplier must be positive".to_string());
        }
        let t = &self.time;
        if !t.minutes_per_second.is_finite() || t.minutes_per_second < 0.0 {
            found.push("time.minutes_per_second cannot be negative".to_string());
        }
        if t.calendar.days_per_month == 0 || t.calendar.months_per_year == 0 {
            found.push("time.calendar needs at least one day and one month".to_string());
        }
        let names = t.calendar.month_names.len();
        if names != 0 && names != t.calendar.months_per_year as usize {
            found.push("time.calendar.month_names must be empty or name every month".to_string());
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_rules_match_the_original_constants() {
        let rules = SystemRules::default();
        assert_eq!(
            rules.stats,
            StatRules {
                min: 0,
                max: 255,
                default: 10
            }
        );
        for value in [0u8, 1, 9, 10, 11, 17, 255] {
            let pair = AttributePair::new(value);
            assert_eq!(rules.bonus(pair), pair.modifier(), "value {value}");
        }
        for level in 1..=12 {
            assert_eq!(
                rules.leveling.xp_for_level(level),
                crate::levels::formula_xp(level),
                "level {level}"
            );
        }
    }

    #[test]
    fn test_problems_flags_unusable_rules() {
        let mut rules = SystemRules::default();
        assert!(rules.problems().is_empty());
        rules.stats = StatRules {
            min: 20,
            max: 10,
            default: 15,
        };
        rules.leveling.starting_level = 0;
        rules.leveling.xp_multiplier = -1.0;
        assert_eq!(rules.problems().len(), 4);
    }

    #[test]
    fn test_hp_for_level_follows_gain_mode_and_modifier_setting() {
        // (gain, uses modifier, sides, rolled, modifier, expected)
        let cases = [
            (HpGain::Roll, true, 8, 5, 3, 8),
            (HpGain::Roll, false, 8, 5, 3, 5),
            (HpGain::Average, true, 10, 1, 0, 6),
            (HpGain::Max, true, 10, 1, -20, 1),
        ];
        for (gain, uses, sides, rolled, modifier, expected) in cases {
            let rules = LevelRules {
                hp_gain: gain,
                hp_uses_modifier: uses,
                ..LevelRules::default()
            };
            assert_eq!(
                rules.hp_for_level(sides, rolled, modifier),
                expected,
                "{gain:?}"
            );
        }
    }
}
