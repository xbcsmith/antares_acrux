// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Primary attributes, resistances, and base/current value pairs.

use serde::{Deserialize, Serialize};

/// A permanent `base` value and the buffed or debuffed `current` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "AttributeRepr")]
pub struct AttributePair {
    /// Permanent value.
    pub base: u8,
    /// Value including temporary modifiers.
    pub current: u8,
}

/// Lets RON content write either `12` or `(base: 12, current: 14)`.
#[derive(Deserialize)]
#[serde(untagged)]
enum AttributeRepr {
    Simple(u8),
    Full { base: u8, current: u8 },
}

impl From<AttributeRepr> for AttributePair {
    fn from(repr: AttributeRepr) -> Self {
        match repr {
            AttributeRepr::Simple(value) => Self::new(value),
            AttributeRepr::Full { base, current } => Self { base, current },
        }
    }
}

impl AttributePair {
    /// Creates a pair with equal base and current values.
    #[must_use]
    pub const fn new(value: u8) -> Self {
        Self {
            base: value,
            current: value,
        }
    }

    /// Restores `current` to `base`.
    pub fn reset(&mut self) {
        self.current = self.base;
    }

    /// Applies a temporary modifier, saturating at the `u8` bounds.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::stats::AttributePair;
    ///
    /// let mut might = AttributePair::new(10);
    /// might.modify(-30);
    /// assert_eq!(might.current, 0);
    /// ```
    pub fn modify(&mut self, amount: i16) {
        let value = i32::from(self.current) + i32::from(amount);
        self.current = value.clamp(0, i32::from(u8::MAX)) as u8;
    }

    /// Tabletop-style modifier for the current value: `floor((current - 10) / 2)`.
    #[must_use]
    pub const fn modifier(self) -> i32 {
        (self.current as i32 - 10).div_euclid(2)
    }
}

/// A base/current pair for hit points and spell points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AttributePair16 {
    /// Maximum value.
    pub base: u16,
    /// Remaining value.
    pub current: u16,
}

impl AttributePair16 {
    /// Creates a full pool of `value` points.
    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self {
            base: value,
            current: value,
        }
    }

    /// Refills the pool.
    pub fn reset(&mut self) {
        self.current = self.base;
    }

    /// Adds or removes points, clamped to `0..=base`.
    pub fn modify(&mut self, amount: i32) {
        let value = i32::from(self.current).saturating_add(amount);
        self.current = value.clamp(0, i32::from(self.base)) as u16;
    }
}

/// The seven primary attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    /// Melee damage.
    pub might: AttributePair,
    /// Arcane power.
    pub intellect: AttributePair,
    /// Social and divine power.
    pub personality: AttributePair,
    /// Hit points and fortitude.
    pub endurance: AttributePair,
    /// Initiative, movement, and dodging.
    pub speed: AttributePair,
    /// Hit chance.
    pub accuracy: AttributePair,
    /// Critical hits and loot.
    pub luck: AttributePair,
}

impl Default for Stats {
    fn default() -> Self {
        let ten = AttributePair::new(10);
        Self {
            might: ten,
            intellect: ten,
            personality: ten,
            endurance: ten,
            speed: ten,
            accuracy: ten,
            luck: ten,
        }
    }
}

/// Names one of the seven primary attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Attribute {
    /// See [`Stats::might`].
    Might,
    /// See [`Stats::intellect`].
    Intellect,
    /// See [`Stats::personality`].
    Personality,
    /// See [`Stats::endurance`].
    Endurance,
    /// See [`Stats::speed`].
    Speed,
    /// See [`Stats::accuracy`].
    Accuracy,
    /// See [`Stats::luck`].
    Luck,
}

impl Stats {
    /// Reads one attribute.
    #[must_use]
    pub const fn get(&self, attribute: Attribute) -> AttributePair {
        match attribute {
            Attribute::Might => self.might,
            Attribute::Intellect => self.intellect,
            Attribute::Personality => self.personality,
            Attribute::Endurance => self.endurance,
            Attribute::Speed => self.speed,
            Attribute::Accuracy => self.accuracy,
            Attribute::Luck => self.luck,
        }
    }

    /// Mutably borrows one attribute.
    pub fn get_mut(&mut self, attribute: Attribute) -> &mut AttributePair {
        match attribute {
            Attribute::Might => &mut self.might,
            Attribute::Intellect => &mut self.intellect,
            Attribute::Personality => &mut self.personality,
            Attribute::Endurance => &mut self.endurance,
            Attribute::Speed => &mut self.speed,
            Attribute::Accuracy => &mut self.accuracy,
            Attribute::Luck => &mut self.luck,
        }
    }
}

/// A damage or effect family that can be resisted.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum DamageType {
    /// Weapons and impacts; never resisted by [`Resistances`].
    #[default]
    Physical,
    /// Raw magic.
    Magic,
    /// Fire.
    Fire,
    /// Cold.
    Cold,
    /// Lightning.
    Electricity,
    /// Acid.
    Acid,
    /// Fear.
    Fear,
    /// Poison.
    Poison,
    /// Mental attacks.
    Psychic,
}

/// The eight resistances, each a percentage in `0..=100`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Resistances {
    /// Generic magic.
    pub magic: AttributePair,
    /// Fire.
    pub fire: AttributePair,
    /// Cold.
    pub cold: AttributePair,
    /// Lightning.
    pub electricity: AttributePair,
    /// Acid.
    pub acid: AttributePair,
    /// Fear.
    pub fear: AttributePair,
    /// Poison.
    pub poison: AttributePair,
    /// Mental attacks.
    pub psychic: AttributePair,
}

impl Resistances {
    /// Raises the current resistance against `damage` for as long as this copy
    /// is used. Physical damage cannot be resisted.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::stats::{DamageType, Resistances};
    ///
    /// let mut resistances = Resistances::default();
    /// resistances.boost(DamageType::Fire, 20);
    /// assert_eq!(resistances.percent(DamageType::Fire), 20);
    /// ```
    pub fn boost(&mut self, damage: DamageType, amount: u8) {
        let pair = match damage {
            DamageType::Physical => return,
            DamageType::Magic => &mut self.magic,
            DamageType::Fire => &mut self.fire,
            DamageType::Cold => &mut self.cold,
            DamageType::Electricity => &mut self.electricity,
            DamageType::Acid => &mut self.acid,
            DamageType::Fear => &mut self.fear,
            DamageType::Poison => &mut self.poison,
            DamageType::Psychic => &mut self.psychic,
        };
        pair.current = pair.current.saturating_add(amount);
    }

    /// Current resistance percentage against `damage`, capped at `100`.
    #[must_use]
    pub fn percent(&self, damage: DamageType) -> u8 {
        let pair = match damage {
            DamageType::Physical => return 0,
            DamageType::Magic => self.magic,
            DamageType::Fire => self.fire,
            DamageType::Cold => self.cold,
            DamageType::Electricity => self.electricity,
            DamageType::Acid => self.acid,
            DamageType::Fear => self.fear,
            DamageType::Poison => self.poison,
            DamageType::Psychic => self.psychic,
        };
        pair.current.min(100)
    }
}
