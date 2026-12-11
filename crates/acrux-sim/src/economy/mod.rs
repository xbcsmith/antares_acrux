// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Inventory, merchant, service, training, rest, and spell handling, plus the
//! campaign progress (quests, flags, reputation) that saves must carry.

mod items;
mod rest;
mod shop;

use crate::simulation::{Simulation, rejected};
use acrux_domain::conditions::ActiveSpells;
use acrux_domain::inventory::Inventory;
use acrux_domain::npc::MerchantState;
use acrux_domain::party::Character;
use acrux_domain::progression::{LevelUp, ProgressionMode, award_experience};
use acrux_domain::quest::QuestLog;
use acrux_domain::reputation::{GlobalFlags, ReputationStore};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::economy::{EconomyCommand, EconomyEvent};
use rand::RngExt;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A command that cannot be applied, with the reason shown to the player.
#[derive(Debug)]
pub(crate) struct Refusal(pub(crate) String);

impl<E: std::error::Error> From<E> for Refusal {
    fn from(error: E) -> Self {
        Self(error.to_string())
    }
}

pub(crate) type Outcome<T = ()> = Result<T, Refusal>;

pub(crate) fn refuse<T>(reason: &str) -> Outcome<T> {
    Err(Refusal(reason.to_string()))
}

/// Runtime state the economy and saves depend on.
///
/// It owns merchant stock, container contents, running party buffs, and the
/// story progress (quests, flags, reputation) that scripts and dialogue update.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::ContentId;
/// use acrux_sim::Simulation;
///
/// let sim = Simulation::new(1);
/// assert!(!sim.flags().get("met_elder"));
/// assert!(sim.merchant(&ContentId::new("smith").expect("slug")).is_none());
/// ```
#[derive(Debug, Default)]
pub struct EconomyState {
    pub(crate) merchants: BTreeMap<ContentId, MerchantState>,
    pub(crate) containers: BTreeMap<EntityUid, Inventory>,
    /// Authored key of each live area container.
    pub(crate) container_keys: BTreeMap<EntityUid, String>,
    /// Contents of area containers the party has changed, by authored key.
    pub(crate) stored_containers: BTreeMap<String, Inventory>,
    pub(crate) active_spells: ActiveSpells,
    pub(crate) quest_log: QuestLog,
    pub(crate) flags: GlobalFlags,
    pub(crate) reputation: ReputationStore,
    pub(crate) area_id: Option<ContentId>,
    pub(crate) save_dir: Option<PathBuf>,
    pub(crate) combat_save: Option<String>,
    pub(crate) companions: acrux_domain::companion::CompanionProgress,
    pub(crate) banter_clock: f32,
}

pub(crate) fn member_mut(sim: &mut Simulation, uid: EntityUid) -> Outcome<&mut Character> {
    let Some(party) = sim.party.as_mut() else {
        return refuse("there is no party");
    };
    party
        .members_mut()
        .iter_mut()
        .find(|m| m.uid == uid)
        .map_or_else(|| refuse("that is not a party member"), Ok)
}

pub(crate) fn vitals_event(member: &Character) -> EconomyEvent {
    let (sp, max_sp) = member
        .sheet
        .as_ref()
        .map_or((0, 0), |s| (u32::from(s.sp.current), u32::from(s.sp.base)));
    EconomyEvent::VitalsChanged {
        member: member.uid,
        hp: member.hp,
        max_hp: member.max_hp,
        sp,
        max_sp,
    }
}

pub(crate) fn inventory_event(member: &Character) -> Option<EconomyEvent> {
    member
        .sheet
        .as_ref()
        .map(|s| EconomyEvent::InventoryChanged {
            member: member.uid,
            inventory: s.inventory.clone(),
            equipment: s.equipment.clone(),
        })
}

pub(crate) fn conditions_event(member: &Character) -> EconomyEvent {
    EconomyEvent::ConditionsChanged {
        member: member.uid,
        conditions: member.conditions.clone(),
    }
}

/// Copies the sheet's hit points onto the member so the two never disagree.
pub(crate) fn sync_hp(member: &mut Character) {
    if let Some(sheet) = &member.sheet {
        member.hp = u32::from(sheet.hp.current);
        member.max_hp = u32::from(sheet.hp.base);
    }
}

/// Whether the member is down (zero hit points).
pub(crate) fn is_dead(member: &Character) -> bool {
    member.hp == 0
}

impl Simulation {
    pub(crate) fn handle_economy(&mut self, command: EconomyCommand, events: &mut Vec<GameEvent>) {
        let mut out = Vec::new();
        let field_rest = matches!(command, EconomyCommand::Rest { .. });
        let result = self.run_economy(command, &mut out);
        // Events produced before a late refusal are discarded: commands are atomic.
        match result {
            Ok(()) => {
                let rested =
                    field_rest && out.iter().any(|e| matches!(e, EconomyEvent::Rested { .. }));
                events.extend(out.into_iter().map(GameEvent::Economy));
                if rested {
                    self.after_field_rest(events);
                }
            }
            Err(Refusal(reason)) => events.push(rejected(&reason)),
        }
    }

    /// Runs a roster move and keeps its economy events.
    fn roster_change(
        &mut self,
        out: &mut Vec<EconomyEvent>,
        change: impl FnOnce(&mut Self, &mut Vec<GameEvent>) -> Result<(), String>,
    ) -> Outcome {
        let mut events = Vec::new();
        change(self, &mut events).map_err(Refusal)?;
        out.extend(events.into_iter().filter_map(|e| match e {
            GameEvent::Economy(event) => Some(event),
            _ => None,
        }));
        Ok(())
    }

    fn run_economy(&mut self, command: EconomyCommand, out: &mut Vec<EconomyEvent>) -> Outcome {
        use EconomyCommand as C;
        match command {
            C::Equip {
                member,
                inventory_index,
            } => self.equip_item(member, inventory_index, out),
            C::Unequip { member, slot } => self.unequip_item(member, slot, out),
            C::UseItem {
                member,
                inventory_index,
                target,
            } => self.use_inventory_item(member, inventory_index, target, out),
            C::DropItem {
                member,
                inventory_index,
            } => self.drop_inventory_item(member, inventory_index, out),
            C::TransferItem {
                from,
                to,
                inventory_index,
            } => self.transfer_between_members(from, to, inventory_index, out),
            C::TakeFromContainer {
                container,
                member,
                container_index,
            } => self.take_from_container(container, member, container_index, out),
            C::PutInContainer {
                container,
                member,
                inventory_index,
            } => self.put_in_container(container, member, inventory_index, out),
            C::OpenShop { npc_id } => self.open_shop(&npc_id, out),
            C::Buy {
                npc_id,
                member,
                item_id,
            } => self.buy(&npc_id, member, &item_id, out),
            C::Sell {
                npc_id,
                member,
                inventory_index,
            } => self.sell(&npc_id, member, inventory_index, out),
            C::PurchaseService {
                npc_id,
                service_id,
                target,
            } => self.purchase_service(&npc_id, &service_id, target, out),
            C::Train { npc_id, member } => self.train_member(&npc_id, member, out),
            C::LearnSpell {
                member,
                spell_id,
                npc_id,
            } => self.learn_spell(member, &spell_id, &npc_id, out),
            C::JoinFromInn {
                npc_id,
                character_id,
            } => self.roster_change(out, |sim, events| {
                sim.join_from_inn(&npc_id, &character_id, events)
            }),
            C::LeaveAtInn { npc_id, member } => {
                self.roster_change(out, |sim, events| sim.leave_at_inn(&npc_id, member, events))
            }
            C::Rest { duration } => self.rest_in_field(duration, out),
            C::CastSpell {
                caster,
                spell_id,
                target,
            } => self.cast_spell(caster, &spell_id, target, out),
        }
    }

    /// Splits `total` experience between the living members and levels up
    /// whoever has earned it. Returns each member's last level gained.
    pub(crate) fn award_party_experience(&mut self, total: u32) -> Vec<(EntityUid, LevelUp)> {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(party) = self.party.as_mut() else {
            return Vec::new();
        };
        let earns = |m: &Character| m.hp > 0 && m.sheet.is_some();
        let living = party.members().iter().filter(|m| earns(m)).count();
        let share = total / u32::try_from(living.max(1)).unwrap_or(1);
        let mut leveled = Vec::new();
        for member in party.members_mut() {
            if !earns(member) {
                continue;
            }
            let uid = member.uid;
            let Some(sheet) = member.sheet.as_mut() else {
                continue;
            };
            let Some(class) = rules.classes.get(&sheet.class_id) else {
                continue;
            };
            let rng = &mut self.rng;
            let mut roll = |sides: u8| rng.random_range(1..=sides.max(1));
            if let Ok(gains) = award_experience(
                sheet,
                u64::from(share),
                ProgressionMode::Auto,
                class,
                &rules.levels,
                &mut roll,
            ) && let Some(last) = gains.last()
            {
                leveled.push((uid, *last));
            }
            sync_hp(member);
        }
        leveled
    }

    /// Grants experience from a quest or conversation and reports it.
    ///
    /// # Errors
    ///
    /// Returns an error if nobody in the party can gain experience.
    pub(crate) fn give_experience(
        &mut self,
        amount: u32,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let can_earn = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .any(|m| m.hp > 0 && m.sheet.is_some());
        if !can_earn {
            return Err("nobody in the party can gain experience".to_string());
        }
        events.push(GameEvent::Economy(EconomyEvent::ExperienceGained {
            amount,
        }));
        for (uid, gain) in self.award_party_experience(amount) {
            events.push(GameEvent::Economy(EconomyEvent::LeveledUp {
                member: uid,
                level: gain.level,
                hp_gained: gain.hp_gained,
                sp_gained: gain.sp_gained,
            }));
            if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
                events.push(GameEvent::Economy(vitals_event(member)));
            }
        }
        Ok(())
    }

    /// Teaches a spell as a reward: to the lead if their class can learn it,
    /// otherwise, unless `lead_only`, to the first member whose class can.
    ///
    /// # Errors
    ///
    /// Returns an error if the spell is unknown or nobody eligible exists.
    pub(crate) fn teach_spell(
        &mut self,
        spell_id: &ContentId,
        lead_only: bool,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let rules = std::sync::Arc::clone(&self.rules);
        let spell = rules
            .spells
            .get(spell_id)
            .ok_or_else(|| format!("unknown spell '{spell_id}'"))?;
        let party = self.party.as_mut().ok_or("there is no party")?;
        let lead = party.lead_member_uid();
        let can_learn = |m: &Character| {
            m.hp > 0
                && m.sheet.as_ref().is_some_and(|sheet| {
                    rules
                        .classes
                        .get(&sheet.class_id)
                        .and_then(|c| c.caster.as_ref())
                        .and_then(|c| rest::school_of(c.school.as_str()))
                        == Some(spell.school)
                })
        };
        let mut students: Vec<&mut Character> = party
            .members_mut()
            .iter_mut()
            .filter(|m| (!lead_only || m.uid == lead) && can_learn(m))
            .collect();
        if students.is_empty() {
            return Err(format!("nobody can learn {}", spell.name));
        }
        // The lead goes first; everyone else keeps party order.
        students.sort_by_key(|m| m.uid != lead);
        let student = students.into_iter().find_map(|m| {
            let uid = m.uid;
            let sheet = m.sheet.as_mut()?;
            sheet.known_spells.insert(spell_id.clone()).then_some(uid)
        });
        // Nothing to say when everyone able to learn it already knows it.
        if let Some(member) = student {
            events.push(GameEvent::Economy(EconomyEvent::SpellLearned {
                member,
                spell_id: spell_id.clone(),
            }));
        }
        Ok(())
    }

    /// Counts game minutes down on conditions and party buffs.
    pub(crate) fn minutes_passed(&mut self, minutes: u32, events: &mut Vec<GameEvent>) {
        self.economy.active_spells.pass_minutes(minutes);
        let clamp = u16::try_from(minutes).unwrap_or(u16::MAX);
        let Some(party) = self.party.as_mut() else {
            return;
        };
        for member in party.members_mut() {
            let before = member.conditions.len();
            acrux_domain::conditions::pass_minutes(&mut member.conditions, clamp);
            if member.conditions.len() != before {
                events.push(GameEvent::Economy(conditions_event(member)));
            }
        }
    }

    /// Registers a container's contents so members can take and put items.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::inventory::Inventory;
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let chest = EntityUid::new();
    /// sim.register_container(chest, Inventory::default());
    /// assert!(sim.container(chest).is_some());
    /// ```
    pub fn register_container(&mut self, uid: EntityUid, contents: Inventory) {
        self.economy.containers.insert(uid, contents);
    }

    /// Registers a container placed by an area. `key` names it across area
    /// changes and saves (uids do not survive either), so contents the party
    /// has changed come back in place of the authored ones.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::inventory::Inventory;
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// let chest = EntityUid::new();
    /// sim.register_area_container(chest, "crypt/chest", Inventory::default());
    /// assert!(sim.container(chest).is_some());
    /// ```
    pub fn register_area_container(
        &mut self,
        uid: EntityUid,
        key: impl Into<String>,
        authored: Inventory,
    ) {
        let key = key.into();
        let contents = self
            .economy
            .stored_containers
            .get(&key)
            .cloned()
            .unwrap_or(authored);
        self.economy.container_keys.insert(uid, key);
        self.economy.containers.insert(uid, contents);
    }

    /// Puts a container back after a transfer, remembering area containers.
    pub(crate) fn keep_container(&mut self, uid: EntityUid, contents: Inventory) {
        if let Some(key) = self.economy.container_keys.get(&uid) {
            self.economy
                .stored_containers
                .insert(key.clone(), contents.clone());
        }
        self.economy.containers.insert(uid, contents);
    }

    /// Forgets the live containers of the area being left.
    pub(crate) fn clear_area_containers(&mut self) {
        for uid in std::mem::take(&mut self.economy.container_keys).into_keys() {
            self.economy.containers.remove(&uid);
        }
    }

    /// Contents of a registered container.
    #[must_use]
    pub fn container(&self, uid: EntityUid) -> Option<&Inventory> {
        self.economy.containers.get(&uid)
    }

    /// Runtime stock of a merchant that has been opened at least once.
    #[must_use]
    pub fn merchant(&self, npc_id: &ContentId) -> Option<&MerchantState> {
        self.economy.merchants.get(npc_id)
    }

    /// Running party-wide spell buffs.
    #[must_use]
    pub fn active_spells(&self) -> &ActiveSpells {
        &self.economy.active_spells
    }

    /// Quest progress.
    #[must_use]
    pub fn quest_log(&self) -> &QuestLog {
        &self.economy.quest_log
    }

    /// Mutable quest progress, for scripts and dialogue.
    pub fn quest_log_mut(&mut self) -> &mut QuestLog {
        &mut self.economy.quest_log
    }

    /// Global story flags.
    #[must_use]
    pub fn flags(&self) -> &GlobalFlags {
        &self.economy.flags
    }

    /// Mutable story flags.
    pub fn flags_mut(&mut self) -> &mut GlobalFlags {
        &mut self.economy.flags
    }

    /// Faction standing.
    #[must_use]
    pub fn reputation(&self) -> &ReputationStore {
        &self.economy.reputation
    }

    /// Mutable faction standing.
    pub fn reputation_mut(&mut self) -> &mut ReputationStore {
        &mut self.economy.reputation
    }

    /// The area most recently requested with `GameCommand::LoadArea`.
    #[must_use]
    pub fn current_area(&self) -> Option<&ContentId> {
        self.economy.area_id.as_ref()
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod test_support {
    pub(crate) use super::tests::sim_with_party;
}
