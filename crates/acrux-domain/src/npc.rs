// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! NPC definitions (`npcs.ron`), their services, and merchant stock.

use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors produced when loading NPC data.
#[derive(Error, Debug)]
pub enum NpcDataError {
    /// The RON was malformed.
    #[error("Failed to parse NPC RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two entries share an identifier.
    #[error("Duplicate id '{0}'")]
    Duplicate(ContentId),
}

/// What buying a service does; the caller applies it to the party.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceEffect {
    /// Restore all hit points.
    RestoreHp,
    /// Restore all spell points.
    RestoreSp,
    /// Restore hit points and spell points.
    FullRestore,
    /// Remove one condition.
    CureCondition(ContentId),
    /// Remove every curable condition.
    CureAllConditions,
    /// Return the dead to life.
    Resurrect,
    /// Destroy equipped cursed items.
    RemoveCurse,
    /// A night's lodging: a full rest without food.
    Rest,
}

/// One purchasable service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceEntry {
    /// Identifier within the catalog.
    pub service_id: ContentId,
    /// Price in gold.
    pub cost: u32,
    /// Result of buying it.
    pub effect: ServiceEffect,
    /// Menu text.
    #[serde(default)]
    pub description: String,
}

/// The services an NPC sells.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServiceCatalog {
    /// Services in menu order.
    pub services: Vec<ServiceEntry>,
}

impl ServiceCatalog {
    /// Finds a service by identifier.
    #[must_use]
    pub fn get(&self, service_id: &ContentId) -> Option<&ServiceEntry> {
        self.services.iter().find(|s| &s.service_id == service_id)
    }
}

fn one() -> f32 {
    1.0
}

/// Per-merchant price multipliers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NpcEconomySettings {
    /// Multiplier on the resale value the merchant pays the player.
    #[serde(default = "one")]
    pub buy_rate: f32,
    /// Multiplier on the price the merchant charges the player.
    #[serde(default = "one")]
    pub sell_rate: f32,
}

impl Default for NpcEconomySettings {
    fn default() -> Self {
        Self {
            buy_rate: 1.0,
            sell_rate: 1.0,
        }
    }
}

/// One authored non-player character.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NpcFeatures {
    /// Sells items.
    pub is_merchant: bool,
    /// Rents rooms.
    pub is_innkeeper: bool,
    /// Offers temple services.
    pub is_priest: bool,
    /// Trains character levels.
    pub is_trainer: bool,
    /// Skills this NPC teaches.
    pub trainable_skill_ids: Vec<ContentId>,
}

/// One authored non-player character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NpcDefinition {
    /// Unique identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Flavor text.
    #[serde(default)]
    pub description: String,
    /// Model identifier in `models.ron`.
    #[serde(default)]
    pub model_id: Option<ContentId>,
    /// Dialogue tree identifier.
    #[serde(default)]
    pub dialogue_id: Option<ContentId>,
    /// Quests this NPC gives.
    #[serde(default)]
    pub quest_ids: Vec<ContentId>,
    /// Faction for reputation.
    #[serde(default)]
    pub faction: Option<ContentId>,
    /// Roles.
    #[serde(default)]
    pub features: NpcFeatures,
    /// Merchant stock template identifier.
    #[serde(default)]
    pub stock_template: Option<ContentId>,
    /// Inn, temple, or other services.
    #[serde(default)]
    pub service_catalog: ServiceCatalog,
    /// Price multipliers.
    #[serde(default)]
    pub economy: NpcEconomySettings,
    /// Base fee per level for training.
    #[serde(default)]
    pub training_fee_base: u32,
    /// Script hooks bound to this content.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

impl NpcDefinition {
    /// Gold charged to train a character who is currently `level`.
    #[must_use]
    pub const fn training_fee(&self, level: u32) -> u32 {
        self.training_fee_base.saturating_mul(level)
    }
}

/// All NPCs keyed by identifier.
#[derive(Debug, Clone, Default)]
pub struct NpcDatabase {
    npcs: BTreeMap<ContentId, NpcDefinition>,
}

impl NpcDatabase {
    /// Parses `npcs.ron`, a list of NPCs.
    ///
    /// # Errors
    ///
    /// Returns [`NpcDataError`] for bad RON or duplicate identifiers.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::npc::NpcDatabase;
    ///
    /// assert!(NpcDatabase::from_ron("[]").is_ok());
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, NpcDataError> {
        let mut db = Self::default();
        for npc in ron::from_str::<Vec<NpcDefinition>>(text)? {
            let id = npc.id.clone();
            if db.npcs.insert(id.clone(), npc).is_some() {
                return Err(NpcDataError::Duplicate(id));
            }
        }
        Ok(db)
    }

    /// Looks up an NPC.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&NpcDefinition> {
        self.npcs.get(id)
    }

    /// All NPCs in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &NpcDefinition> {
        self.npcs.values()
    }
}

/// One line of merchant stock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockEntry {
    /// Item sold.
    pub item_id: ContentId,
    /// Units available.
    pub quantity: u8,
    /// Price replacing the item's `base_cost`.
    #[serde(default)]
    pub override_price: Option<u32>,
}

/// Authored stock (`npc_stock_templates.ron`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MerchantStockTemplate {
    /// Unique identifier.
    pub id: ContentId,
    /// Items restocked daily.
    pub entries: Vec<StockEntry>,
    /// Rare items that rotate through the shop.
    #[serde(default)]
    pub magic_item_pool: Vec<ContentId>,
    /// How many rare items are offered at once.
    #[serde(default)]
    pub magic_slot_count: u8,
    /// Days between rotations.
    #[serde(default)]
    pub magic_refresh_days: u32,
}

/// All stock templates keyed by identifier.
#[derive(Debug, Clone, Default)]
pub struct StockTemplateDatabase {
    templates: BTreeMap<ContentId, MerchantStockTemplate>,
}

impl StockTemplateDatabase {
    /// Parses `npc_stock_templates.ron`.
    ///
    /// # Errors
    ///
    /// Returns [`NpcDataError`] for bad RON or duplicate identifiers.
    pub fn from_ron(text: &str) -> Result<Self, NpcDataError> {
        let mut db = Self::default();
        for template in ron::from_str::<Vec<MerchantStockTemplate>>(text)? {
            let id = template.id.clone();
            if db.templates.insert(id.clone(), template).is_some() {
                return Err(NpcDataError::Duplicate(id));
            }
        }
        Ok(db)
    }

    /// Looks up a template.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&MerchantStockTemplate> {
        self.templates.get(id)
    }

    /// All templates in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &MerchantStockTemplate> {
        self.templates.values()
    }
}

/// A merchant's current stock, saved with the game.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MerchantState {
    /// Current stock lines.
    pub stock: Vec<StockEntry>,
    /// Rare items currently offered.
    pub magic_slots: Vec<ContentId>,
    /// Day of the last daily restock.
    pub last_restock_day: u32,
    /// Day of the last rare item rotation.
    pub last_magic_refresh_day: u32,
}

/// SplitMix64, so rotations are reproducible from a seed without an RNG crate.
const fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl MerchantState {
    /// Opens a shop on `day` with the template's stock.
    #[must_use]
    pub fn from_template(template: &MerchantStockTemplate, day: u32, seed: u64) -> Self {
        let mut state = Self {
            stock: template.entries.clone(),
            magic_slots: Vec::new(),
            last_restock_day: day,
            last_magic_refresh_day: day,
        };
        state.rotate_magic(template, seed);
        state
    }

    /// Restocks on a new day and rotates rare items when due.
    pub fn restock(&mut self, template: &MerchantStockTemplate, day: u32, seed: u64) {
        if day <= self.last_restock_day {
            return;
        }
        self.last_restock_day = day;
        for entry in &template.entries {
            match self.stock.iter_mut().find(|e| e.item_id == entry.item_id) {
                Some(current) => current.quantity = current.quantity.max(entry.quantity),
                None => self.stock.push(entry.clone()),
            }
        }
        if template.magic_refresh_days > 0
            && day - self.last_magic_refresh_day >= template.magic_refresh_days
        {
            self.last_magic_refresh_day = day;
            self.rotate_magic(template, seed);
        }
    }

    fn rotate_magic(&mut self, template: &MerchantStockTemplate, seed: u64) {
        let old = std::mem::take(&mut self.magic_slots);
        self.stock.retain(|e| !old.contains(&e.item_id));
        let mut pool: Vec<&ContentId> = template.magic_item_pool.iter().collect();
        let mut state = seed;
        while self.magic_slots.len() < usize::from(template.magic_slot_count) && !pool.is_empty() {
            state = mix(state);
            let pick = pool.swap_remove((state % pool.len() as u64) as usize);
            if self.stock.iter().all(|e| &e.item_id != pick) {
                self.magic_slots.push(pick.clone());
                self.stock.push(StockEntry {
                    item_id: pick.clone(),
                    quantity: 1,
                    override_price: None,
                });
            }
        }
    }

    /// The stock line for `item_id`.
    #[must_use]
    pub fn entry(&self, item_id: &ContentId) -> Option<&StockEntry> {
        self.stock.iter().find(|e| &e.item_id == item_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fixture_npcs_and_templates_load_and_restock() {
        let npcs = NpcDatabase::from_ron(include_str!("../../../data/test_campaign/data/npcs.ron"));
        assert!(npcs.is_ok(), "{:?}", npcs.err());
        let templates = StockTemplateDatabase::from_ron(include_str!(
            "../../../data/test_campaign/data/npc_stock_templates.ron"
        ));
        assert!(templates.is_ok(), "{:?}", templates.err());
        let template = templates.ok().and_then(|db| db.iter().next().cloned());
        let Some(template) = template else {
            return assert!(template.is_some());
        };

        let mut state = MerchantState::from_template(&template, 1, 7);
        assert_eq!(state, MerchantState::from_template(&template, 1, 7));
        assert_eq!(
            state.magic_slots.len(),
            usize::from(template.magic_slot_count)
        );
        for entry in &mut state.stock {
            entry.quantity = 0;
        }
        state.restock(&template, 1, 8);
        assert!(state.stock.iter().all(|e| e.quantity == 0), "same day");
        state.restock(&template, 2, 8);
        assert!(
            template
                .entries
                .iter()
                .all(|e| state.entry(&e.item_id).map(|s| s.quantity) == Some(e.quantity))
        );
    }
}
