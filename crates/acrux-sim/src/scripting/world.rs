// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Read-only views of the simulation for scripts and dialogue conditions.

use crate::Simulation;
use acrux_domain::dialogue::{DialogueContext, SkillCheckScope};
use acrux_domain::party::Character;
use acrux_domain::skill_resolver::effective_skill;
use acrux_domain::types::ContentId;
use acrux_script::ScriptWorld;

/// A read-only view of a [`Simulation`] that answers dialogue conditions and
/// script queries.
///
/// Script conditions fail closed: any script error counts as `false`. Item
/// counts include backpacks and equipped gear. Skill values come from each
/// member's sheet through the rules content, so members without a sheet, or a
/// skill the rules do not define, count as `0`.
///
/// # Examples
///
/// ```
/// use acrux_domain::dialogue::{DialogueCondition, DialogueContext};
/// use acrux_sim::{SimDialogueContext, Simulation};
///
/// let mut sim = Simulation::new(1);
/// sim.flags_mut().set("met_elder", true);
/// let view = SimDialogueContext::new(&sim);
/// let met = DialogueCondition::Flag { flag: "met_elder".to_string(), value: true };
/// assert!(met.evaluate(&view));
/// assert!(!view.script_condition(&acrux_domain::types::ContentId::new("x").expect("slug"), "f"));
/// ```
#[derive(Debug, Clone, Copy)]
pub struct SimDialogueContext<'a> {
    sim: &'a Simulation,
}

impl<'a> SimDialogueContext<'a> {
    /// Views `sim`.
    #[must_use]
    pub const fn new(sim: &'a Simulation) -> Self {
        Self { sim }
    }

    /// Seed for condition scripts: stable within one game minute.
    pub(crate) fn condition_seed(&self) -> u64 {
        let t = self.sim.time;
        (u64::from(t.day) << 16) ^ (u64::from(t.hour) << 8) ^ u64::from(t.minute)
    }

    fn members(&self) -> impl Iterator<Item = &'a Character> {
        self.sim.party.iter().flat_map(|p| p.members())
    }

    fn count(&self, item: &ContentId) -> u32 {
        let mut total = 0u32;
        for sheet in self.members().filter_map(|m| m.sheet.as_ref()) {
            let packed = sheet.inventory.items.iter().filter(|s| &s.item_id == item);
            let worn = sheet.equipment.iter().filter(|(_, s)| &s.item_id == item);
            total = total
                .saturating_add(u32::try_from(packed.count() + worn.count()).unwrap_or(u32::MAX));
        }
        total
    }

    fn member_skill(&self, member: &Character, skill: &ContentId) -> i32 {
        let rules = &self.sim.rules;
        let (Some(sheet), Some(def)) = (member.sheet.as_ref(), rules.skills.get(skill)) else {
            return 0;
        };
        let (Some(class), Some(race)) = (
            rules.classes.get(&sheet.class_id),
            rules.races.get(&sheet.race_id),
        ) else {
            return 0;
        };
        effective_skill(def, sheet, class, race).total
    }

    fn best_skill(&self, skill: &ContentId) -> i32 {
        self.members()
            .map(|m| self.member_skill(m, skill))
            .max()
            .unwrap_or(0)
    }

    fn call_condition(&self, script: &ContentId, function: &str) -> bool {
        self.sim
            .scripts
            .library
            .call_condition(script, function, self, self.condition_seed())
            .unwrap_or(false)
    }
}

impl ScriptWorld for SimDialogueContext<'_> {
    fn flag(&self, name: &str) -> bool {
        self.sim.economy.flags.get(name)
    }

    fn quest_stage(&self, quest: &ContentId) -> Option<usize> {
        self.sim.economy.quest_log.stage(quest)
    }

    fn item_count(&self, item: &ContentId) -> u32 {
        self.count(item)
    }

    fn gold(&self) -> u64 {
        self.sim.party.as_ref().map_or(0, |p| p.gold)
    }

    /// The best value among party members.
    fn skill_value(&self, skill: &ContentId) -> i32 {
        self.best_skill(skill)
    }
}

impl DialogueContext for SimDialogueContext<'_> {
    fn quest_active(&self, quest: &ContentId) -> bool {
        self.sim.economy.quest_log.is_active(quest)
    }

    fn quest_completed(&self, quest: &ContentId) -> bool {
        self.sim.economy.quest_log.is_completed(quest)
    }

    fn quest_stage(&self, quest: &ContentId) -> Option<usize> {
        self.sim.economy.quest_log.stage(quest)
    }

    fn item_count(&self, item: &ContentId) -> u32 {
        self.count(item)
    }

    fn gold(&self) -> u64 {
        self.sim.party.as_ref().map_or(0, |p| p.gold)
    }

    fn level(&self) -> u32 {
        self.sim
            .party
            .as_ref()
            .and_then(|p| p.lead().sheet.as_ref())
            .map_or(1, |s| s.level)
    }

    fn flag(&self, flag: &str) -> bool {
        self.sim.economy.flags.get(flag)
    }

    fn reputation(&self, faction: &ContentId) -> i16 {
        self.sim.economy.reputation.get(faction)
    }

    fn skill_check(&self, skill: &ContentId, minimum_rank: u8, scope: SkillCheckScope) -> bool {
        let need = i32::from(minimum_rank);
        let meets = |m: &Character| self.member_skill(m, skill) >= need;
        match scope {
            SkillCheckScope::ActiveLeader => {
                self.sim.party.as_ref().is_some_and(|p| meets(p.lead()))
            }
            SkillCheckScope::BestInParty => self.best_skill(skill) >= need,
            SkillCheckScope::AnyPartyMember => self.members().any(meets),
            SkillCheckScope::AllPartyMembers => {
                self.members().next().is_some() && self.members().all(meets)
            }
        }
    }

    fn script_condition(&self, script_id: &ContentId, function: &str) -> bool {
        self.call_condition(script_id, function)
    }
}
