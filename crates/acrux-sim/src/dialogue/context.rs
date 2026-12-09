// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dialogue conditions evaluated from the active speaker's point of view.

use crate::Simulation;
use crate::scripting::SimDialogueContext;
use acrux_domain::dialogue::{DialogueContext, SkillCheckScope};
use acrux_domain::items::types::Alignment;
use acrux_domain::party::Character;
use acrux_domain::stats::Attribute;
use acrux_domain::types::ContentId;

/// A [`DialogueContext`] whose class, race, alignment, stat, and
/// `ActiveLeader`-scoped skill conditions read the speaking character. Items,
/// gold, flags, quests, and party-scoped skills read the whole party.
pub(crate) struct SpeakerContext<'a> {
    base: SimDialogueContext<'a>,
    sim: &'a Simulation,
    speaker: Option<&'a Character>,
}

impl<'a> SpeakerContext<'a> {
    pub(crate) fn new(sim: &'a Simulation, speaker: Option<&'a Character>) -> Self {
        Self {
            base: SimDialogueContext::new(sim),
            sim,
            speaker,
        }
    }

    fn sheet(&self) -> Option<&'a acrux_domain::character::CharacterSheet> {
        self.speaker.and_then(|s| s.sheet.as_ref())
    }
}

impl DialogueContext for SpeakerContext<'_> {
    fn quest_active(&self, quest: &ContentId) -> bool {
        self.base.quest_active(quest)
    }
    fn quest_completed(&self, quest: &ContentId) -> bool {
        self.base.quest_completed(quest)
    }
    fn quest_stage(&self, quest: &ContentId) -> Option<usize> {
        DialogueContext::quest_stage(&self.base, quest)
    }
    fn item_count(&self, item: &ContentId) -> u32 {
        DialogueContext::item_count(&self.base, item)
    }
    fn gold(&self) -> u64 {
        DialogueContext::gold(&self.base)
    }
    fn level(&self) -> u32 {
        self.base.level()
    }
    fn flag(&self, flag: &str) -> bool {
        DialogueContext::flag(&self.base, flag)
    }
    fn reputation(&self, faction: &ContentId) -> i16 {
        self.base.reputation(faction)
    }
    fn skill_check(&self, skill: &ContentId, minimum_rank: u8, scope: SkillCheckScope) -> bool {
        if scope == SkillCheckScope::ActiveLeader
            && let Some(speaker) = self.speaker
        {
            return self
                .sim
                .skill_breakdown(speaker, skill)
                .is_some_and(|b| b.total >= i32::from(minimum_rank));
        }
        self.base.skill_check(skill, minimum_rank, scope)
    }
    fn script_condition(&self, script_id: &ContentId, function: &str) -> bool {
        self.base.script_condition(script_id, function)
    }
    fn has_class(&self, class: &ContentId) -> bool {
        self.sheet().is_some_and(|s| s.has_class(class))
    }
    fn is_race(&self, race: &ContentId) -> bool {
        self.sheet().is_some_and(|s| s.race_id == *race)
    }
    fn is_alignment(&self, alignment: Alignment) -> bool {
        self.sheet().is_some_and(|s| s.alignment == alignment)
    }
    fn stat_value(&self, attribute: Attribute) -> u8 {
        self.sheet().map_or(0, |s| s.stats.get(attribute).current)
    }
    fn companion_approval(&self, companion: &ContentId) -> i16 {
        self.sim.companion_approval(companion)
    }
}
