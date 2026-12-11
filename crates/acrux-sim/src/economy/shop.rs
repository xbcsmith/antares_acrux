// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Merchants, inn and temple services, and training.

use super::rest::school_of;
use super::{
    Outcome, conditions_event, inventory_event, is_dead, member_mut, refuse, sync_hp, vitals_event,
};
use crate::simulation::Simulation;
use acrux_domain::items::remove_cursed;
use acrux_domain::magic::validate_cast;
use acrux_domain::npc::{MerchantState, NpcDefinition, ServiceEffect};
use acrux_domain::progression::{can_level_up, train};
use acrux_domain::resources::RestDuration;
use acrux_domain::transactions::{buy_item, purchase_service, sell_item};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::economy::EconomyEvent;
use rand::RngExt;

/// A stable per-merchant seed so restocks do not consume the shared RNG.
fn merchant_seed(npc_id: &ContentId, day: u32) -> u64 {
    let hash = npc_id
        .as_str()
        .bytes()
        .fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
        });
    hash ^ u64::from(day)
}

impl Simulation {
    fn npc(&self, npc_id: &ContentId) -> Outcome<NpcDefinition> {
        self.rules
            .npcs
            .get(npc_id)
            .cloned()
            .map_or_else(|| refuse("that character is not defined"), Ok)
    }

    /// Takes a merchant's state out of the map, creating or restocking it.
    /// The caller puts it back with [`Self::return_merchant`].
    fn take_merchant(&mut self, npc: &NpcDefinition) -> Outcome<MerchantState> {
        if !npc.features.is_merchant {
            return refuse("that character does not trade");
        }
        let Some(template) = npc
            .stock_template
            .as_ref()
            .and_then(|id| self.rules.stock_templates.get(id))
        else {
            return refuse("that merchant has nothing for sale");
        };
        let day = self.time.day;
        let seed = merchant_seed(&npc.id, day);
        Ok(match self.economy.merchants.remove(&npc.id) {
            Some(mut state) => {
                state.restock(template, day, seed);
                state
            }
            None => MerchantState::from_template(template, day, seed),
        })
    }

    fn return_merchant(&mut self, npc_id: &ContentId, state: MerchantState) {
        self.economy.merchants.insert(npc_id.clone(), state);
    }

    pub(super) fn open_shop(&mut self, npc_id: &ContentId, out: &mut Vec<EconomyEvent>) -> Outcome {
        let npc = self.npc(npc_id)?;
        let state = self.take_merchant(&npc)?;
        out.push(EconomyEvent::MerchantStock {
            npc_id: npc_id.clone(),
            stock: state.stock.clone(),
        });
        self.return_merchant(npc_id, state);
        Ok(())
    }

    fn gold(&self) -> Outcome<u64> {
        self.party
            .as_ref()
            .map_or_else(|| refuse("there is no party"), |p| Ok(p.gold))
    }

    fn set_gold(&mut self, gold: u64) {
        if let Some(party) = self.party.as_mut() {
            party.gold = gold;
        }
    }

    pub(super) fn buy(
        &mut self,
        npc_id: &ContentId,
        member: EntityUid,
        item_id: &ContentId,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let npc = self.npc(npc_id)?;
        let mut merchant = self.take_merchant(&npc)?;
        let mut gold = self.gold()?;
        let rules = std::sync::Arc::clone(&self.rules);
        let result = self.with_backpack(member, |_, backpack| {
            Ok(buy_item(
                &mut gold,
                backpack,
                &mut merchant,
                &npc,
                item_id,
                &rules.items,
            )?)
        });
        self.set_gold(gold);
        out.push(EconomyEvent::MerchantStock {
            npc_id: npc_id.clone(),
            stock: merchant.stock.clone(),
        });
        self.return_merchant(npc_id, merchant);
        let price = result?;
        out.push(EconomyEvent::ItemBought {
            npc_id: npc_id.clone(),
            member,
            item_id: item_id.clone(),
            price,
        });
        out.push(EconomyEvent::GoldChanged { gold });
        self.push_inventory(member, out);
        Ok(())
    }

    pub(super) fn sell(
        &mut self,
        npc_id: &ContentId,
        member: EntityUid,
        index: usize,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let npc = self.npc(npc_id)?;
        let mut merchant = self.take_merchant(&npc)?;
        let mut gold = self.gold()?;
        let rules = std::sync::Arc::clone(&self.rules);
        let mut sold = None;
        let result = self.with_backpack(member, |_, backpack| {
            sold = backpack.items.get(index).map(|s| s.item_id.clone());
            Ok(sell_item(
                &mut gold,
                backpack,
                index,
                &mut merchant,
                &npc,
                &rules.items,
            )?)
        });
        self.set_gold(gold);
        out.push(EconomyEvent::MerchantStock {
            npc_id: npc_id.clone(),
            stock: merchant.stock.clone(),
        });
        self.return_merchant(npc_id, merchant);
        let price = result?;
        if let Some(item_id) = sold {
            out.push(EconomyEvent::ItemSold {
                npc_id: npc_id.clone(),
                member,
                item_id,
                price,
            });
        }
        out.push(EconomyEvent::GoldChanged { gold });
        self.push_inventory(member, out);
        Ok(())
    }

    pub(super) fn purchase_service(
        &mut self,
        npc_id: &ContentId,
        service_id: &ContentId,
        target: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let npc = self.npc(npc_id)?;
        if !(npc.features.is_innkeeper || npc.features.is_priest) {
            return refuse("that character offers no services");
        }
        let Some(entry) = npc.service_catalog.get(service_id) else {
            return refuse("that service is not offered");
        };
        let effect = entry.effect.clone();
        self.check_service_applies(&effect, target)?;
        let mut gold = self.gold()?;
        purchase_service(&mut gold, &npc, service_id)?;
        let price = entry.cost;
        self.set_gold(gold);
        self.apply_service(&effect, target, out)?;
        out.push(EconomyEvent::ServicePurchased {
            npc_id: npc_id.clone(),
            service_id: service_id.clone(),
            price,
            effect,
        });
        out.push(EconomyEvent::GoldChanged { gold });
        Ok(())
    }

    /// Refuses a service that would do nothing, before any gold is taken.
    fn check_service_applies(&mut self, effect: &ServiceEffect, target: EntityUid) -> Outcome {
        if matches!(effect, ServiceEffect::Rest) {
            return if self.in_combat() {
                refuse("you cannot rest while enemies are hostile")
            } else {
                Ok(())
            };
        }
        let member = member_mut(self, target)?;
        let applies = match effect {
            ServiceEffect::RestoreHp => !is_dead(member) && member.hp < member.max_hp,
            ServiceEffect::RestoreSp | ServiceEffect::FullRestore => {
                !is_dead(member)
                    && (member.hp < member.max_hp
                        || member
                            .sheet
                            .as_ref()
                            .is_some_and(|s| s.sp.current < s.sp.base))
            }
            ServiceEffect::CureCondition(id) => {
                member.conditions.iter().any(|c| &c.condition_id == id)
            }
            ServiceEffect::CureAllConditions => !member.conditions.is_empty(),
            ServiceEffect::Resurrect => is_dead(member),
            ServiceEffect::RemoveCurse => member.sheet.is_some(),
            ServiceEffect::Rest => true,
        };
        if applies {
            Ok(())
        } else {
            refuse("that would have no effect")
        }
    }

    fn apply_service(
        &mut self,
        effect: &ServiceEffect,
        target: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        if matches!(effect, ServiceEffect::Rest) {
            return self.rest_party(RestDuration::Full, false, out);
        }
        let member = member_mut(self, target)?;
        match effect {
            ServiceEffect::RestoreHp => {
                member.set_hp(member.max_hp);
            }
            ServiceEffect::RestoreSp => {
                if let Some(sheet) = member.sheet.as_mut() {
                    sheet.sp.reset();
                }
            }
            ServiceEffect::FullRestore => {
                member.set_hp(member.max_hp);
                if let Some(sheet) = member.sheet.as_mut() {
                    sheet.sp.reset();
                }
            }
            ServiceEffect::CureCondition(id) => member.conditions.retain(|c| &c.condition_id != id),
            ServiceEffect::CureAllConditions => member.conditions.clear(),
            ServiceEffect::Resurrect => {
                let hp = member.max_hp / 2;
                member.set_hp(hp.max(1));
            }
            ServiceEffect::RemoveCurse => {
                if let Some(sheet) = member.sheet.as_mut() {
                    let items = remove_cursed(&mut sheet.equipment, &rules.items);
                    out.push(EconomyEvent::CurseRemoved {
                        member: target,
                        items,
                    });
                }
            }
            ServiceEffect::Rest => {}
        }
        sync_hp(member);
        out.push(vitals_event(member));
        out.push(conditions_event(member));
        if let Some(event) = inventory_event(member) {
            out.push(event);
        }
        Ok(())
    }

    pub(super) fn train_member(
        &mut self,
        npc_id: &ContentId,
        uid: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let npc = self.npc(npc_id)?;
        if !npc.features.is_trainer {
            return refuse("that character does not train");
        }
        let rules = std::sync::Arc::clone(&self.rules);
        let mut gold = self.gold()?;
        let mut rng = self.rng.clone();
        let member = member_mut(self, uid)?;
        let Some(sheet) = member.sheet.as_mut() else {
            return refuse("that member has no character sheet");
        };
        let Some(class) = rules.classes.get(&sheet.class_id) else {
            return refuse("the character's class is not defined");
        };
        if !can_level_up(sheet, &rules.levels) {
            return refuse("that member has not earned enough experience");
        }
        let mut roll = |sides: u8| rng.random_range(1..=sides.max(1));
        let gained = train(
            sheet,
            &mut gold,
            u64::from(
                rules
                    .levels
                    .system
                    .leveling
                    .trainer_base_cost
                    .unwrap_or(npc.training_fee_base),
            ),
            class,
            &rules.levels,
            &mut roll,
        )?;
        sync_hp(member);
        let (vitals, level) = (vitals_event(member), sheet_level(member));
        self.rng = rng;
        self.set_gold(gold);
        out.push(EconomyEvent::LeveledUp {
            member: uid,
            level: level.unwrap_or(gained.level),
            hp_gained: gained.hp_gained,
            sp_gained: gained.sp_gained,
        });
        out.push(vitals);
        out.push(EconomyEvent::GoldChanged { gold });
        Ok(())
    }

    pub(super) fn learn_spell(
        &mut self,
        uid: EntityUid,
        spell_id: &ContentId,
        npc_id: &ContentId,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let npc = self.npc(npc_id)?;
        if !npc.features.is_trainer || !npc.features.trainable_skill_ids.contains(spell_id) {
            return refuse("that character does not teach this spell");
        }
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(spell) = rules.spells.get(spell_id) else {
            return refuse("that spell is not defined");
        };
        let fee = u64::from(npc.training_fee(u32::from(spell.level)));
        let gold = self.gold()?;
        let member = member_mut(self, uid)?;
        let Some(sheet) = member.sheet.as_mut() else {
            return refuse("that member has no character sheet");
        };
        if sheet.known_spells.contains(spell_id) {
            return refuse("that spell is already known");
        }
        let school = rules
            .classes
            .get(&sheet.class_id)
            .and_then(|c| c.caster.as_ref())
            .and_then(|c| school_of(c.school.as_str()));
        let Some(school) = school else {
            return refuse("that character cannot learn spells");
        };
        // Learning checks school and level only: spell points and context
        // matter when casting, so ask validation for those with ample supply.
        let schools = [school];
        let level_check = acrux_domain::magic::Caster {
            level: sheet.level,
            schools: &schools,
            sp: u16::MAX,
            gems: u32::MAX,
            unable: false,
            in_combat: false,
            outdoors: true,
        };
        let mut probe = spell.clone();
        probe.context = acrux_domain::magic::SpellContext::Anytime;
        validate_cast(&probe, &level_check)?;
        if gold < fee {
            return refuse("you cannot afford that lesson");
        }
        sheet.known_spells.insert(spell_id.clone());
        self.set_gold(gold - fee);
        out.push(EconomyEvent::SpellLearned {
            member: uid,
            spell_id: spell_id.clone(),
        });
        out.push(EconomyEvent::GoldChanged { gold: gold - fee });
        Ok(())
    }
}

fn sheet_level(member: &acrux_domain::party::Character) -> Option<u32> {
    member.sheet.as_ref().map(|s| s.level)
}
