// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Food, light, and resting.

use crate::inventory::Inventory;
use crate::items::{ConsumableEffect, ItemDatabase, ItemType};
use crate::stats::AttributePair16;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Food units each member eats per rest.
pub const FOOD_PER_REST: u32 = 1;

/// Light units burned per hour in the dark.
pub const LIGHT_PER_HOUR: u32 = 1;

/// Game minutes that one combat round advances the clock.
pub const MINUTES_PER_COMBAT_ROUND: u32 = 1;

/// Why resources could not be spent.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceError {
    /// Not enough food for everyone.
    #[error("Not enough food")]
    NoFood,
    /// Not enough light.
    #[error("No light remaining")]
    NoLight,
}

/// How long the party rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestDuration {
    /// Four hours, restoring a third.
    Short,
    /// Eight hours, restoring two thirds.
    Long,
    /// Twelve hours, restoring everything.
    Full,
}

impl RestDuration {
    /// Length in hours.
    #[must_use]
    pub const fn hours(self) -> u32 {
        match self {
            Self::Short => 4,
            Self::Long => 8,
            Self::Full => 12,
        }
    }

    /// Restores `pool` to at least the fraction of its maximum that this rest
    /// grants. It never lowers a pool.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::resources::RestDuration;
    /// use acrux_domain::stats::AttributePair16;
    ///
    /// let mut hp = AttributePair16 { base: 30, current: 1 };
    /// RestDuration::Short.restore(&mut hp);
    /// assert_eq!(hp.current, 10);
    /// ```
    pub fn restore(self, pool: &mut AttributePair16) {
        let target = (u32::from(pool.base) * self.hours() + 6) / 12;
        pool.current = pool.current.max(target.min(u32::from(pool.base)) as u16);
    }
}

fn food_value(item_id: &ContentId, items: &ItemDatabase) -> u32 {
    match items.get(item_id).map(|i| &i.item_type) {
        Some(ItemType::Consumable(data)) => match data.effect {
            ConsumableEffect::IsFood(units) => u32::from(units),
            _ => 0,
        },
        _ => 0,
    }
}

/// Total food units carried across `inventories`.
#[must_use]
pub fn count_food(inventories: &[&mut Inventory], items: &ItemDatabase) -> u32 {
    inventories
        .iter()
        .flat_map(|i| &i.items)
        .map(|slot| food_value(&slot.item_id, items))
        .sum()
}

/// Feeds every member, one inventory each. Members eat their own rations first
/// and then share what the others carry. Nothing changes on error.
///
/// Returns the food units consumed.
///
/// # Errors
///
/// Returns [`ResourceError::NoFood`] if the party lacks enough in total.
pub fn consume_food(
    inventories: &mut [&mut Inventory],
    items: &ItemDatabase,
    units_per_member: u32,
) -> Result<u32, ResourceError> {
    let needed = units_per_member.saturating_mul(inventories.len() as u32);
    if count_food(inventories, items) < needed {
        return Err(ResourceError::NoFood);
    }
    let mut eaten = 0;
    let eat = |inventory: &mut Inventory, want: u32| {
        let mut got = 0;
        inventory.items.retain(|slot| {
            let value = food_value(&slot.item_id, items);
            if value == 0 || got >= want {
                return true;
            }
            got += value;
            false
        });
        got
    };
    for inventory in inventories.iter_mut() {
        eaten += eat(inventory, units_per_member);
    }
    for inventory in inventories.iter_mut() {
        eaten += eat(inventory, needed.saturating_sub(eaten));
    }
    Ok(eaten)
}

/// Burns `amount` light units and returns what remains.
///
/// # Errors
///
/// Returns [`ResourceError::NoLight`] if the supply is too small; the supply is
/// then emptied, leaving the party in the dark.
pub fn consume_light(supply: &mut u32, amount: u32) -> Result<u32, ResourceError> {
    match supply.checked_sub(amount) {
        Some(rest) => {
            *supply = rest;
            Ok(rest)
        }
        None => {
            *supply = 0;
            Err(ResourceError::NoLight)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_consume_food_with_various_supplies_returns_expected() {
        let items =
            ItemDatabase::from_ron(include_str!("../../../data/test_campaign/data/items.ron"));
        let Ok(items) = items else {
            return assert!(items.is_ok());
        };
        // Rations held by each of two members, then the expected result.
        let cases = [
            ([1, 1], Ok(2), 0),
            ([3, 0], Ok(2), 1),
            ([1, 0], Err(ResourceError::NoFood), 1),
        ];
        for (held, expected, left) in cases {
            let mut packs = [Inventory::default(), Inventory::default()];
            for (pack, count) in packs.iter_mut().zip(held) {
                for _ in 0..count {
                    assert!(ContentId::new("ration").is_ok_and(|r| pack.add(r, 0).is_ok()));
                }
            }
            let mut refs: Vec<&mut Inventory> = packs.iter_mut().collect();
            assert_eq!(consume_food(&mut refs, &items, 1), expected, "{held:?}");
            assert_eq!(count_food(&refs, &items), left, "{held:?}");
        }
    }
}
