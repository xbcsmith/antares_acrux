// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Equipping, using, dropping, and moving items.

use super::{
    Outcome, conditions_event, inventory_event, is_dead, member_mut, refuse, sync_hp, vitals_event,
};
use crate::simulation::Simulation;
use acrux_domain::character::CharacterSheet;
use acrux_domain::inventory::{EquipSlot, Inventory};
use acrux_domain::items::{
    Alignment, ConsumableOutcome, ConsumableTarget, Wearer, equip, unequip, use_item,
};
use acrux_domain::proficiency::effective_proficiencies;
use acrux_domain::rules::RulesContent;
use acrux_domain::transactions::{drop_item, transfer_item};
use acrux_domain::types::EntityUid;
use acrux_protocol::economy::{EconomyEvent, ItemEffect};
use std::collections::BTreeSet;

fn sheet_of(sim: &mut Simulation, uid: EntityUid) -> Outcome<&mut CharacterSheet> {
    member_mut(sim, uid)?
        .sheet
        .as_mut()
        .map_or_else(|| refuse("that member has no character sheet"), Ok)
}

/// Proficiencies and forbidden item tags of a character, from class and race.
fn wearer_sets(
    rules: &RulesContent,
    sheet: &CharacterSheet,
) -> Outcome<(BTreeSet<acrux_domain::types::ContentId>, BTreeSet<String>)> {
    let Some(class) = rules.classes.get(&sheet.class_id) else {
        return refuse("the character's class is not defined");
    };
    let Some(race) = rules.races.get(&sheet.race_id) else {
        return refuse("the character's race is not defined");
    };
    Ok((
        effective_proficiencies(&class.proficiencies, &race.proficiencies),
        race.incompatible_item_tags.iter().cloned().collect(),
    ))
}

impl Simulation {
    pub(super) fn push_inventory(&mut self, uid: EntityUid, out: &mut Vec<EconomyEvent>) {
        if let Ok(member) = member_mut(self, uid)
            && let Some(event) = inventory_event(member)
        {
            out.push(event);
        }
    }

    pub(super) fn equip_item(
        &mut self,
        uid: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let sheet = sheet_of(self, uid)?;
        let (proficiencies, forbidden_tags) = wearer_sets(&rules, sheet)?;
        let wearer = Wearer {
            proficiencies: &proficiencies,
            alignment: Alignment::Neutral,
            forbidden_tags: &forbidden_tags,
        };
        equip(
            &mut sheet.inventory,
            &mut sheet.equipment,
            index,
            &rules.items,
            wearer,
        )?;
        self.push_inventory(uid, out);
        Ok(())
    }

    pub(super) fn unequip_item(
        &mut self,
        uid: EntityUid,
        slot: EquipSlot,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let sheet = sheet_of(self, uid)?;
        unequip(
            &mut sheet.inventory,
            &mut sheet.equipment,
            slot,
            &rules.items,
        )?;
        self.push_inventory(uid, out);
        Ok(())
    }

    pub(super) fn drop_inventory_item(
        &mut self,
        uid: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        drop_item(&mut sheet_of(self, uid)?.inventory, index, &rules.items)?;
        self.push_inventory(uid, out);
        Ok(())
    }

    /// Runs `f` with a member's backpack taken out, then puts it back whether
    /// or not `f` succeeded, so a refusal never loses items.
    pub(super) fn with_backpack<R>(
        &mut self,
        uid: EntityUid,
        f: impl FnOnce(&mut Self, &mut Inventory) -> Outcome<R>,
    ) -> Outcome<R> {
        let mut backpack = std::mem::take(&mut sheet_of(self, uid)?.inventory);
        let result = f(self, &mut backpack);
        if let Ok(sheet) = sheet_of(self, uid) {
            sheet.inventory = backpack;
        }
        result
    }

    pub(super) fn transfer_between_members(
        &mut self,
        from: EntityUid,
        to: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        if from == to {
            return refuse("an item cannot be handed to its owner");
        }
        sheet_of(self, to)?;
        self.with_backpack(from, |sim, giving| {
            let receiving = &mut sheet_of(sim, to)?.inventory;
            transfer_item(giving, receiving, index)?;
            Ok(())
        })?;
        self.push_inventory(from, out);
        self.push_inventory(to, out);
        Ok(())
    }

    pub(super) fn take_from_container(
        &mut self,
        container: EntityUid,
        member: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let Some(mut contents) = self.economy.containers.remove(&container) else {
            return refuse("there is no such container");
        };
        let result = sheet_of(self, member).and_then(|sheet| {
            transfer_item(&mut contents, &mut sheet.inventory, index).map_err(Into::into)
        });
        out.push(EconomyEvent::ContainerChanged {
            container,
            contents: contents.clone(),
        });
        self.keep_container(container, contents);
        result?;
        self.push_inventory(member, out);
        Ok(())
    }

    pub(super) fn put_in_container(
        &mut self,
        container: EntityUid,
        member: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let Some(mut contents) = self.economy.containers.remove(&container) else {
            return refuse("there is no such container");
        };
        let result = self.with_backpack(member, |_, backpack| {
            transfer_item(backpack, &mut contents, index)?;
            Ok(())
        });
        out.push(EconomyEvent::ContainerChanged {
            container,
            contents: contents.clone(),
        });
        self.keep_container(container, contents);
        result?;
        self.push_inventory(member, out);
        Ok(())
    }

    pub(super) fn use_inventory_item(
        &mut self,
        owner: EntityUid,
        index: usize,
        target: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let in_combat = self.in_combat();
        sheet_of(self, target)?;
        let used = self.with_backpack(owner, |sim, backpack| {
            let dead = is_dead(member_mut(sim, target)?);
            let sheet = sheet_of(sim, target)?;
            let mut aim = ConsumableTarget {
                hp: &mut sheet.hp,
                sp: &mut sheet.sp,
                stats: &mut sheet.stats,
                resistances: &mut sheet.resistances,
                is_dead: dead,
            };
            let used = use_item(backpack, index, &rules.items, &mut aim, in_combat);
            // Potions and the like cannot push an attribute past the campaign's limits.
            rules.levels.system.stats.clamp_stats(aim.stats);
            Ok(used?)
        })?;
        let effect = match used.outcome {
            ConsumableOutcome::Healed(n) => ItemEffect::Healed(n),
            ConsumableOutcome::RestoredSp(n) => ItemEffect::RestoredSp(n),
            ConsumableOutcome::Boosted => ItemEffect::Boosted,
            ConsumableOutcome::Ate(n) => ItemEffect::Ate(n),
            ConsumableOutcome::Resurrected(hp) => ItemEffect::Resurrected(hp),
            ConsumableOutcome::CureCondition(id) => {
                member_mut(self, target)?
                    .conditions
                    .retain(|c| c.condition_id != id);
                ItemEffect::Cured(id)
            }
            ConsumableOutcome::LearnSpell(id) => {
                sheet_of(self, target)?.known_spells.insert(id.clone());
                out.push(EconomyEvent::SpellLearned {
                    member: target,
                    spell_id: id.clone(),
                });
                ItemEffect::LearnedSpell(id)
            }
            ConsumableOutcome::CastSpell(id) => {
                self.apply_item_spell(&id, target, out)?;
                ItemEffect::CastSpell(id)
            }
        };
        let member = member_mut(self, target)?;
        sync_hp(member);
        let (vitals, conditions) = (vitals_event(member), conditions_event(member));
        out.push(EconomyEvent::ItemUsed {
            member: owner,
            target,
            item_id: used.item_id,
            effect,
        });
        out.push(vitals);
        out.push(conditions);
        self.push_inventory(owner, out);
        Ok(())
    }
}
