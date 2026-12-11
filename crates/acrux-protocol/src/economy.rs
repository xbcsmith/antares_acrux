// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Inventory, merchant, service, training, rest, and spell commands and events.
//!
//! Every command names the party member it acts on by runtime [`EntityUid`];
//! every event carries the full updated values a UI needs to redraw, so a
//! client never has to read simulation state back.

use acrux_domain::conditions::{ActiveCondition, BuffKind};
use acrux_domain::inventory::{EquipSlot, Equipment, Inventory};
use acrux_domain::npc::{ServiceEffect, StockEntry};
use acrux_domain::resources::RestDuration;
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// Commands that change belongings, gold, and character growth.
///
/// # Examples
///
/// ```
/// use acrux_domain::resources::RestDuration;
/// use acrux_protocol::economy::EconomyCommand;
///
/// let rest = EconomyCommand::Rest { duration: RestDuration::Long };
/// let text = ron::to_string(&rest).expect("serializes");
/// assert_eq!(ron::from_str::<EconomyCommand>(&text).expect("parses"), rest);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EconomyCommand {
    /// Wield or wear a backpack item.
    Equip {
        /// Owner.
        member: EntityUid,
        /// Backpack slot.
        inventory_index: usize,
    },
    /// Return an equipped item to the backpack.
    Unequip {
        /// Owner.
        member: EntityUid,
        /// Slot to empty.
        slot: EquipSlot,
    },
    /// Use a consumable on a party member.
    UseItem {
        /// Owner of the item.
        member: EntityUid,
        /// Backpack slot.
        inventory_index: usize,
        /// Who it is used on.
        target: EntityUid,
    },
    /// Throw an item away.
    DropItem {
        /// Owner.
        member: EntityUid,
        /// Backpack slot.
        inventory_index: usize,
    },
    /// Hand an item to another member.
    TransferItem {
        /// Giver.
        from: EntityUid,
        /// Receiver.
        to: EntityUid,
        /// Backpack slot of the giver.
        inventory_index: usize,
    },
    /// Move an item from a container into a member's backpack.
    TakeFromContainer {
        /// Container interactable.
        container: EntityUid,
        /// Receiver.
        member: EntityUid,
        /// Slot within the container.
        container_index: usize,
    },
    /// Move an item from a member's backpack into a container.
    PutInContainer {
        /// Container interactable.
        container: EntityUid,
        /// Giver.
        member: EntityUid,
        /// Backpack slot.
        inventory_index: usize,
    },
    /// Open a merchant's stock, restocking it for the current day.
    OpenShop {
        /// Merchant NPC.
        npc_id: ContentId,
    },
    /// Buy one item from a merchant.
    Buy {
        /// Merchant NPC.
        npc_id: ContentId,
        /// Receiver.
        member: EntityUid,
        /// Item to buy.
        item_id: ContentId,
    },
    /// Sell one item to a merchant.
    Sell {
        /// Merchant NPC.
        npc_id: ContentId,
        /// Seller.
        member: EntityUid,
        /// Backpack slot.
        inventory_index: usize,
    },
    /// Buy an inn or temple service.
    PurchaseService {
        /// Service NPC.
        npc_id: ContentId,
        /// Service in the NPC's catalog.
        service_id: ContentId,
        /// Who it is for; ignored by party-wide services such as `Rest`.
        target: EntityUid,
    },
    /// Pay a trainer to raise a member one level.
    Train {
        /// Trainer NPC.
        npc_id: ContentId,
        /// Member to train.
        member: EntityUid,
    },
    /// Learn a spell from a trainer for a fee.
    LearnSpell {
        /// Student.
        member: EntityUid,
        /// Spell to learn.
        spell_id: ContentId,
        /// Trainer NPC who teaches it.
        npc_id: ContentId,
    },
    /// Take a character waiting at an innkeeper's into the party.
    JoinFromInn {
        /// Innkeeper.
        npc_id: ContentId,
        /// Character.
        character_id: ContentId,
    },
    /// Leave a party member at an innkeeper's.
    LeaveAtInn {
        /// Innkeeper.
        npc_id: ContentId,
        /// Party member.
        member: EntityUid,
    },
    /// Rest in the field, eating party food.
    Rest {
        /// How long.
        duration: RestDuration,
    },
    /// Cast a spell outside combat (healing, cures, buffs, resurrection).
    CastSpell {
        /// Caster.
        caster: EntityUid,
        /// Spell in `spells.ron`.
        spell_id: ContentId,
        /// Target member; ignored by party-wide and self spells.
        target: EntityUid,
    },
}

/// What a consumable did, in terms a UI can show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemEffect {
    /// Hit points restored.
    Healed(u16),
    /// Spell points restored.
    RestoredSp(u16),
    /// An attribute or resistance was boosted.
    Boosted,
    /// A condition was removed.
    Cured(ContentId),
    /// Food was eaten.
    Ate(u8),
    /// The target was raised with this many hit points.
    Resurrected(u16),
    /// The target learned a spell.
    LearnedSpell(ContentId),
    /// The item cast a spell.
    CastSpell(ContentId),
}

/// What one spell effect did to its target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpellOutcome {
    /// Hit points restored.
    Healed(u32),
    /// A condition was removed.
    Cured(ContentId),
    /// A party buff started.
    Buffed {
        /// Kind.
        kind: BuffKind,
        /// Strength.
        magnitude: u8,
        /// Minutes it lasts.
        minutes: u32,
    },
    /// The target was raised with this many hit points.
    Resurrected(u16),
}

/// Events describing economy and growth changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EconomyEvent {
    /// A member's backpack or equipment changed.
    InventoryChanged {
        /// Owner.
        member: EntityUid,
        /// New backpack.
        inventory: Inventory,
        /// New equipment.
        equipment: Equipment,
    },
    /// Party gold changed.
    GoldChanged {
        /// New total.
        gold: u64,
    },
    /// A container's contents changed.
    ContainerChanged {
        /// Container interactable.
        container: EntityUid,
        /// New contents.
        contents: Inventory,
    },
    /// A merchant's stock, sent when a shop opens and after each trade.
    MerchantStock {
        /// Merchant NPC.
        npc_id: ContentId,
        /// Current stock.
        stock: Vec<StockEntry>,
    },
    /// An item was bought.
    ItemBought {
        /// Merchant NPC.
        npc_id: ContentId,
        /// Receiver.
        member: EntityUid,
        /// Item.
        item_id: ContentId,
        /// Gold paid.
        price: u32,
    },
    /// An item was sold.
    ItemSold {
        /// Merchant NPC.
        npc_id: ContentId,
        /// Seller.
        member: EntityUid,
        /// Item.
        item_id: ContentId,
        /// Gold received.
        price: u32,
    },
    /// A service was bought.
    ServicePurchased {
        /// Service NPC.
        npc_id: ContentId,
        /// Service.
        service_id: ContentId,
        /// Gold paid.
        price: u32,
        /// What it did.
        effect: ServiceEffect,
    },
    /// A consumable was used.
    ItemUsed {
        /// Owner.
        member: EntityUid,
        /// Target.
        target: EntityUid,
        /// Item.
        item_id: ContentId,
        /// Result.
        effect: ItemEffect,
    },
    /// A member's hit points or spell points changed.
    VitalsChanged {
        /// Member.
        member: EntityUid,
        /// Current hit points.
        hp: u32,
        /// Maximum hit points.
        max_hp: u32,
        /// Current spell points.
        sp: u32,
        /// Maximum spell points.
        max_sp: u32,
    },
    /// A member's conditions changed.
    ConditionsChanged {
        /// Member.
        member: EntityUid,
        /// All active conditions.
        conditions: Vec<ActiveCondition>,
    },
    /// A member gained a level.
    /// The party earned experience from a quest or conversation.
    ExperienceGained {
        /// Total before it is split between the members.
        amount: u32,
    },
    /// A member reached a new level.
    LeveledUp {
        /// Member.
        member: EntityUid,
        /// New level.
        level: u32,
        /// Maximum hit points gained.
        hp_gained: u16,
        /// Maximum spell points gained.
        sp_gained: u16,
    },
    /// A member learned a spell.
    SpellLearned {
        /// Member.
        member: EntityUid,
        /// Spell.
        spell_id: ContentId,
    },
    /// A spell was cast outside combat.
    SpellCast {
        /// Caster.
        caster: EntityUid,
        /// Spell.
        spell_id: ContentId,
        /// Target, or the caster for party-wide spells.
        target: EntityUid,
        /// Spell points spent.
        sp_cost: u16,
        /// Effects.
        outcomes: Vec<SpellOutcome>,
    },
    /// The spell fizzled and spent its spell points.
    SpellFizzled {
        /// Caster.
        caster: EntityUid,
        /// Spell.
        spell_id: ContentId,
    },
    /// A character joined or left the travelling party.
    RosterChanged {
        /// Display name.
        name: String,
        /// `true` when joining.
        joined: bool,
    },
    /// The party rested.
    Rested {
        /// How long.
        duration: RestDuration,
        /// Hours that passed.
        hours: u32,
        /// Food units eaten.
        food_eaten: u32,
    },
    /// A cursed item was destroyed.
    CurseRemoved {
        /// Member.
        member: EntityUid,
        /// Destroyed items.
        items: Vec<ContentId>,
    },
}
