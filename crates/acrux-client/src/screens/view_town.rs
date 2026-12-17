// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! View-models for the merchant, inn, temple, training, spellbook, container,
//! and rest screens.

use super::view_items::{ItemRow, item_kind_label, item_rows};
use acrux_domain::inventory::Inventory;
use acrux_domain::items::{ConsumableEffect, ItemType};
use acrux_domain::magic::{SpellContext, SpellTarget};
use acrux_domain::npc::{MerchantState, NpcDefinition, ServiceEffect};
use acrux_domain::party::{Character, Party};
use acrux_domain::progression::{can_level_up, training_cost};
use acrux_domain::resources::RestDuration;
use acrux_domain::rules::RulesContent;
use acrux_domain::transactions::{buy_price, sell_price};
use acrux_domain::types::{ContentId, EntityUid};

/// One line of merchant stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyRow {
    /// Item sold.
    pub item_id: ContentId,
    /// Display name.
    pub name: String,
    /// Short kind label.
    pub kind: &'static str,
    /// Units left.
    pub quantity: u8,
    /// Price in gold.
    pub price: u32,
    /// Whether the party can pay and the buyer has room.
    pub can_buy: bool,
    /// The buyer's reason it cannot be worn, `None` when it can or is not wearable gear.
    pub buyer_note: Option<String>,
}

/// One backpack item the merchant would buy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellRow {
    /// Backpack index.
    pub index: usize,
    /// Display name.
    pub name: String,
    /// Gold offered.
    pub price: u32,
}

/// The merchant screen for one buyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerchantView {
    /// Merchant name.
    pub npc_name: String,
    /// Party gold.
    pub gold: u64,
    /// Stock for sale.
    pub buy: Vec<BuyRow>,
    /// Items the buyer can sell.
    pub sell: Vec<SellRow>,
}

/// Builds the merchant screen. Gold is party-wide, and `buyer` is whose
/// backpack receives and supplies the goods.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::merchant_view;
/// use acrux_domain::npc::NpcDefinition;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// let npc: NpcDefinition = ron::from_str(r#"(id: "smith", name: "Oren")"#).expect("npc");
/// let view = merchant_view(&npc, None, party.lead(), 10, &RulesContent::default());
/// assert!(view.buy.is_empty() && view.sell.is_empty());
/// ```
#[must_use]
pub fn merchant_view(
    npc: &NpcDefinition,
    state: Option<&MerchantState>,
    buyer: &Character,
    gold: u64,
    rules: &RulesContent,
) -> MerchantView {
    let full = buyer.sheet.as_ref().is_none_or(|s| s.inventory.is_full());
    let buy = state
        .map(|state| {
            state
                .stock
                .iter()
                .filter(|entry| entry.quantity > 0)
                .filter_map(|entry| {
                    let item = rules.items.get(&entry.item_id)?;
                    let price = buy_price(state, npc, &entry.item_id, &rules.items).ok()?;
                    let wearable = matches!(
                        item.item_type,
                        ItemType::Weapon(_) | ItemType::Armor(_) | ItemType::Accessory(_)
                    );
                    let buyer_note = wearable
                        .then(|| super::view_items::equip_status(item, buyer, rules).err())
                        .flatten();
                    Some(BuyRow {
                        item_id: entry.item_id.clone(),
                        name: item.name.clone(),
                        kind: item_kind_label(item),
                        quantity: entry.quantity,
                        price,
                        can_buy: gold >= u64::from(price) && !full,
                        buyer_note,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let sell = buyer
        .sheet
        .as_ref()
        .map(|sheet| {
            sheet
                .inventory
                .items
                .iter()
                .enumerate()
                .filter_map(|(index, slot)| {
                    let price = sell_price(npc, &slot.item_id, &rules.items).ok()?;
                    let name = rules.items.get(&slot.item_id)?.name.clone();
                    Some(SellRow { index, name, price })
                })
                .collect()
        })
        .unwrap_or_default();
    MerchantView {
        npc_name: npc.name.clone(),
        gold,
        buy,
        sell,
    }
}

/// Whether a service does anything for a member in the given state.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::service_applicable;
/// use acrux_domain::npc::ServiceEffect;
///
/// assert!(service_applicable(&ServiceEffect::Resurrect, false));
/// assert!(!service_applicable(&ServiceEffect::Resurrect, true));
/// assert!(service_applicable(&ServiceEffect::RestoreHp, true));
/// assert!(!service_applicable(&ServiceEffect::RestoreHp, false));
/// ```
#[must_use]
pub const fn service_applicable(effect: &ServiceEffect, alive: bool) -> bool {
    match effect {
        ServiceEffect::Resurrect => !alive,
        ServiceEffect::Rest => true,
        _ => alive,
    }
}

/// One service an inn or temple sells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRow {
    /// Service identifier.
    pub service_id: ContentId,
    /// Description shown to the player.
    pub description: String,
    /// Price in gold.
    pub cost: u32,
    /// Whether it affects the whole party rather than one target.
    pub party_wide: bool,
    /// Whether the party can pay.
    pub affordable: bool,
    /// Whether it does anything for the chosen target.
    pub applicable: bool,
}

/// Builds the service rows for `target`, or for the party when `target` is
/// `None`.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::service_rows;
/// use acrux_domain::npc::NpcDefinition;
///
/// let npc: NpcDefinition = ron::from_str(
///     r#"(id: "mara", name: "Mara", service_catalog: (services: [
///         (service_id: "room", cost: 10, effect: Rest),
///         (service_id: "heal", cost: 20, effect: RestoreHp),
///     ]))"#,
/// ).expect("npc");
/// let rows = service_rows(&npc, 15, Some(true));
/// assert!(rows[0].affordable && rows[0].party_wide);
/// assert!(!rows[1].affordable);
/// ```
#[must_use]
pub fn service_rows(npc: &NpcDefinition, gold: u64, target_alive: Option<bool>) -> Vec<ServiceRow> {
    npc.service_catalog
        .services
        .iter()
        .map(|service| ServiceRow {
            service_id: service.service_id.clone(),
            description: if service.description.is_empty() {
                service.service_id.to_string()
            } else {
                service.description.clone()
            },
            cost: service.cost,
            party_wide: matches!(service.effect, ServiceEffect::Rest),
            affordable: gold >= u64::from(service.cost),
            applicable: target_alive
                .is_some_and(|alive| service_applicable(&service.effect, alive)),
        })
        .collect()
}

/// A member a screen can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberChoice {
    /// Runtime identifier.
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Whether any hit points remain.
    pub alive: bool,
}

/// The party as choices, in slot order.
#[must_use]
pub fn member_choices(party: &Party) -> Vec<MemberChoice> {
    party
        .members()
        .iter()
        .map(|m| MemberChoice {
            uid: m.uid,
            name: m.name.clone(),
            alive: m.hp > 0,
        })
        .collect()
}

/// One member's line on the training screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingRow {
    /// Member.
    pub member: EntityUid,
    /// Display name.
    pub name: String,
    /// Current level.
    pub level: u32,
    /// Experience held.
    pub experience: u64,
    /// Experience the next level needs.
    pub next_level_xp: u64,
    /// Gold the trainer charges.
    pub cost: u64,
    /// Whether training can be bought now.
    pub can_train: bool,
    /// Why not, when it cannot.
    pub note: Option<&'static str>,
}

/// Builds the training screen rows.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::training_rows;
/// use acrux_domain::npc::NpcDefinition;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// let npc: NpcDefinition = ron::from_str(r#"(id: "ilse", name: "Ilse")"#).expect("npc");
/// // Members without a character sheet cannot train.
/// assert!(training_rows(&npc, &party, &RulesContent::default()).is_empty());
/// ```
#[must_use]
pub fn training_rows(npc: &NpcDefinition, party: &Party, rules: &RulesContent) -> Vec<TrainingRow> {
    party
        .members()
        .iter()
        .filter_map(|member| {
            let sheet = member.sheet.as_ref()?;
            let cost = training_cost(
                sheet.level,
                u64::from(
                    rules
                        .levels
                        .system
                        .leveling
                        .trainer_base_cost
                        .unwrap_or(npc.training_fee_base),
                ),
            );
            let ready = can_level_up(sheet, &rules.levels);
            let affordable = party.gold >= cost;
            let note = if !sheet.is_alive() {
                Some("is dead")
            } else if !ready {
                Some("needs more experience")
            } else if !affordable {
                Some("cannot afford the fee")
            } else {
                None
            };
            Some(TrainingRow {
                member: member.uid,
                name: member.name.clone(),
                level: sheet.level,
                experience: sheet.experience,
                next_level_xp: rules.levels.xp_for_level(&sheet.class_id, sheet.level + 1),
                cost,
                can_train: note.is_none(),
                note,
            })
        })
        .collect()
}

/// A spell a trainer will teach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TutorRow {
    /// Spell identifier.
    pub spell_id: ContentId,
    /// Display name.
    pub name: String,
    /// Spell level.
    pub level: u8,
    /// Gold the trainer charges.
    pub fee: u32,
    /// Whether the member knows it.
    pub known: bool,
    /// Whether the party can pay for it.
    pub affordable: bool,
}

/// Builds the spells a trainer can teach `member`, lowest level first.
#[must_use]
pub fn tutor_rows(
    npc: &NpcDefinition,
    member: &Character,
    gold: u64,
    rules: &RulesContent,
) -> Vec<TutorRow> {
    let Some(sheet) = &member.sheet else {
        return Vec::new();
    };
    let mut rows: Vec<TutorRow> = rules
        .spells
        .iter()
        .map(|spell| {
            let fee = npc.training_fee(u32::from(spell.level));
            TutorRow {
                spell_id: spell.id.clone(),
                name: spell.name.clone(),
                level: spell.level,
                fee,
                known: sheet.known_spells.contains(&spell.id),
                affordable: gold >= u64::from(fee),
            }
        })
        .collect();
    rows.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// One known spell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellRow {
    /// Spell identifier.
    pub spell_id: ContentId,
    /// Display name.
    pub name: String,
    /// School label.
    pub school: String,
    /// Spell level.
    pub level: u8,
    /// Spell points to cast.
    pub sp_cost: u16,
    /// Rules text.
    pub description: String,
    /// What it must be aimed at.
    pub target: SpellTarget,
    /// Whether it can be cast right now, or why not.
    pub usable: Result<(), &'static str>,
}

/// Builds a member's spellbook. In combat a spell can be selected for casting
/// when its context allows it; outside combat it can be cast when it is not
/// combat-only.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::spell_rows;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// assert!(spell_rows(party.lead(), &RulesContent::default(), false).is_empty());
/// ```
#[must_use]
pub fn spell_rows(member: &Character, rules: &RulesContent, in_combat: bool) -> Vec<SpellRow> {
    let Some(sheet) = &member.sheet else {
        return Vec::new();
    };
    let mut rows: Vec<SpellRow> = sheet
        .known_spells
        .iter()
        .filter_map(|id| rules.spells.get(id))
        .map(|spell| {
            let usable = if !sheet.is_alive() {
                Err("is unconscious")
            } else if sheet.sp.current < spell.sp_cost {
                Err("not enough spell points")
            } else {
                match (spell.context, in_combat) {
                    (SpellContext::CombatOnly, false) => Err("can only be cast in combat"),
                    (SpellContext::ExplorationOnly | SpellContext::OutdoorOnly, true) => {
                        Err("cannot be cast in combat")
                    }
                    _ => Ok(()),
                }
            };
            SpellRow {
                spell_id: spell.id.clone(),
                name: spell.name.clone(),
                school: format!("{:?}", spell.school),
                level: spell.level,
                sp_cost: spell.sp_cost,
                description: spell.description.clone(),
                target: spell.target,
                usable,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// A member's vitals on the rest screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VitalsRow {
    /// Display name.
    pub name: String,
    /// Hit points as `(current, max)`.
    pub hp: (u32, u32),
    /// Spell points as `(current, max)`.
    pub sp: (u32, u32),
}

/// The rest screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestView {
    /// Whether the party can rest now.
    pub available: bool,
    /// Why not, when unavailable.
    pub note: Option<&'static str>,
    /// Rest lengths on offer: `(duration, label)`.
    pub options: Vec<(RestDuration, String)>,
    /// Food units in all backpacks.
    pub food: u32,
    /// Food units making camp eats: one per member.
    pub food_needed: u32,
    /// Party vitals.
    pub members: Vec<VitalsRow>,
}

/// Food units carried by the whole party.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::food_units;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// assert_eq!(food_units(&party, &RulesContent::default()), 0);
/// ```
#[must_use]
pub fn food_units(party: &Party, rules: &RulesContent) -> u32 {
    party
        .members()
        .iter()
        .filter_map(|m| m.sheet.as_ref())
        .flat_map(|s| s.inventory.items.iter())
        .filter_map(|slot| rules.items.get(&slot.item_id))
        .filter_map(|item| match &item.item_type {
            ItemType::Consumable(c) => match c.effect {
                ConsumableEffect::IsFood(units) => Some(u32::from(units)),
                _ => None,
            },
            _ => None,
        })
        .sum()
}

/// Builds the rest screen. Making camp is unavailable with hostile creatures
/// aware of the party, when nobody is alive to keep watch, or when the party
/// carries less food than it has members (each eats one unit).
#[must_use]
pub fn rest_view(party: &Party, rules: &RulesContent, hostile_nearby: bool) -> RestView {
    let anyone_alive = party.members().iter().any(|m| m.hp > 0);
    let food = food_units(party, rules);
    let food_needed = party.members().iter().filter(|m| m.sheet.is_some()).count() as u32;
    let note = if hostile_nearby {
        Some("Enemies are nearby")
    } else if !anyone_alive {
        Some("Nobody is able to keep watch")
    } else if food < food_needed {
        Some("Not enough food to make camp")
    } else {
        None
    };
    RestView {
        available: note.is_none(),
        note,
        options: [RestDuration::Short, RestDuration::Long, RestDuration::Full]
            .into_iter()
            .map(|d| (d, format!("{} hours", d.hours())))
            .collect(),
        food,
        food_needed,
        members: party
            .members()
            .iter()
            .map(|m| VitalsRow {
                name: m.name.clone(),
                hp: (m.hp, m.max_hp),
                sp: m
                    .sheet
                    .as_ref()
                    .map_or((0, 0), |s| (u32::from(s.sp.current), u32::from(s.sp.base))),
            })
            .collect(),
    }
}

/// The container screen: its contents next to the chosen member's backpack.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerView {
    /// What the container holds.
    pub contents: Vec<ItemRow>,
    /// The member's backpack, for putting items in.
    pub backpack: Vec<ItemRow>,
    /// Whether the member's backpack is full.
    pub backpack_full: bool,
}

/// Builds the container screen for `member`.
#[must_use]
pub fn container_view(
    contents: &Inventory,
    member: &Character,
    rules: &RulesContent,
) -> ContainerView {
    ContainerView {
        contents: item_rows(contents, member, rules),
        backpack: member
            .sheet
            .as_ref()
            .map(|s| item_rows(&s.inventory, member, rules))
            .unwrap_or_default(),
        backpack_full: member.sheet.as_ref().is_none_or(|s| s.inventory.is_full()),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests load the checked-in fixtures; a failure is the assertion.
mod tests {
    use super::*;
    use crate::screens::test_support::{rules, test_party};

    #[test]
    fn test_merchant_view_affordability_follows_gold_and_stock() {
        let rules = rules();
        let party = test_party(&rules);
        let npc = rules
            .npcs
            .get(&ContentId::new("smith_oren").expect("slug"))
            .expect("smith");
        let state = acrux_domain::npc::MerchantState::from_template(
            rules
                .stock_templates
                .get(npc.stock_template.as_ref().expect("template"))
                .expect("defined"),
            1,
            7,
        );
        for (gold, any_affordable) in [(0, false), (10_000, true)] {
            let view = merchant_view(npc, Some(&state), party.lead(), gold, &rules);
            assert!(!view.buy.is_empty(), "stock listed");
            assert_eq!(view.buy.iter().any(|r| r.can_buy), any_affordable, "{gold}");
        }
        // The knight can sell a healing potion but not a key item.
        let view = merchant_view(npc, Some(&state), party.lead(), 0, &rules);
        assert!(view.sell.iter().all(|r| r.price >= 1));
        assert!(!view.sell.is_empty());
    }

    #[test]
    fn test_service_rows_applicability_and_cost() {
        let rules = rules();
        let priest = rules
            .npcs
            .get(&ContentId::new("priest_halden").expect("slug"))
            .expect("priest");
        let cases = [
            (500, Some(true), "heal", true, true),
            (500, Some(true), "resurrect", true, false),
            (500, Some(false), "resurrect", true, true),
            (10, Some(true), "heal", false, true),
        ];
        for (gold, alive, id, affordable, applicable) in cases {
            let rows = service_rows(priest, gold, alive);
            let row = rows
                .iter()
                .find(|r| r.service_id.as_str() == id)
                .expect("service listed");
            assert_eq!(row.affordable, affordable, "{id} @ {gold}");
            assert_eq!(row.applicable, applicable, "{id} alive={alive:?}");
        }
    }

    #[test]
    fn test_training_and_rest_rows_reflect_party_state() {
        let rules = rules();
        let mut party = test_party(&rules);
        let trainer = rules
            .npcs
            .get(&ContentId::new("master_ilse").expect("slug"))
            .expect("trainer");
        // A fresh party has no experience, so nobody can train.
        assert!(
            training_rows(trainer, &party, &rules)
                .iter()
                .all(|r| !r.can_train)
        );
        let xp = rules
            .levels
            .xp_for_level(&party.lead().sheet.as_ref().expect("sheet").class_id, 2);
        party.members_mut()[0]
            .sheet
            .as_mut()
            .expect("sheet")
            .experience = xp;
        party.gold = 10_000;
        let rows = training_rows(trainer, &party, &rules);
        assert!(rows[0].can_train, "{:?}", rows[0].note);
        assert_eq!(rows[0].cost, 100);
        // Three rations feed three of six members: camping is refused until fed.
        assert!(!rest_view(&party, &rules, false).available);
        for member in party.members_mut() {
            if let Some(sheet) = member.sheet.as_mut() {
                sheet
                    .inventory
                    .add(ContentId::new("ration").expect("slug"), 0)
                    .expect("room");
                sheet
                    .inventory
                    .add(ContentId::new("ration").expect("slug"), 0)
                    .expect("room");
            }
        }
        for (hostile, available) in [(false, true), (true, false)] {
            assert_eq!(rest_view(&party, &rules, hostile).available, available);
        }
    }

    #[test]
    fn test_spell_rows_gate_by_context_and_spell_points() {
        let rules = rules();
        let party = test_party(&rules);
        // Ilvara the mage knows fire_bolt (anytime) and may know fireball (combat only).
        let mage = party
            .members()
            .iter()
            .find(|m| m.id.as_str() == "ilvara")
            .expect("mage");
        let outside = spell_rows(mage, &rules, false);
        let inside = spell_rows(mage, &rules, true);
        assert!(!outside.is_empty());
        for row in &outside {
            let combat_only = rules
                .spells
                .get(&row.spell_id)
                .is_some_and(|s| s.context == SpellContext::CombatOnly);
            if combat_only {
                assert!(row.usable.is_err(), "{} outside combat", row.name);
            }
        }
        assert!(inside.iter().any(|r| r.usable.is_ok()));
    }
}
