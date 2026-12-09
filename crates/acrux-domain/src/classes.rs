// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Character classes (`classes.ron`).

use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::skills::SkillGrant;
use crate::stats::Attribute;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// How a class casts spells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CasterProfile {
    /// Spell school slug, for example `arcane` or `divine`.
    pub school: ContentId,
    /// Attribute that sets spell points.
    pub stat: Attribute,
    /// Full casters gain spell points every level, others every second level.
    #[serde(default)]
    pub full_caster: bool,
}

impl CasterProfile {
    /// Maximum spell points at `level` for a caster whose casting attribute is
    /// `attribute_value`.
    #[must_use]
    pub fn spell_points(&self, level: u32, attribute_value: u8) -> u16 {
        let levels = if self.full_caster { level } else { level / 2 };
        let per_level = u32::from(attribute_value.saturating_sub(10) / 2) + 2;
        u16::try_from(levels.saturating_mul(per_level)).unwrap_or(u16::MAX)
    }
}

/// One entry of `classes.ron`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
    /// Faces of the hit die.
    pub hit_die: u8,
    /// Spellcasting, if any.
    #[serde(default)]
    pub caster: Option<CasterProfile>,
    /// Proficiencies granted.
    #[serde(default)]
    pub proficiencies: Vec<ContentId>,
    /// Skill bonuses granted.
    #[serde(default)]
    pub skill_grants: Vec<SkillGrant>,
    /// Items a new member starts with.
    #[serde(default)]
    pub starting_items: Vec<ContentId>,
    /// Minimum attribute value a character needs to take a level in this class
    /// as a further (non-primary) class.
    #[serde(default)]
    pub multiclass_requirement: Option<(Attribute, u8)>,
}

impl ClassDefinition {
    fn validate(&self) -> Result<(), RulesError> {
        let reason = if self.name.trim().is_empty() {
            "name is empty"
        } else if self.hit_die < 2 {
            "hit_die needs at least 2 faces"
        } else {
            return Ok(());
        };
        Err(RulesError::Invalid {
            id: self.id.clone(),
            reason: reason.to_string(),
        })
    }
}

/// All class definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClassDatabase {
    entries: BTreeMap<ContentId, ClassDefinition>,
}

impl ClassDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::classes::ClassDatabase;
    ///
    /// assert!(ClassDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &ClassDefinition| &entry.id)?;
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
    pub fn get(&self, id: &ContentId) -> Option<&ClassDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &ClassDefinition> {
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
