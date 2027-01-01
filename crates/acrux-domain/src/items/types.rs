// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The data model for one item.

use crate::stats::{Attribute, DamageType};
use crate::tactics::{ActionCost, AoeShape, STANDARD_REACH_M};
use crate::types::{ContentId, DiceRoll};
use serde::{Deserialize, Serialize};

/// A character's moral alignment, which some items require.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Alignment {
    /// Good.
    Good,
    /// Neutral.
    #[default]
    Neutral,
    /// Evil.
    Evil,
}

/// Which alignment may use an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignmentRestriction {
    /// Good characters only.
    GoodOnly,
    /// Evil characters only.
    EvilOnly,
}

/// Weapon proficiency family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WeaponClassification {
    /// Simple weapons.
    #[default]
    Simple,
    /// Martial melee weapons.
    MartialMelee,
    /// Martial ranged weapons.
    MartialRanged,
    /// Blunt weapons.
    Blunt,
    /// Fists and similar.
    Unarmed,
}

/// Armor family, which also decides the equipment slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArmorClassification {
    /// Light body armor.
    #[default]
    Light,
    /// Medium body armor.
    Medium,
    /// Heavy body armor.
    Heavy,
    /// Unarmored clothing; needs no proficiency.
    Clothing,
    /// Off-hand shield.
    Shield,
    /// Helmet, hood, or hat.
    Helmet,
    /// Shoulder armor or pauldrons.
    Shoulders,
    /// Back cloak or cape.
    Cloak,
    /// Hand gloves, gauntlets, or bracers.
    Gloves,
    /// Leg armor, trousers, or leggings.
    Legs,
    /// Boots or greaves.
    Boots,
}

/// Magic tradition required to use an accessory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MagicItemClassification {
    /// Arcane casters.
    Arcane,
    /// Divine casters.
    Divine,
    /// Anyone.
    #[default]
    Universal,
}

/// Kind of ammunition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AmmoType {
    /// Bow ammunition.
    Arrow,
    /// Crossbow ammunition.
    Bolt,
    /// Sling ammunition.
    Stone,
}

/// Kind of accessory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessorySlot {
    /// Ring.
    Ring,
    /// Amulet.
    Amulet,
    /// Belt.
    Belt,
    /// Cloak.
    Cloak,
}

fn default_reach() -> f32 {
    STANDARD_REACH_M
}

fn default_hands() -> u8 {
    1
}

/// Weapon statistics, including the spatial combat fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponData {
    /// Damage dice.
    pub damage: DiceRoll,
    /// Bonus to hit and damage.
    #[serde(default)]
    pub bonus: i8,
    /// `1` or `2`.
    #[serde(default = "default_hands")]
    pub hands_required: u8,
    /// Proficiency family.
    #[serde(default)]
    pub classification: WeaponClassification,
    /// Kind of damage dealt.
    #[serde(default)]
    pub damage_type: DamageType,
    /// Melee reach in meters.
    #[serde(default = "default_reach")]
    pub reach_m: f32,
    /// Maximum range for ranged weapons; `None` means melee only.
    #[serde(default)]
    pub range_m: Option<f32>,
    /// Turn resource an attack spends.
    #[serde(default)]
    pub action_cost: ActionCost,
    /// Area template, for splash weapons.
    #[serde(default)]
    pub aoe_shape: Option<AoeShape>,
    /// Ammunition consumed per shot.
    #[serde(default)]
    pub ammo: Option<AmmoType>,
}

/// Armor statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmorData {
    /// Armor class added while worn.
    pub ac_bonus: u8,
    /// Weight in pounds.
    #[serde(default)]
    pub weight: u8,
    /// Armor family.
    #[serde(default)]
    pub classification: ArmorClassification,
}

/// Accessory statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessoryData {
    /// Kind of accessory.
    pub slot: AccessorySlot,
    /// Magic tradition required, if any.
    #[serde(default)]
    pub classification: Option<MagicItemClassification>,
}

/// What consuming an item does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsumableEffect {
    /// Restore hit points.
    HealHp(u16),
    /// Restore spell points.
    RestoreSp(u16),
    /// Remove a condition from `conditions.ron`.
    CureCondition(ContentId),
    /// Temporarily change an attribute.
    BoostAttribute(Attribute, i8),
    /// Temporarily change a resistance.
    BoostResistance(DamageType, i8),
    /// Rations worth this many food units.
    IsFood(u8),
    /// Return a dead character with this many hit points.
    Resurrect(u16),
    /// Cast a spell from `spells.ron`.
    CastSpell(ContentId),
    /// Teach a spell from `spells.ron`.
    LearnSpell(ContentId),
}

/// Consumable statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumableData {
    /// Effect applied on use.
    pub effect: ConsumableEffect,
    /// Whether it may be used during combat.
    #[serde(default)]
    pub is_combat_usable: bool,
    /// Duration of temporary boosts.
    #[serde(default)]
    pub duration_minutes: Option<u16>,
    /// Turn resource spent in combat.
    #[serde(default)]
    pub action_cost: ActionCost,
}

/// Ammunition statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmmoData {
    /// Kind of ammunition.
    pub ammo_type: AmmoType,
    /// Shots per stack.
    pub quantity: u16,
}

/// Quest item data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestData {
    /// Quest the item belongs to.
    pub quest_id: ContentId,
    /// Key items cannot be sold or dropped.
    #[serde(default)]
    pub is_key_item: bool,
}

/// Category-specific item data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ItemType {
    /// A weapon.
    Weapon(WeaponData),
    /// Armor, shield, helmet, or boots.
    Armor(ArmorData),
    /// Ring, amulet, belt, or cloak.
    Accessory(AccessoryData),
    /// Potion, scroll, or ration.
    Consumable(ConsumableData),
    /// Ammunition.
    Ammo(AmmoData),
    /// Quest object.
    Quest(QuestData),
}

/// What a [`Bonus`] changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BonusAttribute {
    /// A primary attribute.
    Attribute(Attribute),
    /// A resistance.
    Resistance(DamageType),
    /// Armor class.
    ArmorClass,
}

/// A numeric modifier granted by an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bonus {
    /// What is modified.
    pub attribute: BonusAttribute,
    /// Signed amount.
    pub value: i8,
}

/// One authored item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Unique identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
    /// Category data.
    pub item_type: ItemType,
    /// Purchase price in gold.
    #[serde(default)]
    pub base_cost: u32,
    /// Resale value; `0` means half of `base_cost`.
    #[serde(default)]
    pub sell_cost: u32,
    /// Alignment requirement.
    #[serde(default)]
    pub alignment_restriction: Option<AlignmentRestriction>,
    /// Bonus while equipped.
    #[serde(default)]
    pub constant_bonus: Option<Bonus>,
    /// Bonus granted by spending a charge.
    #[serde(default)]
    pub temporary_bonus: Option<Bonus>,
    /// Spell cast by spending a charge.
    #[serde(default)]
    pub spell_effect: Option<ContentId>,
    /// Charges when new.
    #[serde(default)]
    pub max_charges: u8,
    /// Cursed items cannot be removed once equipped.
    #[serde(default)]
    pub is_cursed: bool,
    /// Tags matched against race restrictions.
    #[serde(default)]
    pub tags: Vec<String>,
    /// UI icon path.
    #[serde(default)]
    pub icon_path: Option<String>,
    /// Model identifier in `models.ron`.
    #[serde(default)]
    pub model_id: Option<ContentId>,
    /// Script hooks bound to this content.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

impl Item {
    /// Proficiency needed to use this item, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::items::Item;
    ///
    /// let item: Item = ron::from_str(
    ///     r#"(id: "club", name: "Club",
    ///         item_type: Weapon((damage: (count: 1, sides: 4, bonus: 0))))"#,
    /// )
    /// .expect("valid RON");
    /// assert_eq!(item.required_proficiency(), Some("simple_weapon"));
    /// ```
    #[must_use]
    pub fn required_proficiency(&self) -> Option<&'static str> {
        match &self.item_type {
            ItemType::Weapon(data) => Some(match data.classification {
                WeaponClassification::Simple => "simple_weapon",
                WeaponClassification::MartialMelee => "martial_melee",
                WeaponClassification::MartialRanged => "martial_ranged",
                WeaponClassification::Blunt => "blunt_weapon",
                WeaponClassification::Unarmed => "unarmed",
            }),
            ItemType::Armor(data) => match data.classification {
                ArmorClassification::Clothing => None,
                ArmorClassification::Helmet
                | ArmorClassification::Shoulders
                | ArmorClassification::Cloak
                | ArmorClassification::Gloves
                | ArmorClassification::Legs
                | ArmorClassification::Boots
                    if data.ac_bonus == 0 =>
                {
                    None
                }
                ArmorClassification::Light
                | ArmorClassification::Helmet
                | ArmorClassification::Shoulders
                | ArmorClassification::Cloak
                | ArmorClassification::Gloves
                | ArmorClassification::Legs
                | ArmorClassification::Boots => Some("light_armor"),
                ArmorClassification::Medium => Some("medium_armor"),
                ArmorClassification::Heavy => Some("heavy_armor"),
                ArmorClassification::Shield => Some("shield"),
            },
            ItemType::Accessory(data) => match data.classification {
                Some(MagicItemClassification::Arcane) => Some("arcane_item"),
                Some(MagicItemClassification::Divine) => Some("divine_item"),
                _ => None,
            },
            ItemType::Consumable(_) | ItemType::Ammo(_) | ItemType::Quest(_) => None,
        }
    }

    /// Whether `alignment` satisfies the item's restriction.
    #[must_use]
    pub fn allows_alignment(&self, alignment: Alignment) -> bool {
        match self.alignment_restriction {
            None => true,
            Some(AlignmentRestriction::GoodOnly) => alignment == Alignment::Good,
            Some(AlignmentRestriction::EvilOnly) => alignment == Alignment::Evil,
        }
    }

    /// Whether the item is a quest key item that must not leave the party.
    #[must_use]
    pub fn is_key_item(&self) -> bool {
        matches!(&self.item_type, ItemType::Quest(data) if data.is_key_item)
    }

    /// Resale value before merchant rates.
    #[must_use]
    pub const fn resale_value(&self) -> u32 {
        if self.sell_cost > 0 {
            self.sell_cost
        } else {
            self.base_cost / 2
        }
    }
}
