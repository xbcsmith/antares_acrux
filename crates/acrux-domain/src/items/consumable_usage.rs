// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Using consumable items.
//!
//! Effects on hit points, spell points, attributes, and resistances are applied
//! here. Conditions, spells, and food are reported for the caller to apply.

use super::database::ItemDatabase;
use super::types::{ConsumableEffect, ItemType};
use crate::inventory::Inventory;
use crate::stats::{AttributePair16, Resistances, Stats};
use crate::tactics::ActionCost;
use crate::types::ContentId;
use thiserror::Error;

/// Why an item could not be used.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum UseError {
    /// No item in that backpack slot.
    #[error("That slot is empty")]
    EmptySlot,
    /// The item is not in the database.
    #[error("Item '{0}' is not defined")]
    UnknownItem(ContentId),
    /// The item is not consumable.
    #[error("That item cannot be used")]
    NotConsumable,
    /// The item cannot be used in combat.
    #[error("That item cannot be used in combat")]
    NotInCombat,
    /// The target is dead, or alive when resurrection was attempted.
    #[error("That would have no effect on the target")]
    NoEffect,
}

/// The mutable parts of a character that a consumable can change.
#[derive(Debug)]
pub struct ConsumableTarget<'a> {
    /// Hit points.
    pub hp: &'a mut AttributePair16,
    /// Spell points.
    pub sp: &'a mut AttributePair16,
    /// Attributes.
    pub stats: &'a mut Stats,
    /// Resistances.
    pub resistances: &'a mut Resistances,
    /// Whether the target is dead (not merely unconscious).
    pub is_dead: bool,
}

/// What happened when an item was used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumableOutcome {
    /// Hit points restored.
    Healed(u16),
    /// Spell points restored.
    RestoredSp(u16),
    /// An attribute or resistance changed.
    Boosted,
    /// The caller must remove this condition.
    CureCondition(ContentId),
    /// Food units eaten.
    Ate(u8),
    /// The caller must clear the death condition; hit points are already set.
    Resurrected(u16),
    /// The caller must cast this spell.
    CastSpell(ContentId),
    /// The caller must teach this spell.
    LearnSpell(ContentId),
}

/// A successful use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedItem {
    /// The item used.
    pub item_id: ContentId,
    /// Result.
    pub outcome: ConsumableOutcome,
    /// Turn resource to spend in combat.
    pub action_cost: ActionCost,
    /// Lifetime of a boost.
    pub duration_minutes: Option<u16>,
}

fn apply(
    effect: &ConsumableEffect,
    target: &mut ConsumableTarget<'_>,
) -> Result<ConsumableOutcome, UseError> {
    if let ConsumableEffect::Resurrect(hp) = effect {
        if !target.is_dead {
            return Err(UseError::NoEffect);
        }
        target.hp.current = (*hp).clamp(1, target.hp.base.max(1));
        return Ok(ConsumableOutcome::Resurrected(target.hp.current));
    }
    if target.is_dead {
        return Err(UseError::NoEffect);
    }
    Ok(match effect {
        ConsumableEffect::HealHp(amount) => {
            let before = target.hp.current;
            target.hp.modify(i32::from(*amount));
            ConsumableOutcome::Healed(target.hp.current.saturating_sub(before))
        }
        ConsumableEffect::RestoreSp(amount) => {
            let before = target.sp.current;
            target.sp.modify(i32::from(*amount));
            ConsumableOutcome::RestoredSp(target.sp.current.saturating_sub(before))
        }
        ConsumableEffect::BoostAttribute(attribute, value) => {
            target.stats.get_mut(*attribute).modify(i16::from(*value));
            ConsumableOutcome::Boosted
        }
        ConsumableEffect::BoostResistance(damage, value) => {
            use crate::stats::DamageType as D;
            let r = &mut *target.resistances;
            let pair = match damage {
                D::Physical => return Err(UseError::NoEffect),
                D::Magic => &mut r.magic,
                D::Fire => &mut r.fire,
                D::Cold => &mut r.cold,
                D::Electricity => &mut r.electricity,
                D::Acid => &mut r.acid,
                D::Fear => &mut r.fear,
                D::Poison => &mut r.poison,
                D::Psychic => &mut r.psychic,
            };
            pair.modify(i16::from(*value));
            ConsumableOutcome::Boosted
        }
        ConsumableEffect::CureCondition(id) => ConsumableOutcome::CureCondition(id.clone()),
        ConsumableEffect::IsFood(units) => ConsumableOutcome::Ate(*units),
        ConsumableEffect::CastSpell(id) => ConsumableOutcome::CastSpell(id.clone()),
        ConsumableEffect::LearnSpell(id) => ConsumableOutcome::LearnSpell(id.clone()),
        ConsumableEffect::Resurrect(_) => return Err(UseError::NoEffect),
    })
}

/// Uses the item in backpack slot `index` on `target`, spending one charge and
/// removing the item when none remain. Nothing changes on error.
///
/// # Errors
///
/// Returns [`UseError`] if the item cannot be used now or on this target.
///
/// # Examples
///
/// ```
/// use acrux_domain::inventory::Inventory;
/// use acrux_domain::items::{ConsumableTarget, ItemDatabase, UseError, use_item};
///
/// let items = ItemDatabase::default();
/// let (mut hp, mut sp) = Default::default();
/// let (mut stats, mut resistances) = Default::default();
/// let mut target = ConsumableTarget {
///     hp: &mut hp, sp: &mut sp, stats: &mut stats,
///     resistances: &mut resistances, is_dead: false,
/// };
/// let result = use_item(&mut Inventory::default(), 0, &items, &mut target, false);
/// assert_eq!(result, Err(UseError::EmptySlot));
/// ```
pub fn use_item(
    inventory: &mut Inventory,
    index: usize,
    items: &ItemDatabase,
    target: &mut ConsumableTarget<'_>,
    in_combat: bool,
) -> Result<UsedItem, UseError> {
    let slot = inventory.items.get(index).ok_or(UseError::EmptySlot)?;
    let item = items
        .get(&slot.item_id)
        .ok_or_else(|| UseError::UnknownItem(slot.item_id.clone()))?;
    let ItemType::Consumable(data) = &item.item_type else {
        return Err(UseError::NotConsumable);
    };
    if in_combat && !data.is_combat_usable {
        return Err(UseError::NotInCombat);
    }
    let outcome = apply(&data.effect, target)?;
    match inventory.items.get_mut(index) {
        Some(slot) if slot.charges > 1 => slot.charges -= 1,
        _ => {
            inventory.items.remove(index);
        }
    }
    Ok(UsedItem {
        item_id: item.id.clone(),
        outcome,
        action_cost: data.action_cost,
        duration_minutes: data.duration_minutes.filter(|m| *m > 0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_use_item_with_various_states_returns_expected() {
        let items = ItemDatabase::from_ron(include_str!(
            "../../../../data/test_campaign/data/items.ron"
        ));
        let Ok(items) = items else {
            return assert!(items.is_ok());
        };
        use ConsumableOutcome::{Healed, Resurrected};
        let cases = [
            ("healing_potion", 0, false, true, Ok(Healed(10))),
            ("healing_potion", 3, false, false, Ok(Healed(10))),
            ("healing_potion", 3, true, false, Err(UseError::NoEffect)),
            ("revival_scroll", 0, false, false, Err(UseError::NoEffect)),
            ("revival_scroll", 0, true, false, Ok(Resurrected(5))),
            ("revival_scroll", 0, true, true, Err(UseError::NotInCombat)),
        ];
        for (name, hp_now, is_dead, in_combat, expected) in cases {
            let mut hp = AttributePair16 {
                base: 30,
                current: hp_now,
            };
            let mut sp = AttributePair16::new(0);
            let mut stats = Stats::default();
            let mut resistances = Resistances::default();
            let mut inventory = Inventory::default();
            assert!(ContentId::new(name).is_ok_and(|i| inventory.add(i, 0).is_ok()));
            let mut target = ConsumableTarget {
                hp: &mut hp,
                sp: &mut sp,
                stats: &mut stats,
                resistances: &mut resistances,
                is_dead,
            };
            let result = use_item(&mut inventory, 0, &items, &mut target, in_combat);
            assert_eq!(
                inventory.items.is_empty(),
                result.is_ok(),
                "{name} consumption"
            );
            assert_eq!(result.map(|u| u.outcome), expected, "{name} {hp_now}");
        }
    }
}
