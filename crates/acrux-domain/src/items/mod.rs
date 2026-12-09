// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Item definitions (`items.ron`), equipping rules, and consumable use.

pub mod consumable_usage;
pub mod database;
pub mod equipment_validation;
pub mod types;

pub use consumable_usage::{ConsumableOutcome, ConsumableTarget, UseError, UsedItem, use_item};
pub use database::{ItemDatabase, ItemDatabaseError};
pub use equipment_validation::{
    EquipError, Wearer, armor_class_bonus, can_equip, equip, equipped_weapon, remove_cursed,
    slot_for, unequip,
};
pub use types::{
    AccessoryData, AccessorySlot, Alignment, AlignmentRestriction, AmmoData, AmmoType,
    ArmorClassification, ArmorData, Bonus, BonusAttribute, ConsumableData, ConsumableEffect, Item,
    ItemType, MagicItemClassification, QuestData, WeaponClassification, WeaponData,
};
