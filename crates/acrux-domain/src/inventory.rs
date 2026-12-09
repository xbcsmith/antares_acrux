// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The 64-slot backpack and 7-slot equipment containers.

use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors produced by inventory manipulation.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// All backpack slots are used.
    #[error("Inventory is full")]
    Full,
    /// No slot at that index.
    #[error("No item in inventory slot {0}")]
    EmptySlot(usize),
}

/// One occupied backpack slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySlot {
    /// Item definition in `items.ron`.
    pub item_id: ContentId,
    /// Remaining charges for charged items, otherwise `0`.
    #[serde(default)]
    pub charges: u8,
}

/// A character's or container's backpack.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Inventory {
    /// Occupied slots in display order.
    pub items: Vec<InventorySlot>,
}

impl Inventory {
    /// Maximum number of occupied slots.
    pub const MAX_ITEMS: usize = 64;

    /// Whether no further item fits.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.items.len() >= Self::MAX_ITEMS
    }

    /// Appends an item.
    ///
    /// # Errors
    ///
    /// Returns [`InventoryError::Full`] when all slots are used.
    pub fn add(&mut self, item_id: ContentId, charges: u8) -> Result<(), InventoryError> {
        if self.is_full() {
            return Err(InventoryError::Full);
        }
        self.items.push(InventorySlot { item_id, charges });
        Ok(())
    }

    /// Removes and returns the item at `index`.
    ///
    /// # Errors
    ///
    /// Returns [`InventoryError::EmptySlot`] when `index` is out of range.
    pub fn remove(&mut self, index: usize) -> Result<InventorySlot, InventoryError> {
        if index >= self.items.len() {
            return Err(InventoryError::EmptySlot(index));
        }
        Ok(self.items.remove(index))
    }

    /// Index of the first slot holding `item_id`.
    #[must_use]
    pub fn position(&self, item_id: &ContentId) -> Option<usize> {
        self.items.iter().position(|slot| &slot.item_id == item_id)
    }
}

/// The seven equipment slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EquipSlot {
    /// Main-hand or two-handed weapon.
    Weapon,
    /// Body armor.
    Armor,
    /// Off-hand shield.
    Shield,
    /// Head.
    Helmet,
    /// Feet.
    Boots,
    /// First ring or amulet.
    Accessory1,
    /// Second ring or amulet.
    Accessory2,
}

impl EquipSlot {
    /// Every slot in display order.
    pub const ALL: [Self; 7] = [
        Self::Weapon,
        Self::Armor,
        Self::Shield,
        Self::Helmet,
        Self::Boots,
        Self::Accessory1,
        Self::Accessory2,
    ];
}

/// Items currently worn or wielded.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Equipment {
    slots: std::collections::BTreeMap<EquipSlot, InventorySlot>,
}

impl Equipment {
    /// The item in `slot`, if any.
    #[must_use]
    pub fn get(&self, slot: EquipSlot) -> Option<&InventorySlot> {
        self.slots.get(&slot)
    }

    /// Puts `item` in `slot`, returning what was there.
    pub fn put(&mut self, slot: EquipSlot, item: InventorySlot) -> Option<InventorySlot> {
        self.slots.insert(slot, item)
    }

    /// Empties `slot`, returning what was there.
    pub fn take(&mut self, slot: EquipSlot) -> Option<InventorySlot> {
        self.slots.remove(&slot)
    }

    /// Occupied slots in display order.
    pub fn iter(&self) -> impl Iterator<Item = (EquipSlot, &InventorySlot)> {
        self.slots.iter().map(|(slot, item)| (*slot, item))
    }
}
