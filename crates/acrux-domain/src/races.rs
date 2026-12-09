// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Playable races (`races.ron`).

use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::skills::SkillGrant;
use crate::stats::{Attribute, Resistances, Stats};
use crate::tactics::BASE_MOVEMENT_M;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

fn default_movement() -> f32 {
    BASE_MOVEMENT_M
}

/// One entry of `races.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RaceDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
    /// Added to the base attributes at creation.
    #[serde(default)]
    pub stat_modifiers: BTreeMap<Attribute, i8>,
    /// Innate resistances.
    #[serde(default)]
    pub resistances: Resistances,
    /// Per-round movement in meters.
    #[serde(default = "default_movement")]
    pub movement_m: f32,
    /// Proficiencies granted.
    #[serde(default)]
    pub proficiencies: Vec<ContentId>,
    /// Skill bonuses granted.
    #[serde(default)]
    pub skill_grants: Vec<SkillGrant>,
    /// Item tags this race cannot use.
    #[serde(default)]
    pub incompatible_item_tags: Vec<String>,
}

impl RaceDefinition {
    fn validate(&self) -> Result<(), RulesError> {
        let reason = if self.name.trim().is_empty() {
            "name is empty"
        } else if !(self.movement_m.is_finite() && self.movement_m > 0.0) {
            "movement_m must be positive"
        } else {
            return Ok(());
        };
        Err(RulesError::Invalid {
            id: self.id.clone(),
            reason: reason.to_string(),
        })
    }

    /// Applies the attribute modifiers to freshly rolled `stats`.
    pub fn apply_modifiers(&self, stats: &mut Stats) {
        for (attribute, amount) in &self.stat_modifiers {
            let pair = stats.get_mut(*attribute);
            pair.modify(i16::from(*amount));
            pair.base = pair.current;
        }
    }

    /// Whether none of `item_tags` is forbidden to this race.
    #[must_use]
    pub fn can_use_tags(&self, item_tags: &[String]) -> bool {
        !item_tags
            .iter()
            .any(|tag| self.incompatible_item_tags.contains(tag))
    }
}

/// All race definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RaceDatabase {
    entries: BTreeMap<ContentId, RaceDefinition>,
}

impl RaceDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::races::RaceDatabase;
    ///
    /// assert!(RaceDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &RaceDefinition| &entry.id)?;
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
    pub fn get(&self, id: &ContentId) -> Option<&RaceDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &RaceDefinition> {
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
