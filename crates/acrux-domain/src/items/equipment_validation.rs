// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Equipping rules: proficiency, alignment, race tags, curses, and two-handers.

use super::database::ItemDatabase;
use super::types::{
    AccessorySlot, Alignment, ArmorClassification, BonusAttribute, Item, ItemType, WeaponData,
};
use crate::inventory::{EquipSlot, Equipment, Inventory};
use crate::types::ContentId;
use std::collections::BTreeSet;
use thiserror::Error;

/// Why an item could not be equipped or removed.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum EquipError {
    /// The item is not in the database.
    #[error("Item '{0}' is not defined")]
    UnknownItem(ContentId),
    /// No item in that backpack or equipment slot.
    #[error("That slot is empty")]
    EmptySlot,
    /// The item cannot be worn.
    #[error("That item cannot be equipped")]
    NotEquippable,
    /// The wearer lacks the proficiency.
    #[error("Missing proficiency '{0}'")]
    MissingProficiency(&'static str),
    /// Alignment does not match.
    #[error("Alignment cannot use this item")]
    Alignment,
    /// The wearer's race cannot use items with this tag.
    #[error("Race cannot use items tagged '{0}'")]
    ForbiddenTag(String),
    /// A cursed item is in the way.
    #[error("'{0}' is cursed and cannot be removed")]
    Cursed(ContentId),
    /// The backpack cannot take the displaced items.
    #[error("Inventory is full")]
    InventoryFull,
}

/// The character facts that equipping rules depend on.
#[derive(Debug, Clone, Copy)]
pub struct Wearer<'a> {
    /// Union of class and race proficiencies.
    pub proficiencies: &'a BTreeSet<ContentId>,
    /// Alignment.
    pub alignment: Alignment,
    /// Item tags the race cannot use.
    pub forbidden_tags: &'a BTreeSet<String>,
}

/// The slot `item` would occupy, or `None` if it cannot be worn.
///
/// Accessories prefer the first free accessory slot.
#[must_use]
pub fn slot_for(item: &Item, equipment: &Equipment) -> Option<EquipSlot> {
    match &item.item_type {
        ItemType::Weapon(_) => Some(EquipSlot::Weapon),
        ItemType::Armor(data) => Some(match data.classification {
            ArmorClassification::Shield => EquipSlot::Shield,
            ArmorClassification::Helmet => EquipSlot::Helmet,
            ArmorClassification::Shoulders => EquipSlot::Shoulders,
            ArmorClassification::Cloak => EquipSlot::Cloak,
            ArmorClassification::Gloves => EquipSlot::Gloves,
            ArmorClassification::Legs => EquipSlot::Legs,
            ArmorClassification::Boots => EquipSlot::Boots,
            ArmorClassification::Light
            | ArmorClassification::Medium
            | ArmorClassification::Heavy
            | ArmorClassification::Clothing => EquipSlot::Armor,
        }),
        ItemType::Accessory(data) => Some(match data.slot {
            AccessorySlot::Cloak => EquipSlot::Cloak,
            AccessorySlot::Belt => EquipSlot::Belt,
            AccessorySlot::Amulet => EquipSlot::Amulet,
            AccessorySlot::Ring => {
                if equipment.get(EquipSlot::Ring1).is_none()
                    || equipment.get(EquipSlot::Ring2).is_some()
                {
                    EquipSlot::Ring1
                } else {
                    EquipSlot::Ring2
                }
            }
        }),
        ItemType::Consumable(_) | ItemType::Ammo(_) | ItemType::Quest(_) => None,
    }
}

/// Checks proficiency, alignment, and race tags.
///
/// # Errors
///
/// Returns the first [`EquipError`] that forbids the item.
pub fn can_equip(item: &Item, wearer: Wearer<'_>) -> Result<(), EquipError> {
    if !item.allows_alignment(wearer.alignment) {
        return Err(EquipError::Alignment);
    }
    if let Some(required) = item.required_proficiency()
        && !wearer.proficiencies.iter().any(|p| p.as_str() == required)
    {
        return Err(EquipError::MissingProficiency(required));
    }
    if let Some(tag) = item
        .tags
        .iter()
        .find(|tag| wearer.forbidden_tags.contains(*tag))
    {
        return Err(EquipError::ForbiddenTag(tag.clone()));
    }
    Ok(())
}

fn is_two_handed(item: &Item) -> bool {
    matches!(&item.item_type, ItemType::Weapon(w) if w.hands_required == 2)
}

/// Moves the item in backpack slot `index` onto the body, returning displaced
/// items to the backpack. Nothing changes on error.
///
/// A two-handed weapon displaces the shield, and a shield displaces a
/// two-handed weapon.
///
/// # Errors
///
/// Returns [`EquipError`] if the item is forbidden, a cursed item would have to
/// move, or the backpack cannot hold what is displaced.
///
/// # Examples
///
/// ```
/// use acrux_domain::inventory::{Equipment, Inventory};
/// use acrux_domain::items::{ItemDatabase, Wearer, equip};
///
/// let items = ItemDatabase::from_ron("[]").expect("empty");
/// let (profs, tags) = Default::default();
/// let wearer = Wearer { proficiencies: &profs, alignment: Default::default(), forbidden_tags: &tags };
/// let result = equip(&mut Inventory::default(), &mut Equipment::default(), 0, &items, wearer);
/// assert!(result.is_err());
/// ```
pub fn equip(
    inventory: &mut Inventory,
    equipment: &mut Equipment,
    index: usize,
    items: &ItemDatabase,
    wearer: Wearer<'_>,
) -> Result<EquipSlot, EquipError> {
    let held = inventory.items.get(index).ok_or(EquipError::EmptySlot)?;
    let item = items
        .get(&held.item_id)
        .ok_or_else(|| EquipError::UnknownItem(held.item_id.clone()))?;
    let slot = slot_for(item, equipment).ok_or(EquipError::NotEquippable)?;
    can_equip(item, wearer)?;

    let mut displaced = vec![slot];
    if is_two_handed(item) {
        displaced.push(EquipSlot::Shield);
    }
    if slot == EquipSlot::Shield
        && equipment
            .get(EquipSlot::Weapon)
            .and_then(|w| items.get(&w.item_id))
            .is_some_and(is_two_handed)
    {
        displaced.push(EquipSlot::Weapon);
    }
    displaced.retain(|s| equipment.get(*s).is_some());
    for occupied in &displaced {
        ensure_removable(equipment, *occupied, items)?;
    }
    if inventory.items.len() - 1 + displaced.len() > Inventory::MAX_ITEMS {
        return Err(EquipError::InventoryFull);
    }

    let taken = inventory.items.remove(index);
    for occupied in displaced {
        if let Some(old) = equipment.take(occupied) {
            inventory.items.push(old);
        }
    }
    equipment.put(slot, taken);
    Ok(slot)
}

fn ensure_removable(
    equipment: &Equipment,
    slot: EquipSlot,
    items: &ItemDatabase,
) -> Result<(), EquipError> {
    match equipment.get(slot).and_then(|s| items.get(&s.item_id)) {
        Some(item) if item.is_cursed => Err(EquipError::Cursed(item.id.clone())),
        _ => Ok(()),
    }
}

/// Moves the item in `slot` back to the backpack.
///
/// # Errors
///
/// Returns [`EquipError`] if the slot is empty, the item is cursed, or the
/// backpack is full.
pub fn unequip(
    inventory: &mut Inventory,
    equipment: &mut Equipment,
    slot: EquipSlot,
    items: &ItemDatabase,
) -> Result<(), EquipError> {
    if equipment.get(slot).is_none() {
        return Err(EquipError::EmptySlot);
    }
    ensure_removable(equipment, slot, items)?;
    if inventory.is_full() {
        return Err(EquipError::InventoryFull);
    }
    if let Some(old) = equipment.take(slot) {
        inventory.items.push(old);
    }
    Ok(())
}

/// Destroys every equipped cursed item (the temple "remove curse" service) and
/// returns their identifiers.
pub fn remove_cursed(equipment: &mut Equipment, items: &ItemDatabase) -> Vec<ContentId> {
    let cursed: Vec<EquipSlot> = equipment
        .iter()
        .filter(|(_, s)| items.get(&s.item_id).is_some_and(|i| i.is_cursed))
        .map(|(slot, _)| slot)
        .collect();
    cursed
        .into_iter()
        .filter_map(|slot| equipment.take(slot))
        .map(|s| s.item_id)
        .collect()
}

/// Total armor class granted by equipped armor and constant bonuses.
#[must_use]
pub fn armor_class_bonus(equipment: &Equipment, items: &ItemDatabase) -> i32 {
    equipment
        .iter()
        .filter_map(|(_, s)| items.get(&s.item_id))
        .map(|item| {
            let armor = match &item.item_type {
                ItemType::Armor(data) => i32::from(data.ac_bonus),
                _ => 0,
            };
            let bonus = match item.constant_bonus {
                Some(b) if b.attribute == BonusAttribute::ArmorClass => i32::from(b.value),
                _ => 0,
            };
            armor + bonus
        })
        .sum()
}

/// The wielded weapon and its statistics.
#[must_use]
pub fn equipped_weapon<'a>(
    equipment: &Equipment,
    items: &'a ItemDatabase,
) -> Option<(&'a Item, &'a WeaponData)> {
    let item = items.get(&equipment.get(EquipSlot::Weapon)?.item_id)?;
    match &item.item_type {
        ItemType::Weapon(data) => Some((item, data)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Option<ContentId> {
        ContentId::new(s).ok()
    }

    #[test]
    fn test_equip_with_restrictions_and_displacement_returns_expected() {
        let items = ItemDatabase::from_ron(include_str!(
            "../../../../data/test_campaign/data/items.ron"
        ));
        let Ok(items) = items else {
            return assert!(items.is_ok());
        };
        let profs: BTreeSet<ContentId> = ["martial_melee", "shield"]
            .into_iter()
            .filter_map(id)
            .collect();
        let tags = BTreeSet::from(["large_weapon".to_string()]);
        let wearer = Wearer {
            proficiencies: &profs,
            alignment: Alignment::Neutral,
            forbidden_tags: &tags,
        };

        // (worn first, then equipped, expected error, backpack size afterwards)
        let cases: [(&[&str], &str, Option<EquipError>, usize); 6] = [
            (&["kite_shield"], "iron_longsword", None, 0),
            (&["kite_shield"], "greatsword", None, 1),
            (&["greatsword"], "kite_shield", None, 1),
            (
                &[],
                "short_bow",
                Some(EquipError::MissingProficiency("martial_ranged")),
                1,
            ),
            (
                &[],
                "halberd",
                Some(EquipError::ForbiddenTag("large_weapon".into())),
                1,
            ),
            (
                &["cursed_blade"],
                "iron_longsword",
                id("cursed_blade").map(EquipError::Cursed),
                1,
            ),
        ];
        for (worn, next, error, backpack) in cases {
            let mut inventory = Inventory::default();
            let mut equipment = Equipment::default();
            for name in worn.iter().copied().chain([next]) {
                let added = id(name).map(|i| inventory.add(i, 0));
                assert_eq!(added, Some(Ok(())));
                if name != next {
                    assert!(equip(&mut inventory, &mut equipment, 0, &items, wearer).is_ok());
                }
            }
            let result = equip(&mut inventory, &mut equipment, 0, &items, wearer);
            assert_eq!(result.err(), error, "{worn:?} then {next}");
            assert_eq!(inventory.items.len(), backpack, "{worn:?} then {next}");
        }
    }

    #[test]
    fn test_slot_for_expanded_paper_doll_slots_routes_and_unequips_cleanly() {
        let items = ItemDatabase::from_ron(include_str!(
            "../../../../data/test_campaign/data/items.ron"
        ));
        let Ok(items) = items else {
            return assert!(items.is_ok());
        };
        let profs: BTreeSet<ContentId> = ["light_armor"].into_iter().filter_map(id).collect();
        let wearer = Wearer {
            proficiencies: &profs,
            alignment: Alignment::Neutral,
            forbidden_tags: &BTreeSet::new(),
        };
        let cases = [
            ("plate_pauldrons", EquipSlot::Shoulders),
            ("knight_cloak", EquipSlot::Cloak),
            ("leather_gloves", EquipSlot::Gloves),
            ("female_leather_pants", EquipSlot::Legs),
            ("leather_boots", EquipSlot::Boots),
            ("travelers_belt", EquipSlot::Belt),
            ("warding_amulet", EquipSlot::Amulet),
            ("silver_ring", EquipSlot::Ring1),
            ("silver_ring", EquipSlot::Ring2),
        ];
        let mut inventory = Inventory::default();
        let mut equipment = Equipment::default();
        for (name, expected_slot) in cases {
            let Some(item_id) = id(name) else {
                return assert!(id(name).is_some());
            };
            assert_eq!(inventory.add(item_id, 0), Ok(()));
            let idx = inventory.items.len() - 1;
            let equipped_slot = equip(&mut inventory, &mut equipment, idx, &items, wearer);
            assert_eq!(equipped_slot, Ok(expected_slot), "item {name}");
            assert!(equipment.get(expected_slot).is_some());
        }
        // Removing every slot returns all items to backpack.
        for (_, slot) in cases {
            assert!(unequip(&mut inventory, &mut equipment, slot, &items).is_ok());
            assert!(equipment.get(slot).is_none());
        }
        assert_eq!(inventory.items.len(), cases.len());
    }
}
