// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Monster loot tables and drops.

use super::dice::{DiceRoller, chance};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};

/// One possible item drop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LootEntry {
    /// Item in `items.ron`.
    pub item_id: ContentId,
    /// Drop chance in percent.
    pub chance_percent: u8,
}

/// What a defeated monster may leave behind.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LootTable {
    /// Inclusive gold range `(low, high)`.
    pub gold: (u32, u32),
    /// Inclusive gem range `(low, high)`.
    pub gems: (u32, u32),
    /// Independent item drop rolls.
    pub items: Vec<LootEntry>,
    /// Experience awarded to the party.
    pub experience: u32,
}

/// The rolled result of one or more loot tables.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LootDrop {
    /// Gold found.
    pub gold: u32,
    /// Gems found.
    pub gems: u32,
    /// Items found.
    pub items: Vec<ContentId>,
    /// Experience earned.
    pub experience: u32,
}

impl LootDrop {
    /// Adds another drop into this one.
    pub fn merge(&mut self, other: Self) {
        self.gold = self.gold.saturating_add(other.gold);
        self.gems = self.gems.saturating_add(other.gems);
        self.experience = self.experience.saturating_add(other.experience);
        self.items.extend(other.items);
    }
}

fn pick(roller: &mut dyn DiceRoller, (low, high): (u32, u32)) -> u32 {
    if high > low {
        roller.roll_range(low, high)
    } else {
        low
    }
}

impl LootTable {
    /// Rolls this table once.
    pub fn roll(&self, roller: &mut dyn DiceRoller) -> LootDrop {
        let gold = pick(roller, self.gold);
        let gems = pick(roller, self.gems);
        let items = self
            .items
            .iter()
            .filter(|entry| chance(roller, entry.chance_percent))
            .map(|entry| entry.item_id.clone())
            .collect();
        LootDrop {
            gold,
            gems,
            items,
            experience: self.experience,
        }
    }
}
