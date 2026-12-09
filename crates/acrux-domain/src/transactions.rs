// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Buying, selling, transferring, dropping, and paying for services.
//!
//! Every function leaves its arguments unchanged when it returns an error.

use crate::inventory::{Inventory, InventorySlot};
use crate::items::ItemDatabase;
use crate::npc::{MerchantState, NpcDefinition, ServiceEffect};
use crate::types::ContentId;
use thiserror::Error;

/// Why a transaction was refused.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum TransactionError {
    /// The party cannot afford it.
    #[error("Not enough gold: have {have}, need {need}")]
    InsufficientGold {
        /// Party gold.
        have: u64,
        /// Price.
        need: u64,
    },
    /// The backpack is full.
    #[error("Inventory is full")]
    InventoryFull,
    /// The merchant does not carry it.
    #[error("'{0}' is not for sale here")]
    NotSold(ContentId),
    /// The merchant has none left.
    #[error("'{0}' is out of stock")]
    OutOfStock(ContentId),
    /// No item in that slot.
    #[error("That slot is empty")]
    EmptySlot,
    /// The item is not in the database.
    #[error("Item '{0}' is not defined")]
    UnknownItem(ContentId),
    /// Quest key items stay with the party.
    #[error("'{0}' cannot be sold or dropped")]
    KeyItem(ContentId),
    /// The NPC does not offer that service.
    #[error("Service '{0}' is not offered")]
    UnknownService(ContentId),
}

fn pay(gold: &mut u64, price: u32) -> Result<(), TransactionError> {
    let need = u64::from(price);
    if *gold < need {
        return Err(TransactionError::InsufficientGold { have: *gold, need });
    }
    *gold -= need;
    Ok(())
}

fn scaled(value: u32, rate: f32) -> u32 {
    // Float-to-int casts saturate, so negative rates yield zero.
    (f64::from(value) * f64::from(rate)).round() as u32
}

/// Price the merchant charges for `item_id`.
///
/// # Errors
///
/// Returns [`TransactionError`] if the item is unknown or not stocked.
pub fn buy_price(
    merchant: &MerchantState,
    npc: &NpcDefinition,
    item_id: &ContentId,
    items: &ItemDatabase,
) -> Result<u32, TransactionError> {
    let item = items
        .get(item_id)
        .ok_or_else(|| TransactionError::UnknownItem(item_id.clone()))?;
    let entry = merchant
        .entry(item_id)
        .ok_or_else(|| TransactionError::NotSold(item_id.clone()))?;
    Ok(scaled(
        entry.override_price.unwrap_or(item.base_cost),
        npc.economy.sell_rate,
    ))
}

/// Price the merchant pays for `item_id`, at least one gold.
///
/// # Errors
///
/// Returns [`TransactionError`] if the item is unknown or a key item.
pub fn sell_price(
    npc: &NpcDefinition,
    item_id: &ContentId,
    items: &ItemDatabase,
) -> Result<u32, TransactionError> {
    let item = items
        .get(item_id)
        .ok_or_else(|| TransactionError::UnknownItem(item_id.clone()))?;
    if item.is_key_item() {
        return Err(TransactionError::KeyItem(item_id.clone()));
    }
    Ok(scaled(item.resale_value(), npc.economy.buy_rate).max(1))
}

/// Buys one unit into `inventory` and returns the price paid.
///
/// # Errors
///
/// Returns [`TransactionError`] if stock, space, or gold is missing.
pub fn buy_item(
    gold: &mut u64,
    inventory: &mut Inventory,
    merchant: &mut MerchantState,
    npc: &NpcDefinition,
    item_id: &ContentId,
    items: &ItemDatabase,
) -> Result<u32, TransactionError> {
    let price = buy_price(merchant, npc, item_id, items)?;
    let charges = items.get(item_id).map_or(0, |i| i.max_charges);
    let entry = merchant
        .stock
        .iter_mut()
        .find(|e| &e.item_id == item_id)
        .ok_or_else(|| TransactionError::NotSold(item_id.clone()))?;
    if entry.quantity == 0 {
        return Err(TransactionError::OutOfStock(item_id.clone()));
    }
    if inventory.is_full() {
        return Err(TransactionError::InventoryFull);
    }
    pay(gold, price)?;
    entry.quantity -= 1;
    inventory
        .add(item_id.clone(), charges)
        .map_err(|_| TransactionError::InventoryFull)?;
    Ok(price)
}

/// Sells the item in backpack slot `index` and returns the gold received.
///
/// # Errors
///
/// Returns [`TransactionError`] if the slot is empty or the item cannot be sold.
pub fn sell_item(
    gold: &mut u64,
    inventory: &mut Inventory,
    index: usize,
    merchant: &mut MerchantState,
    npc: &NpcDefinition,
    items: &ItemDatabase,
) -> Result<u32, TransactionError> {
    let item_id = inventory
        .items
        .get(index)
        .map(|s| s.item_id.clone())
        .ok_or(TransactionError::EmptySlot)?;
    let price = sell_price(npc, &item_id, items)?;
    inventory.items.remove(index);
    *gold = gold.saturating_add(u64::from(price));
    if let Some(entry) = merchant.stock.iter_mut().find(|e| e.item_id == item_id) {
        entry.quantity = entry.quantity.saturating_add(1);
    }
    Ok(price)
}

/// Moves the item in `from` slot `index` into `to`.
///
/// # Errors
///
/// Returns [`TransactionError`] if the slot is empty or `to` is full.
///
/// # Examples
///
/// ```
/// use acrux_domain::inventory::Inventory;
/// use acrux_domain::transactions::{TransactionError, transfer_item};
///
/// let result = transfer_item(&mut Inventory::default(), &mut Inventory::default(), 0);
/// assert_eq!(result, Err(TransactionError::EmptySlot));
/// ```
pub fn transfer_item(
    from: &mut Inventory,
    to: &mut Inventory,
    index: usize,
) -> Result<(), TransactionError> {
    if index >= from.items.len() {
        return Err(TransactionError::EmptySlot);
    }
    if to.is_full() {
        return Err(TransactionError::InventoryFull);
    }
    to.items.push(from.items.remove(index));
    Ok(())
}

/// Removes an item so the caller can place it in the world.
///
/// # Errors
///
/// Returns [`TransactionError`] if the slot is empty or holds a key item.
pub fn drop_item(
    inventory: &mut Inventory,
    index: usize,
    items: &ItemDatabase,
) -> Result<InventorySlot, TransactionError> {
    let slot = inventory
        .items
        .get(index)
        .ok_or(TransactionError::EmptySlot)?;
    if items.get(&slot.item_id).is_some_and(|i| i.is_key_item()) {
        return Err(TransactionError::KeyItem(slot.item_id.clone()));
    }
    Ok(inventory.items.remove(index))
}

/// Pays for a service and returns the effect for the caller to apply.
///
/// # Errors
///
/// Returns [`TransactionError`] if the service is unknown or unaffordable.
pub fn purchase_service(
    gold: &mut u64,
    npc: &NpcDefinition,
    service_id: &ContentId,
) -> Result<ServiceEffect, TransactionError> {
    let service = npc
        .service_catalog
        .get(service_id)
        .ok_or_else(|| TransactionError::UnknownService(service_id.clone()))?;
    pay(gold, service.cost)?;
    Ok(service.effect.clone())
}

/// Pays a trainer to level a character who is currently `level`.
///
/// # Errors
///
/// Returns [`TransactionError::InsufficientGold`] if unaffordable.
pub fn pay_training(
    gold: &mut u64,
    npc: &NpcDefinition,
    level: u32,
) -> Result<u32, TransactionError> {
    let fee = npc.training_fee(level);
    pay(gold, fee)?;
    Ok(fee)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::npc::{NpcDatabase, StockTemplateDatabase};

    #[test]
    fn test_buy_and_sell_with_various_states_returns_expected() {
        let items =
            ItemDatabase::from_ron(include_str!("../../../data/test_campaign/data/items.ron"));
        let npcs = NpcDatabase::from_ron(include_str!("../../../data/test_campaign/data/npcs.ron"));
        let templates = StockTemplateDatabase::from_ron(include_str!(
            "../../../data/test_campaign/data/npc_stock_templates.ron"
        ));
        let ids = (
            ContentId::new("smith_oren"),
            ContentId::new("smith_stock"),
            ContentId::new("iron_longsword"),
        );
        let (Ok(items), Ok(npcs), Ok(templates), (Ok(smith), Ok(stock), Ok(sword))) =
            (items, npcs, templates, ids)
        else {
            return assert!(false_fixture());
        };
        let (Some(npc), Some(template)) = (npcs.get(&smith), templates.get(&stock)) else {
            return assert!(false_fixture());
        };
        let mut merchant = MerchantState::from_template(template, 1, 1);
        let mut inventory = Inventory::default();

        let mut gold = 5;
        let poor = buy_item(
            &mut gold,
            &mut inventory,
            &mut merchant,
            npc,
            &sword,
            &items,
        );
        assert!(matches!(
            poor,
            Err(TransactionError::InsufficientGold { .. })
        ));
        assert_eq!((gold, inventory.items.len()), (5, 0));

        let mut gold = 1000;
        let paid = buy_item(
            &mut gold,
            &mut inventory,
            &mut merchant,
            npc,
            &sword,
            &items,
        );
        assert_eq!(paid, Ok(60), "base 50 at sell_rate 1.2");
        let earned = sell_item(&mut gold, &mut inventory, 0, &mut merchant, npc, &items);
        assert_eq!(earned, Ok(20), "resale 25 at buy_rate 0.8");
        assert_eq!(gold, 960);

        let key = ContentId::new("crypt_key").map(|k| inventory.add(k, 0));
        assert_eq!(key, Ok(Ok(())));
        let sold = sell_item(&mut gold, &mut inventory, 0, &mut merchant, npc, &items);
        assert!(matches!(sold, Err(TransactionError::KeyItem(_))));
        assert!(matches!(
            drop_item(&mut inventory, 0, &items),
            Err(TransactionError::KeyItem(_))
        ));
    }

    fn false_fixture() -> bool {
        false
    }
}
