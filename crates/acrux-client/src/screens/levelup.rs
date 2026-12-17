// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Multiclass level-up wizard view model: who may level, which class each
//! level can go to, what it would give, and whether a feat slot is open.

use super::creation::{FeatRow, attribute_label, describe_prerequisite};
use acrux_domain::character::CharacterSheet;
use acrux_domain::multiclass::{
    MAX_CLASSES, MulticlassError, can_multiclass, class_levels, level_up_in_class,
};
use acrux_domain::party::{Character, Party};
use acrux_domain::progression::can_level_up;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid};

/// One class a member could advance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassChoice {
    /// Class.
    pub class_id: ContentId,
    /// Display name.
    pub name: String,
    /// Levels already held in the class (zero for a new class).
    pub held_levels: u32,
    /// Hit die text, such as `d10`.
    pub hit_die: String,
    /// Average hit points the level gives, endurance included.
    pub avg_hp: u16,
    /// Spell points the level adds.
    pub sp_gain: u16,
    /// Requirement text for a new class, such as `Intellect 13`.
    pub requirement: Option<String>,
    /// `Ok` when the level can be taken, else the reason it cannot.
    pub gate: Result<(), String>,
}

/// A party member who has earned a level.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelUpView {
    /// Member.
    pub member: EntityUid,
    /// Display name.
    pub name: String,
    /// Character level now.
    pub level: u32,
    /// Class levels as text, such as `Knight 3 / Rogue 1`.
    pub split: String,
    /// Classes in the order shown: held classes, then others.
    pub choices: Vec<ClassChoice>,
    /// A feat slot is free.
    pub feat_slot_open: bool,
}

/// Members of the party who can level up, by primary-class experience rules.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::levelup_members;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// // A member without a sheet never levels.
/// assert!(levelup_members(&party, &RulesContent::default()).is_empty());
/// ```
#[must_use]
pub fn levelup_members(party: &Party, rules: &RulesContent) -> Vec<EntityUid> {
    party
        .members()
        .iter()
        .filter(|m| {
            m.sheet
                .as_ref()
                .is_some_and(|s| can_level_up(s, &rules.levels))
        })
        .map(|m| m.uid)
        .collect()
}

fn requirement_text(class_id: &ContentId, rules: &RulesContent) -> Option<String> {
    rules
        .classes
        .get(class_id)
        .and_then(|c| c.multiclass_requirement)
        .map(|(attribute, value)| format!("{} {value}", attribute_label(attribute)))
}

fn refusal_text(error: &MulticlassError) -> String {
    match error {
        MulticlassError::TooManyClasses => {
            format!("At most {MAX_CLASSES} classes")
        }
        MulticlassError::RequirementNotMet {
            attribute,
            required,
            actual,
            ..
        } => format!(
            "Needs {} {required} (have {actual})",
            attribute_label(*attribute)
        ),
        other => other.to_string(),
    }
}

/// The level-up screen for `member`, or `None` when they cannot level.
///
/// Hit points are the average of the die plus the endurance modifier (at least
/// 1). Spell points come from a trial level-up on a copy of the sheet, so they
/// match what the simulation will grant.
#[must_use]
pub fn levelup_view(member: &Character, rules: &RulesContent) -> Option<LevelUpView> {
    let sheet = member.sheet.as_ref()?;
    if !can_level_up(sheet, &rules.levels) {
        return None;
    }
    let held: Vec<(ContentId, u32)> = class_levels(sheet);
    let split = held
        .iter()
        .map(|(id, n)| {
            let name = rules
                .classes
                .get(id)
                .map_or_else(|| id.to_string(), |c| c.name.clone());
            format!("{name} {n}")
        })
        .collect::<Vec<_>>()
        .join(" / ");
    let mut ids: Vec<ContentId> = held.iter().map(|(id, _)| id.clone()).collect();
    let others: Vec<ContentId> = rules
        .classes
        .iter()
        .map(|c| c.id.clone())
        .filter(|id| !ids.contains(id))
        .collect();
    ids.extend(others);
    let choices = ids
        .into_iter()
        .filter_map(|class_id| {
            let class = rules.classes.get(&class_id)?;
            let held_levels = held
                .iter()
                .find(|(id, _)| *id == class_id)
                .map_or(0, |(_, n)| *n);
            let gate = can_multiclass(sheet, &class_id, rules).map_err(|e| refusal_text(&e));
            let mut trial: CharacterSheet = sheet.clone();
            let sp_gain = level_up_in_class(&mut trial, &class_id, rules, &mut |s| s)
                .map_or(0, |up| up.sp_gained);
            let avg =
                i32::from(class.hit_die) / 2 + 1 + rules.levels.system.bonus(sheet.stats.endurance);
            Some(ClassChoice {
                name: class.name.clone(),
                hit_die: format!("d{}", class.hit_die),
                avg_hp: u16::try_from(avg.max(1)).unwrap_or(1),
                sp_gain,
                requirement: (held_levels == 0)
                    .then(|| requirement_text(&class_id, rules))
                    .flatten(),
                class_id,
                held_levels,
                gate,
            })
        })
        .collect();
    let slots = acrux_domain::feats::feat_slots(sheet.level);
    Some(LevelUpView {
        member: member.uid,
        name: member.name.clone(),
        level: sheet.level,
        split,
        choices,
        feat_slot_open: u32::try_from(sheet.feats.len()).unwrap_or(u32::MAX) < slots,
    })
}

/// Feats the member could take now, with unmet prerequisites in words.
/// Empty when no slot is free.
#[must_use]
pub fn member_feat_rows(member: &Character, rules: &RulesContent) -> Vec<FeatRow> {
    let Some(sheet) = member.sheet.as_ref() else {
        return Vec::new();
    };
    let slots = acrux_domain::feats::feat_slots(sheet.level);
    if u32::try_from(sheet.feats.len()).unwrap_or(u32::MAX) >= slots {
        return Vec::new();
    }
    rules
        .feats
        .iter()
        .filter(|f| !sheet.feats.contains(&f.id))
        .map(|feat| FeatRow {
            id: feat.id.clone(),
            name: feat.name.clone(),
            description: feat.description.clone(),
            unmet: rules
                .feats
                .unmet_prerequisites(&feat.id, sheet, rules)
                .iter()
                .map(|u| describe_prerequisite(&u.prerequisite, rules))
                .collect(),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests read checked-in fixtures; a failure is the assertion.
mod tests {
    use super::*;
    use crate::screens::test_support::{rules, test_party};

    #[test]
    fn test_levelup_view_with_xp_lists_choices_and_gates_new_classes() {
        let rules = rules();
        let mut party = test_party(&rules);
        let uid = party.lead_member_uid();
        assert!(levelup_members(&party, &rules).is_empty());
        let lead = party
            .members_mut()
            .iter_mut()
            .find(|m| m.uid == uid)
            .expect("lead");
        lead.sheet.as_mut().expect("sheet").experience = 1_000_000;
        assert_eq!(levelup_members(&party, &rules), [uid]);
        let lead = party.member(uid).expect("lead");
        let view = levelup_view(lead, &rules).expect("can level");
        let primary = lead.sheet.as_ref().expect("sheet").class_id.clone();
        let first = &view.choices[0];
        assert_eq!(first.class_id, primary, "held class first");
        assert!(first.gate.is_ok());
        assert!(first.held_levels >= 1);
        assert!(first.avg_hp >= 1);
        // Held classes never show a requirement; refused choices say why.
        assert!(first.requirement.is_none());
        for choice in &view.choices {
            if let Err(reason) = &choice.gate {
                assert!(!reason.is_empty());
            }
        }
        assert!(view.feat_slot_open);
    }
}
