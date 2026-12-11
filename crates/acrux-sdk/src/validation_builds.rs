// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Validation of `feats.ron`: prerequisites, maneuver conditions, and passive
//! modifiers.

use crate::database::ContentDatabase;
use crate::validation_error::CampaignValidationError;
use acrux_domain::feats::{FeatPrerequisite, PassiveModifier};
use acrux_domain::types::ContentId;

type Findings = Vec<CampaignValidationError>;

/// Records a dangling reference from `source_kind` `source_id`.
pub(crate) fn unknown_ref(
    out: &mut Findings,
    source_kind: &'static str,
    source_id: &ContentId,
    field: &'static str,
    target_kind: &'static str,
    target_id: &ContentId,
) {
    out.push(CampaignValidationError::UnknownRulesReference {
        source_kind,
        source_id: source_id.to_string(),
        field,
        target_kind,
        target_id: target_id.clone(),
    });
}

/// Validates every feat against the classes, races, skills, and conditions.
pub(crate) fn validate_feats(db: &ContentDatabase, out: &mut Findings) {
    let rules = &db.rules;
    for feat in rules.feats.iter() {
        let id = &feat.id;
        let mut warn = |reason: String| {
            out.push(CampaignValidationError::InvalidFeatValue {
                feat_id: id.clone(),
                reason,
            });
        };
        let mut missing: Vec<(&'static str, &'static str, ContentId)> = Vec::new();
        for prerequisite in &feat.prerequisites {
            match prerequisite {
                FeatPrerequisite::Class(c) if rules.classes.get(c).is_none() => {
                    missing.push(("prerequisites", "class", c.clone()));
                }
                FeatPrerequisite::Race(r) if rules.races.get(r).is_none() => {
                    missing.push(("prerequisites", "race", r.clone()));
                }
                FeatPrerequisite::MinSkill { skill_id, .. }
                    if rules.skills.get(skill_id).is_none() =>
                {
                    missing.push(("prerequisites", "skill", skill_id.clone()));
                }
                FeatPrerequisite::Feat(f) if rules.feats.get(f).is_none() => {
                    missing.push(("prerequisites", "feat", f.clone()));
                }
                FeatPrerequisite::MinLevel(level)
                    if !(1..=rules.levels.system.leveling.max_level).contains(level) =>
                {
                    let max = rules.levels.system.leveling.max_level;
                    warn(format!("MinLevel {level} is outside 1..={max}"));
                }
                FeatPrerequisite::MinAttribute { value, .. } if !(1..=100).contains(value) => {
                    warn(format!("MinAttribute value {value} is outside 1..=100"));
                }
                _ => {}
            }
        }
        for modifier in &feat.passive {
            if let PassiveModifier::Skill { skill_id, .. } = modifier
                && rules.skills.get(skill_id).is_none()
            {
                missing.push(("passive", "skill", skill_id.clone()));
            }
        }
        if let Some(condition) = &feat.maneuver_condition
            && rules.conditions.get(condition).is_none()
        {
            missing.push(("maneuver_condition", "condition", condition.clone()));
        }
        for (field, kind, target) in missing {
            unknown_ref(out, "feat", id, field, kind, &target);
        }
    }
}
