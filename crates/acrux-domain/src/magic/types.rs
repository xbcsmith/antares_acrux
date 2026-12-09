// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Spell definitions and the spell database.

use crate::conditions::BuffKind;
use crate::stats::{Attribute, DamageType};
use crate::tactics::{ActionCost, AoeShape};
use crate::types::{ContentId, DiceRoll};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// The two schools of magic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SpellSchool {
    /// Divine magic, powered by Personality.
    Cleric,
    /// Arcane magic, powered by Intellect.
    Sorcerer,
}

impl SpellSchool {
    /// Attribute that powers this school.
    #[must_use]
    pub const fn casting_attribute(self) -> Attribute {
        match self {
            Self::Cleric => Attribute::Personality,
            Self::Sorcerer => Attribute::Intellect,
        }
    }
}

/// Where and when a spell may be cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpellContext {
    /// No restriction.
    #[default]
    Anytime,
    /// Only during an encounter.
    CombatOnly,
    /// Only while exploring.
    ExplorationOnly,
    /// Only under open sky.
    OutdoorOnly,
}

/// What a spell is aimed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpellTarget {
    /// The caster.
    Caster,
    /// One friendly creature.
    Ally,
    /// One hostile creature.
    Enemy,
    /// The whole party.
    Party,
    /// A point or direction; `aoe_shape` or a leap decides what is affected.
    Point,
}

/// A saving throw that halves damage and negates conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavingThrow {
    /// Defender attribute.
    pub attribute: Attribute,
}

/// One effect a spell has on each target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SpellEffect {
    /// Direct damage.
    Damage {
        /// Dice.
        dice: DiceRoll,
        /// Damage family.
        damage_type: DamageType,
    },
    /// Restores hit points.
    Heal(DiceRoll),
    /// Inflicts a condition.
    ApplyCondition {
        /// Condition in `conditions.ron`.
        condition_id: ContentId,
        /// Rounds it lasts.
        rounds: u16,
    },
    /// Removes a condition.
    CureCondition(ContentId),
    /// Party-wide buff.
    Buff {
        /// What it does.
        kind: BuffKind,
        /// Strength.
        magnitude: u8,
        /// Duration.
        minutes: u32,
    },
    /// Raises a fallen ally.
    Resurrect {
        /// Hit points restored.
        hp: u16,
    },
    /// Moves the caster to a reachable NavMesh point.
    Leap {
        /// Maximum distance.
        max_distance_m: f32,
    },
}

/// Authored spell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spell {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// School.
    pub school: SpellSchool,
    /// Spell level, which is also the minimum caster level tier.
    pub level: u8,
    /// Spell points consumed.
    pub sp_cost: u16,
    /// Gems consumed.
    #[serde(default)]
    pub gem_cost: u32,
    /// Casting restriction.
    #[serde(default)]
    pub context: SpellContext,
    /// Aim.
    pub target: SpellTarget,
    /// Tooltip text.
    #[serde(default)]
    pub description: String,
    /// Effects in order.
    pub effects: Vec<SpellEffect>,
    /// Optional save.
    #[serde(default)]
    pub saving_throw: Option<SavingThrow>,
    /// Maximum aiming distance; `0` for self.
    #[serde(default)]
    pub range_m: f32,
    /// Turn resource spent.
    #[serde(default)]
    pub action_cost: ActionCost,
    /// Area template.
    #[serde(default)]
    pub aoe_shape: Option<AoeShape>,
}

/// Why a spell could not be loaded or cast.
#[derive(Error, Debug)]
pub enum SpellError {
    /// The RON did not parse.
    #[error("Failed to parse spells RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two spells share an identifier.
    #[error("Duplicate spell id '{0}'")]
    Duplicate(ContentId),
    /// Not enough spell points.
    #[error("Not enough spell points (need {needed}, have {available})")]
    NotEnoughSp {
        /// Cost.
        needed: u16,
        /// Pool.
        available: u16,
    },
    /// Not enough gems.
    #[error("Not enough gems (need {needed}, have {available})")]
    NotEnoughGems {
        /// Cost.
        needed: u32,
        /// Stock.
        available: u32,
    },
    /// The caster's class has no access to the school.
    #[error("Cannot cast {0:?} spells")]
    WrongSchool(SpellSchool),
    /// The caster is too low level.
    #[error("Caster level {level} is too low (need {required})")]
    LevelTooLow {
        /// Caster level.
        level: u32,
        /// Requirement.
        required: u32,
    },
    /// Wrong time or place.
    #[error("Spell cannot be cast here: {0:?}")]
    WrongContext(SpellContext),
    /// Silenced or incapacitated.
    #[error("Caster is unable to cast")]
    Unable,
    /// Aim point is too far.
    #[error("Target is out of range")]
    OutOfRange,
    /// Leap destination is not on walkable ground.
    #[error("Destination is not walkable")]
    NotWalkable,
}

/// All authored spells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpellDatabase {
    spells: BTreeMap<ContentId, Spell>,
}

impl SpellDatabase {
    /// Parses a RON list of spells.
    ///
    /// # Errors
    ///
    /// Returns [`SpellError::Parse`] or [`SpellError::Duplicate`].
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::magic::SpellDatabase;
    ///
    /// assert!(SpellDatabase::from_ron_str("[]").is_ok());
    /// ```
    pub fn from_ron_str(text: &str) -> Result<Self, SpellError> {
        let list: Vec<Spell> = ron::from_str(text)?;
        let mut spells = BTreeMap::new();
        for spell in list {
            let id = spell.id.clone();
            if spells.insert(id.clone(), spell).is_some() {
                return Err(SpellError::Duplicate(id));
            }
        }
        Ok(Self { spells })
    }

    /// Looks up a spell.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&Spell> {
        self.spells.get(id)
    }

    /// Every spell in id order.
    pub fn iter(&self) -> impl Iterator<Item = &Spell> {
        self.spells.values()
    }
}
