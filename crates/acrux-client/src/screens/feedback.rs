// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Game-log lines for inventory, trade, rest, training, save, and stronghold
//! events.

use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::economy::{EconomyEvent, ItemEffect};
use acrux_protocol::save::SaveEvent;

fn item_name(rules: &RulesContent, id: &ContentId) -> String {
    rules
        .items
        .get(id)
        .map_or_else(|| id.to_string(), |i| i.name.clone())
}

fn spell_name(rules: &RulesContent, id: &ContentId) -> String {
    rules
        .spells
        .get(id)
        .map_or_else(|| id.to_string(), |s| s.name.clone())
}

/// The log line for an economy, save, or stronghold event, if it deserves one. Events that
/// only refresh numbers (gold, vitals, inventories) return `None`.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::describe_event;
/// use acrux_domain::rules::RulesContent;
/// use acrux_protocol::GameEvent;
/// use acrux_protocol::save::SaveEvent;
///
/// let event = GameEvent::Save(SaveEvent::Deleted { slot: "old".to_string() });
/// let line = describe_event(&event, &|_| "Someone".to_string(), &RulesContent::default());
/// assert_eq!(line.as_deref(), Some("Deleted save 'old'."));
/// ```
#[must_use]
pub fn describe_event(
    event: &GameEvent,
    name_of: &dyn Fn(EntityUid) -> String,
    rules: &RulesContent,
) -> Option<String> {
    match event {
        GameEvent::Save(save) => Some(match save {
            SaveEvent::Saved { info } => format!("Game saved to '{}'.", info.slot),
            SaveEvent::Loaded { slot, .. } => format!("Game loaded from '{slot}'."),
            SaveEvent::Deleted { slot } => format!("Deleted save '{slot}'."),
            SaveEvent::Failed { reason, .. } => format!("Save problem: {reason}."),
            SaveEvent::Slots { .. } => return None,
        }),
        GameEvent::Economy(economy) => describe_economy(economy, name_of, rules),
        GameEvent::Stronghold(stronghold) => {
            Some(super::stronghold_feedback::describe_stronghold_event(
                stronghold,
                name_of,
                &|id| id.to_string(),
                rules,
            ))
        }
        _ => None,
    }
}

fn describe_economy(
    event: &EconomyEvent,
    name_of: &dyn Fn(EntityUid) -> String,
    rules: &RulesContent,
) -> Option<String> {
    Some(match event {
        EconomyEvent::ItemBought {
            member,
            item_id,
            price,
            ..
        } => format!(
            "{} buys {} for {price} gold.",
            name_of(*member),
            item_name(rules, item_id)
        ),
        EconomyEvent::ItemSold {
            member,
            item_id,
            price,
            ..
        } => format!(
            "{} sells {} for {price} gold.",
            name_of(*member),
            item_name(rules, item_id)
        ),
        EconomyEvent::ServicePurchased {
            service_id, price, ..
        } => format!("Paid {price} gold for {service_id}."),
        EconomyEvent::ItemUsed {
            member,
            target,
            item_id,
            effect,
        } => {
            let result = match effect {
                ItemEffect::Healed(n) => format!("{} recovers {n} hit points", name_of(*target)),
                ItemEffect::RestoredSp(n) => {
                    format!("{} recovers {n} spell points", name_of(*target))
                }
                ItemEffect::Boosted => format!("{} is strengthened", name_of(*target)),
                ItemEffect::Cured(c) => format!("{} is cured of {c}", name_of(*target)),
                ItemEffect::Ate(_) => format!("{} eats", name_of(*target)),
                ItemEffect::Resurrected(_) => format!("{} rises again", name_of(*target)),
                ItemEffect::LearnedSpell(s) => {
                    format!("{} learns {}", name_of(*target), spell_name(rules, s))
                }
                ItemEffect::CastSpell(s) => format!("{} is cast", spell_name(rules, s)),
            };
            format!(
                "{} uses {}: {result}.",
                name_of(*member),
                item_name(rules, item_id)
            )
        }
        EconomyEvent::ExperienceGained { amount } => {
            format!("The party gains {amount} experience.")
        }
        EconomyEvent::LeveledUp {
            member,
            level,
            hp_gained,
            ..
        } => format!(
            "{} reaches level {level} (+{hp_gained} hit points).",
            name_of(*member)
        ),
        EconomyEvent::SpellLearned { member, spell_id } => format!(
            "{} learns {}.",
            name_of(*member),
            spell_name(rules, spell_id)
        ),
        EconomyEvent::SpellCast {
            caster,
            spell_id,
            sp_cost,
            ..
        } => format!(
            "{} casts {} ({sp_cost} SP).",
            name_of(*caster),
            spell_name(rules, spell_id)
        ),
        EconomyEvent::SpellFizzled { caster, spell_id } => format!(
            "{}'s {} fizzles.",
            name_of(*caster),
            spell_name(rules, spell_id)
        ),
        EconomyEvent::RosterChanged { name, joined: true } => format!("{name} joins the party."),
        EconomyEvent::RosterChanged {
            name,
            joined: false,
        } => {
            format!("{name} stays at the inn.")
        }
        EconomyEvent::Rested { hours, .. } => format!("The party rests for {hours} hours."),
        EconomyEvent::CurseRemoved { member, .. } => {
            format!("A curse is lifted from {}.", name_of(*member))
        }
        EconomyEvent::InventoryChanged { .. }
        | EconomyEvent::GoldChanged { .. }
        | EconomyEvent::ContainerChanged { .. }
        | EconomyEvent::MerchantStock { .. }
        | EconomyEvent::VitalsChanged { .. }
        | EconomyEvent::ConditionsChanged { .. } => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_describe_event_with_trade_and_refresh_events() {
        let rules = RulesContent::default();
        let uid = EntityUid::new();
        let name = |_: EntityUid| "Ada".to_string();
        let Ok(item_id) = ContentId::new("ration") else {
            return;
        };
        let cases = [
            (
                GameEvent::Economy(EconomyEvent::ItemBought {
                    npc_id: item_id.clone(),
                    member: uid,
                    item_id: item_id.clone(),
                    price: 3,
                }),
                Some("Ada buys ration for 3 gold."),
            ),
            (
                GameEvent::Economy(EconomyEvent::GoldChanged { gold: 4 }),
                None,
            ),
            (
                GameEvent::Economy(EconomyEvent::Rested {
                    duration: acrux_domain::resources::RestDuration::Long,
                    hours: 8,
                    food_eaten: 6,
                }),
                Some("The party rests for 8 hours."),
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(describe_event(&event, &name, &rules).as_deref(), expected);
        }
    }
}
