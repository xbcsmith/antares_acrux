// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Proficiencies and the class-or-race union rule.

use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

/// What a proficiency lets a character use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProficiencyCategory {
    /// Weapons.
    Weapon,
    /// Body armor.
    Armor,
    /// Shields.
    Shield,
    /// Wands, scrolls, and other magic items.
    MagicItem,
}

/// One entry of `proficiencies.ron`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProficiencyDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Category.
    pub category: ProficiencyCategory,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
}

impl ProficiencyDefinition {
    fn validate(&self) -> Result<(), RulesError> {
        if self.name.trim().is_empty() {
            return Err(RulesError::Invalid {
                id: self.id.clone(),
                reason: "name is empty".to_string(),
            });
        }
        Ok(())
    }
}

/// Everything a character is proficient with: the union of class and race.
///
/// # Examples
///
/// ```
/// use acrux_domain::proficiency::effective_proficiencies;
/// use acrux_domain::types::ContentId;
///
/// let bow = ContentId::new("bow")?;
/// let all = effective_proficiencies(&[], std::slice::from_ref(&bow));
/// assert!(all.contains(&bow));
/// # Ok::<(), acrux_domain::types::ContentIdError>(())
/// ```
#[must_use]
pub fn effective_proficiencies(class: &[ContentId], race: &[ContentId]) -> BTreeSet<ContentId> {
    class.iter().chain(race).cloned().collect()
}

/// All proficiency definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProficiencyDatabase {
    entries: BTreeMap<ContentId, ProficiencyDefinition>,
}

impl ProficiencyDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::proficiency::ProficiencyDatabase;
    ///
    /// assert!(ProficiencyDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &ProficiencyDefinition| &entry.id)?;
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
    pub fn get(&self, id: &ContentId) -> Option<&ProficiencyDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &ProficiencyDefinition> {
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
