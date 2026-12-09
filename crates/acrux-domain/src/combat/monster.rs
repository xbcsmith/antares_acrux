// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Monster definitions (`data/monsters.ron`), cooldowns, and attack choice.

use super::loot::LootTable;
use crate::stats::{Attribute, DamageType, Resistances, Stats};
use crate::tactics::{ActionCost, AoeShape, BASE_MOVEMENT_M, STANDARD_REACH_M};
use crate::types::{ContentId, DiceRoll};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

fn default_reach() -> f32 {
    STANDARD_REACH_M
}

fn default_movement() -> f32 {
    BASE_MOVEMENT_M
}

fn default_radius() -> f32 {
    0.4
}

fn default_height() -> f32 {
    1.8
}

fn default_perception_radius() -> f32 {
    15.0
}

/// A condition an attack may inflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnHitCondition {
    /// Condition in `conditions.ron`.
    pub condition_id: ContentId,
    /// Chance in percent.
    pub chance_percent: u8,
}

/// One attack or special attack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonsterAttack {
    /// Name shown in the combat log; unique per monster.
    pub name: String,
    /// Damage dice.
    pub damage: DiceRoll,
    /// Damage family.
    #[serde(default)]
    pub damage_type: DamageType,
    /// Added to the d20 attack roll.
    #[serde(default)]
    pub attack_bonus: i32,
    /// Ranged rather than melee.
    #[serde(default)]
    pub ranged: bool,
    /// Melee reach.
    #[serde(default = "default_reach")]
    pub reach_m: f32,
    /// Maximum range for ranged attacks.
    #[serde(default)]
    pub range_m: f32,
    /// Turn resource spent.
    #[serde(default)]
    pub action_cost: ActionCost,
    /// Area template for breath and burst attacks.
    #[serde(default)]
    pub aoe_shape: Option<AoeShape>,
    /// Condition inflicted on a hit.
    #[serde(default)]
    pub on_hit: Option<OnHitCondition>,
    /// Rounds before it can be used again.
    #[serde(default)]
    pub cooldown_rounds: u8,
}

impl MonsterAttack {
    /// Farthest ground distance at which this attack can be aimed.
    #[must_use]
    pub fn max_distance_m(&self) -> f32 {
        if self.ranged {
            self.range_m
        } else {
            self.reach_m
        }
    }
}

/// A spell a monster can cast without spell points.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterSpell {
    /// Spell in `spells.ron`.
    pub spell_id: ContentId,
    /// Rounds between casts.
    pub cooldown_rounds: u8,
}

/// Authored monster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonsterDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Model in `models.ron`.
    pub model_id: ContentId,
    /// Challenge level.
    pub level: u8,
    /// Hit points.
    pub max_hp: u16,
    /// Armor class.
    pub armor_class: i32,
    /// Primary attributes; Speed drives initiative.
    #[serde(default)]
    pub stats: Stats,
    /// Damage resistances.
    #[serde(default)]
    pub resistances: Resistances,
    /// Percent chance to ignore a spell.
    #[serde(default)]
    pub magic_resistance: u8,
    /// Conditions that never apply.
    #[serde(default)]
    pub immune_conditions: Vec<ContentId>,
    /// At least one attack.
    pub attacks: Vec<MonsterAttack>,
    /// Castable spells.
    #[serde(default)]
    pub spells: Vec<MonsterSpell>,
    /// Per-round movement.
    #[serde(default = "default_movement")]
    pub movement_m: f32,
    /// Body radius.
    #[serde(default = "default_radius")]
    pub radius_m: f32,
    /// Body height.
    #[serde(default = "default_height")]
    pub height_m: f32,
    /// Radius within which it notices a fight and joins.
    #[serde(default = "default_perception_radius")]
    pub perception_radius_m: f32,
    /// Added to opposed perception checks.
    #[serde(default)]
    pub perception_modifier: i32,
    /// Flees below this percentage of hit points.
    #[serde(default)]
    pub flee_below_percent: u8,
    /// Hit points regained each turn.
    #[serde(default)]
    pub regeneration: u16,
    /// Affected by holy effects.
    #[serde(default)]
    pub undead: bool,
    /// Drops and experience.
    #[serde(default)]
    pub loot: LootTable,
    /// Script hooks bound to this monster.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

impl MonsterDefinition {
    /// Longest melee reach among its attacks, used for opportunity attacks.
    #[must_use]
    pub fn melee_reach_m(&self) -> Option<f32> {
        self.attacks
            .iter()
            .filter(|attack| !attack.ranged && attack.aoe_shape.is_none())
            .map(|attack| attack.reach_m)
            .reduce(f32::max)
    }

    /// Speed attribute used for initiative.
    #[must_use]
    pub fn speed(&self) -> u8 {
        self.stats.get(Attribute::Speed).current
    }

    /// Picks the ready attack with the highest average damage that reaches
    /// `distance_m`.
    #[must_use]
    pub fn choose_attack(&self, distance_m: f32, cooldowns: &Cooldowns) -> Option<&MonsterAttack> {
        // Twice the mean, so it stays an integer.
        let weight = |attack: &MonsterAttack| {
            i32::from(attack.damage.count) * (i32::from(attack.damage.sides) + 1)
                + 2 * i32::from(attack.damage.bonus)
        };
        self.attacks
            .iter()
            .filter(|attack| cooldowns.is_ready(&attack.name))
            .filter(|attack| distance_m <= attack.max_distance_m() + 1e-3)
            .max_by_key(|attack| weight(attack))
    }

    /// Longest distance at which any attack can be aimed.
    #[must_use]
    pub fn max_attack_distance_m(&self) -> f32 {
        self.attacks
            .iter()
            .map(MonsterAttack::max_distance_m)
            .fold(0.0, f32::max)
    }
}

/// Rounds left before named abilities are usable again.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Cooldowns(BTreeMap<String, u8>);

impl Cooldowns {
    /// Whether `ability` can be used now.
    #[must_use]
    pub fn is_ready(&self, ability: &str) -> bool {
        !self.0.contains_key(ability)
    }

    /// Starts a cooldown; `0` rounds does nothing.
    pub fn start(&mut self, ability: impl Into<String>, rounds: u8) {
        if rounds > 0 {
            self.0.insert(ability.into(), rounds);
        }
    }

    /// Counts every cooldown down by one round.
    pub fn tick_round(&mut self) {
        self.0.retain(|_, rounds| {
            *rounds -= 1;
            *rounds > 0
        });
    }
}

/// Errors produced when loading monsters.
#[derive(Error, Debug)]
pub enum MonsterError {
    /// The RON did not parse.
    #[error("Failed to parse monsters RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two monsters share an identifier.
    #[error("Duplicate monster id '{0}'")]
    Duplicate(ContentId),
    /// A monster has impossible values.
    #[error("Monster '{id}': {reason}")]
    Invalid {
        /// Offending monster.
        id: ContentId,
        /// What is wrong.
        reason: &'static str,
    },
}

/// All authored monsters.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonsterDatabase {
    monsters: BTreeMap<ContentId, MonsterDefinition>,
}

impl MonsterDatabase {
    /// Parses and validates a RON list of monsters.
    ///
    /// # Errors
    ///
    /// Returns [`MonsterError`] on parse failure, duplicate ids, or invalid values.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::combat::monster::MonsterDatabase;
    ///
    /// assert!(MonsterDatabase::from_ron_str("[]").is_ok());
    /// ```
    pub fn from_ron_str(text: &str) -> Result<Self, MonsterError> {
        let list: Vec<MonsterDefinition> = ron::from_str(text)?;
        let mut monsters = BTreeMap::new();
        for monster in list {
            let invalid = |reason| MonsterError::Invalid {
                id: monster.id.clone(),
                reason,
            };
            if monster.max_hp == 0 {
                return Err(invalid("max_hp must be positive"));
            }
            if monster.attacks.is_empty() {
                return Err(invalid("needs at least one attack"));
            }
            if monster.attacks.iter().any(|a| a.max_distance_m() <= 0.0) {
                return Err(invalid("every attack needs a positive reach or range"));
            }
            let id = monster.id.clone();
            if monsters.insert(id.clone(), monster).is_some() {
                return Err(MonsterError::Duplicate(id));
            }
        }
        Ok(Self { monsters })
    }

    /// Looks up a monster.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&MonsterDefinition> {
        self.monsters.get(id)
    }

    /// Every monster in id order.
    pub fn iter(&self) -> impl Iterator<Item = &MonsterDefinition> {
        self.monsters.values()
    }
}
