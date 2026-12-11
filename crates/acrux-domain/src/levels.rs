// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Experience thresholds (`levels.ron`) with a formula fallback.

use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::system_rules::SystemRules;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Highest reachable level.
pub const MAX_LEVEL: u32 = 200;
/// Fallback curve: experience for level 2.
pub const DEFAULT_BASE_XP: u64 = 1000;
/// Fallback curve exponent.
pub const DEFAULT_XP_MULTIPLIER: f64 = 1.5;

/// Experience needed for `level` on the fallback curve.
#[must_use]
pub fn formula_xp(level: u32) -> u64 {
    if level <= 1 {
        return 0;
    }
    // Float to integer casts saturate, so very high levels cannot wrap.
    (DEFAULT_BASE_XP as f64 * f64::from(level - 1).powf(DEFAULT_XP_MULTIPLIER)) as u64
}

/// One class's table: `thresholds[0]` is level 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassLevelThresholds {
    /// Class identifier.
    pub id: ContentId,
    /// Cumulative experience per level.
    pub thresholds: Vec<u64>,
}

impl ClassLevelThresholds {
    fn validate(&self) -> Result<(), RulesError> {
        let ascending = self.thresholds.windows(2).all(|w| w[0] < w[1]);
        if self.thresholds.first() != Some(&0) || !ascending {
            return Err(RulesError::Invalid {
                id: self.id.clone(),
                reason: "thresholds must start at 0 and strictly increase".to_string(),
            });
        }
        Ok(())
    }

    /// Experience for `level`; past the table the last step repeats.
    #[must_use]
    pub fn xp_for_level(&self, level: u32) -> u64 {
        let index = level.saturating_sub(1) as usize;
        if let Some(xp) = self.thresholds.get(index) {
            return *xp;
        }
        match self.thresholds.as_slice() {
            [.., previous, last] => {
                let extra = (index + 1 - self.thresholds.len()) as u64;
                last.saturating_add((last - previous).saturating_mul(extra))
            }
            _ => formula_xp(level),
        }
    }
}

/// All level threshold definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelDatabase {
    entries: BTreeMap<ContentId, ClassLevelThresholds>,
    /// The campaign's stat and leveling rules, which govern how levels are
    /// gained: the level cap, the fallback curve, and hit points per level.
    pub system: SystemRules,
}

impl LevelDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::levels::LevelDatabase;
    ///
    /// assert!(LevelDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &ClassLevelThresholds| &entry.id)?;
        for entry in entries.values() {
            entry.validate()?;
        }
        Ok(Self {
            entries,
            system: SystemRules::default(),
        })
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
    pub fn get(&self, id: &ContentId) -> Option<&ClassLevelThresholds> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &ClassLevelThresholds> {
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

impl LevelDatabase {
    /// Experience `class_id` needs for `level`, using the formula when the
    /// class has no table.
    #[must_use]
    pub fn xp_for_level(&self, class_id: &ContentId, level: u32) -> u64 {
        self.get(class_id).map_or_else(
            || self.system.leveling.xp_for_level(level),
            |t| t.xp_for_level(level),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_xp_for_level_table_and_extrapolation_returns_expected() {
        let table = LevelDatabase::from_ron(r#"[(id: "knight", thresholds: [0, 100, 300])]"#);
        assert!(table.is_ok());
        let db = table.unwrap_or_default();
        let knight = ContentId::new("knight").ok();
        let other = ContentId::new("bard").ok();
        let cases = [
            (&knight, 2, 100),
            (&knight, 3, 300),
            (&knight, 5, 700),
            (&other, 2, DEFAULT_BASE_XP),
        ];
        for (class, level, expected) in cases {
            let xp = class.as_ref().map(|c| db.xp_for_level(c, level));
            assert_eq!(xp, Some(expected), "{class:?} level {level}");
        }
        assert!(LevelDatabase::from_ron(r#"[(id: "x", thresholds: [0, 5, 5])]"#).is_err());
    }
}
