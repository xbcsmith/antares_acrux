// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Conditions (`data/conditions.ron`), damage and healing over time, and the
//! party-wide spell buffs.

use crate::combat::dice::{DiceRoller, roll};
use crate::stats::{Attribute, DamageType};
use crate::types::{ContentId, DiceRoll};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// How long a condition lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionDuration {
    /// Combat rounds.
    Rounds(u16),
    /// Exploration minutes.
    Minutes(u16),
    /// Removed when the encounter ends.
    UntilCombatEnd,
    /// Removed by resting.
    UntilRest,
    /// Only removed by a cure.
    Permanent,
}

/// One mechanical consequence of a condition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ConditionEffect {
    /// Raises or lowers an attribute.
    Attribute {
        /// Attribute changed.
        attribute: Attribute,
        /// Signed change.
        amount: i16,
    },
    /// Signed armor class change.
    ArmorClass(i32),
    /// Signed attack roll change.
    AttackModifier(i32),
    /// Damage at the start of each round.
    DamageOverTime {
        /// Dice per round.
        damage: DiceRoll,
        /// Damage family.
        damage_type: DamageType,
    },
    /// Healing at the start of each round.
    HealOverTime(DiceRoll),
    /// Scales movement; `0.0` roots the creature.
    MovementMultiplier(f32),
    /// Cannot act, move, or react.
    Incapacitated,
    /// Cannot cast spells.
    Silenced,
}

/// Authored condition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConditionDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Tooltip text.
    #[serde(default)]
    pub description: String,
    /// Mechanical effects.
    pub effects: Vec<ConditionEffect>,
    /// Duration when the source names none.
    pub default_duration: ConditionDuration,
}

/// A condition currently affecting a creature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCondition {
    /// Definition in `conditions.ron`.
    pub condition_id: ContentId,
    /// Time left.
    pub duration: ConditionDuration,
}

/// Errors produced when loading conditions.
#[derive(Error, Debug)]
pub enum ConditionError {
    /// The RON did not parse.
    #[error("Failed to parse conditions RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two conditions share an identifier.
    #[error("Duplicate condition id '{0}'")]
    Duplicate(ContentId),
}

/// All authored conditions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ConditionDatabase {
    conditions: BTreeMap<ContentId, ConditionDefinition>,
}

/// The combined effect of every active condition.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionModifiers {
    /// Product of movement multipliers; `0.0` when incapacitated.
    pub movement_multiplier: f32,
    /// Cannot act or react.
    pub incapacitated: bool,
    /// Cannot cast.
    pub silenced: bool,
    /// Net armor class change.
    pub armor_class: i32,
    /// Net attack roll change.
    pub attack: i32,
    /// Net attribute changes.
    pub attributes: BTreeMap<Attribute, i16>,
}

impl Default for ConditionModifiers {
    fn default() -> Self {
        Self {
            movement_multiplier: 1.0,
            incapacitated: false,
            silenced: false,
            armor_class: 0,
            attack: 0,
            attributes: BTreeMap::new(),
        }
    }
}

/// What happened to a creature's conditions at the start of a round.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoundTick {
    /// Damage over time, before resistances.
    pub damage: Vec<(DamageType, u32)>,
    /// Healing over time.
    pub healing: u32,
    /// Conditions that just ended.
    pub expired: Vec<ContentId>,
}

impl ConditionDatabase {
    /// Parses a RON list of conditions.
    ///
    /// # Errors
    ///
    /// Returns [`ConditionError`] on parse failure or duplicate ids.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::conditions::ConditionDatabase;
    ///
    /// assert!(ConditionDatabase::from_ron_str("[]").is_ok());
    /// ```
    pub fn from_ron_str(text: &str) -> Result<Self, ConditionError> {
        let list: Vec<ConditionDefinition> = ron::from_str(text)?;
        let mut conditions = BTreeMap::new();
        for condition in list {
            let id = condition.id.clone();
            if conditions.insert(id.clone(), condition).is_some() {
                return Err(ConditionError::Duplicate(id));
            }
        }
        Ok(Self { conditions })
    }

    /// Looks up a condition.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&ConditionDefinition> {
        self.conditions.get(id)
    }

    /// Every condition in id order.
    pub fn iter(&self) -> impl Iterator<Item = &ConditionDefinition> {
        self.conditions.values()
    }

    fn effects<'a>(
        &'a self,
        active: &'a [ActiveCondition],
    ) -> impl Iterator<Item = &'a ConditionEffect> {
        active
            .iter()
            .filter_map(|a| self.conditions.get(&a.condition_id))
            .flat_map(|definition| &definition.effects)
    }

    /// Combines the effects of every active condition.
    #[must_use]
    pub fn modifiers(&self, active: &[ActiveCondition]) -> ConditionModifiers {
        let mut out = ConditionModifiers::default();
        for effect in self.effects(active) {
            match effect {
                ConditionEffect::Attribute { attribute, amount } => {
                    *out.attributes.entry(*attribute).or_default() += amount;
                }
                ConditionEffect::ArmorClass(amount) => out.armor_class += amount,
                ConditionEffect::AttackModifier(amount) => out.attack += amount,
                ConditionEffect::MovementMultiplier(m) => out.movement_multiplier *= m.max(0.0),
                ConditionEffect::Incapacitated => out.incapacitated = true,
                ConditionEffect::Silenced => out.silenced = true,
                ConditionEffect::DamageOverTime { .. } | ConditionEffect::HealOverTime(_) => {}
            }
        }
        if out.incapacitated {
            out.movement_multiplier = 0.0;
        }
        out
    }

    /// Applies damage and healing over time, then counts down round durations.
    pub fn tick_round(
        &self,
        active: &mut Vec<ActiveCondition>,
        roller: &mut dyn DiceRoller,
    ) -> RoundTick {
        let mut tick = RoundTick::default();
        for effect in self.effects(active) {
            match effect {
                ConditionEffect::DamageOverTime {
                    damage,
                    damage_type,
                } => tick.damage.push((*damage_type, roll(roller, *damage))),
                ConditionEffect::HealOverTime(amount) => tick.healing += roll(roller, *amount),
                _ => {}
            }
        }
        active.retain_mut(|condition| {
            if let ConditionDuration::Rounds(rounds) = &mut condition.duration {
                *rounds = rounds.saturating_sub(1);
                if *rounds == 0 {
                    tick.expired.push(condition.condition_id.clone());
                    return false;
                }
            }
            true
        });
        tick
    }
}

/// Adds a condition, replacing any existing instance of the same one.
pub fn apply_condition(active: &mut Vec<ActiveCondition>, condition: ActiveCondition) {
    active.retain(|a| a.condition_id != condition.condition_id);
    active.push(condition);
}

/// Drops conditions that end with the encounter, including round counters.
pub fn end_combat(active: &mut Vec<ActiveCondition>) {
    active.retain(|a| {
        !matches!(
            a.duration,
            ConditionDuration::UntilCombatEnd | ConditionDuration::Rounds(_)
        )
    });
}

/// Drops conditions that resting cures.
pub fn rest(active: &mut Vec<ActiveCondition>) {
    active.retain(|a| matches!(a.duration, ConditionDuration::Permanent));
}

/// Counts down minute durations during exploration.
pub fn pass_minutes(active: &mut Vec<ActiveCondition>, minutes: u16) {
    active.retain_mut(|a| match &mut a.duration {
        ConditionDuration::Minutes(left) => {
            *left = left.saturating_sub(minutes);
            *left > 0
        }
        _ => true,
    });
}

/// Kinds of party-wide spell buff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BuffKind {
    /// Extra resistance percentage against a damage family.
    Protection(DamageType),
    /// Illumination.
    Light,
    /// Attack roll bonus.
    Blessing,
    /// Armor class bonus.
    Shield,
}

/// One running buff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Buff {
    /// Strength of the bonus.
    pub magnitude: u8,
    /// Time left.
    pub remaining_minutes: u32,
}

/// Buffs shared by the whole party.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActiveSpells {
    buffs: Vec<(BuffKind, Buff)>,
}

impl ActiveSpells {
    /// Starts or replaces a buff.
    pub fn apply(&mut self, kind: BuffKind, buff: Buff) {
        self.buffs.retain(|(k, _)| *k != kind);
        self.buffs.push((kind, buff));
    }

    /// Magnitude of `kind`, or `0` when it is not running.
    #[must_use]
    pub fn magnitude(&self, kind: BuffKind) -> u8 {
        self.buffs
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(0, |(_, buff)| buff.magnitude)
    }

    /// Running buffs.
    pub fn iter(&self) -> impl Iterator<Item = &(BuffKind, Buff)> {
        self.buffs.iter()
    }

    /// Counts buffs down and drops the finished ones.
    pub fn pass_minutes(&mut self, minutes: u32) {
        self.buffs.retain_mut(|(_, buff)| {
            buff.remaining_minutes = buff.remaining_minutes.saturating_sub(minutes);
            buff.remaining_minutes > 0
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tick_round_applies_effects_and_expires() {
        let db = ConditionDatabase::from_ron_str(
            r#"[(id: "venom", name: "Venom", default_duration: Rounds(2), effects: [
                DamageOverTime(damage: (count: 1, sides: 4, bonus: 0), damage_type: Poison),
                MovementMultiplier(0.5),
            ])]"#,
        );
        assert!(db.is_ok());
        let (Ok(db), Ok(id)) = (db, ContentId::new("venom")) else {
            return;
        };
        let mut active = vec![ActiveCondition {
            condition_id: id.clone(),
            duration: ConditionDuration::Rounds(2),
        }];
        assert_eq!(db.modifiers(&active).movement_multiplier, 0.5);
        let mut max = |_: u32, high: u32| high;
        assert!(db.tick_round(&mut active, &mut max).expired.is_empty());
        let second = db.tick_round(&mut active, &mut max);
        assert_eq!(second.damage, vec![(DamageType::Poison, 4)]);
        assert_eq!(second.expired, vec![id]);
        assert!(active.is_empty());
    }
}
