// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Skill definitions, level scaling, and the opposed Stealth check.

use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Broad grouping used by character screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillCategory {
    /// Fighting.
    Combat,
    /// Travel and discovery.
    Exploration,
    /// Lore.
    Knowledge,
    /// Conversation.
    Social,
    /// Everything else.
    Utility,
}

/// How a skill grows with character level, on top of grants and trained ranks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SkillScalingMode {
    /// No growth.
    #[default]
    Flat,
    /// `per_level` for every level above the first.
    Linear {
        /// Bonus per level.
        per_level: u16,
    },
    /// `bonus` once every `every_levels` levels.
    Step {
        /// Levels per step.
        every_levels: u16,
        /// Bonus per step.
        bonus: u16,
    },
    /// Bonus listed per level, starting at level 1; the last entry repeats.
    Table {
        /// Bonus by level.
        bonuses: Vec<u16>,
    },
}

impl SkillScalingMode {
    /// Level-derived bonus at `level` (1-based).
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::skills::SkillScalingMode;
    ///
    /// let step = SkillScalingMode::Step { every_levels: 3, bonus: 2 };
    /// assert_eq!(step.bonus_at(7), 4);
    /// ```
    #[must_use]
    pub fn bonus_at(&self, level: u32) -> i32 {
        let gained = level.saturating_sub(1);
        let value = match self {
            Self::Flat => 0,
            Self::Linear { per_level } => gained.saturating_mul(u32::from(*per_level)),
            Self::Step {
                every_levels,
                bonus,
            } => (level / u32::from((*every_levels).max(1))).saturating_mul(u32::from(*bonus)),
            Self::Table { bonuses } => bonuses
                .get(gained as usize)
                .or_else(|| bonuses.last())
                .map_or(0, |b| u32::from(*b)),
        };
        i32::try_from(value).unwrap_or(i32::MAX)
    }
}

/// A class or race bonus to one skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillGrant {
    /// Skill receiving the bonus.
    pub skill_id: ContentId,
    /// Bonus from level 1.
    #[serde(default)]
    pub flat_bonus: i16,
    /// Extra bonus for each level above the first.
    #[serde(default)]
    pub per_level_bonus: i16,
}

impl SkillGrant {
    /// Total bonus at `level`.
    #[must_use]
    pub fn bonus_at(&self, level: u32) -> i32 {
        let gained = i32::try_from(level.saturating_sub(1)).unwrap_or(i32::MAX);
        i32::from(self.per_level_bonus)
            .saturating_mul(gained)
            .saturating_add(i32::from(self.flat_bonus))
    }
}

fn default_max_rank() -> u16 {
    100
}

/// One entry of `skills.ron`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Grouping.
    pub category: SkillCategory,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
    /// Level scaling.
    #[serde(default)]
    pub scaling: SkillScalingMode,
    /// Ceiling for the effective value.
    #[serde(default = "default_max_rank")]
    pub max_rank: u16,
}

impl SkillDefinition {
    fn validate(&self) -> Result<(), RulesError> {
        let reason = match &self.scaling {
            _ if self.name.trim().is_empty() => "name is empty",
            _ if self.max_rank == 0 => "max_rank is zero",
            SkillScalingMode::Step {
                every_levels: 0, ..
            } => "every_levels is zero",
            SkillScalingMode::Table { bonuses } if bonuses.is_empty() => "empty scaling table",
            _ => return Ok(()),
        };
        Err(RulesError::Invalid {
            id: self.id.clone(),
            reason: reason.to_string(),
        })
    }
}

/// All skill definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillDatabase {
    entries: BTreeMap<ContentId, SkillDefinition>,
}

impl SkillDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::skills::SkillDatabase;
    ///
    /// assert!(SkillDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &SkillDefinition| &entry.id)?;
        for entry in entries.values() {
            entry.validate()?;
        }
        Ok(Self { entries })
    }

    /// Reads and parses a RON file.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on I/O, parse, or validation failure.
    pub fn load_from_file(path: &Path) -> Result<Self, RulesError> {
        Self::from_ron(&read(path)?)
    }

    /// Looks up one definition.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&SkillDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &SkillDefinition> {
        self.entries.values()
    }

    /// Number of definitions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the database holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
/// Resolves skill checks from dice that the caller has already rolled, so the
/// rules stay independent of any random number generator.
#[derive(Debug, Clone, Copy, Default)]
pub struct SkillResolver;

impl SkillResolver {
    /// Whether a perceiver notices a hider: the perception total must meet or
    /// beat the stealth total.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::skills::SkillResolver;
    ///
    /// assert!(SkillResolver::perception_beats_stealth(10, 2, 12, 0));
    /// assert!(!SkillResolver::perception_beats_stealth(10, 0, 8, 5));
    /// ```
    #[must_use]
    pub const fn perception_beats_stealth(
        perception_roll: u8,
        perception_modifier: i32,
        stealth_roll: u8,
        stealth_modifier: i32,
    ) -> bool {
        (perception_roll as i32).saturating_add(perception_modifier)
            >= (stealth_roll as i32).saturating_add(stealth_modifier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bonus_at_per_scaling_mode_returns_expected() {
        let cases = [
            (SkillScalingMode::Flat, 5, 0),
            (SkillScalingMode::Linear { per_level: 2 }, 4, 6),
            (
                SkillScalingMode::Step {
                    every_levels: 3,
                    bonus: 1,
                },
                6,
                2,
            ),
            (
                SkillScalingMode::Table {
                    bonuses: vec![1, 3],
                },
                1,
                1,
            ),
            (
                SkillScalingMode::Table {
                    bonuses: vec![1, 3],
                },
                9,
                3,
            ),
        ];
        for (mode, level, expected) in cases {
            assert_eq!(mode.bonus_at(level), expected, "{mode:?} at {level}");
        }
    }
}
