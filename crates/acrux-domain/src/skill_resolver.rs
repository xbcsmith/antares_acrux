// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Effective skill values from level scaling, class and race grants, and ranks.

use crate::character::CharacterSheet;
use crate::classes::{ClassDatabase, ClassDefinition};
use crate::races::RaceDefinition;
use crate::skills::{SkillDefinition, SkillGrant};

/// The parts that make up an effective skill value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillBreakdown {
    /// From the skill's level scaling.
    pub scaling: i32,
    /// From class grants.
    pub class: i32,
    /// From race grants.
    pub race: i32,
    /// Trained ranks.
    pub trained: i32,
    /// From taken feats.
    pub feat: i32,
    /// Sum clamped to `0..=max_rank`.
    pub total: i32,
}

fn grant_total(grants: &[SkillGrant], skill: &SkillDefinition, level: u32) -> i32 {
    grants
        .iter()
        .filter(|g| g.skill_id == skill.id)
        .fold(0, |sum, g| sum.saturating_add(g.bonus_at(level)))
}

fn feat_bonus(sheet: &CharacterSheet, skill: &SkillDefinition) -> i32 {
    sheet
        .feat_bonuses
        .skills
        .get(&skill.id)
        .copied()
        .unwrap_or(0)
}

/// Resolves a character's value in `skill`.
#[must_use]
pub fn effective_skill(
    skill: &SkillDefinition,
    sheet: &CharacterSheet,
    class: &ClassDefinition,
    race: &RaceDefinition,
) -> SkillBreakdown {
    let scaling = skill.scaling.bonus_at(sheet.level);
    let class = grant_total(&class.skill_grants, skill, sheet.level);
    let race = grant_total(&race.skill_grants, skill, sheet.level);
    let trained = i32::from(sheet.trained_rank(&skill.id));
    let feat = feat_bonus(sheet, skill);
    let total = scaling
        .saturating_add(class)
        .saturating_add(race)
        .saturating_add(trained)
        .saturating_add(feat)
        .clamp(0, i32::from(skill.max_rank));
    SkillBreakdown {
        scaling,
        class,
        race,
        trained,
        feat,
        total,
    }
}

/// Resolves a character's value in `skill` for a multiclass character: each
/// held class contributes its grants evaluated at that class's own level (see
/// [`crate::multiclass::class_levels`]); classes missing from `classes` are
/// skipped. Scaling and race grants use the character level.
#[must_use]
pub fn effective_skill_multi(
    skill: &SkillDefinition,
    sheet: &CharacterSheet,
    classes: &ClassDatabase,
    race: &RaceDefinition,
) -> SkillBreakdown {
    let scaling = skill.scaling.bonus_at(sheet.level);
    let class = crate::multiclass::class_levels(sheet)
        .iter()
        .filter_map(|(id, level)| classes.get(id).map(|c| (c, *level)))
        .fold(0i32, |sum, (c, level)| {
            sum.saturating_add(grant_total(&c.skill_grants, skill, level))
        });
    let race = grant_total(&race.skill_grants, skill, sheet.level);
    let trained = i32::from(sheet.trained_rank(&skill.id));
    let feat = feat_bonus(sheet, skill);
    let total = scaling
        .saturating_add(class)
        .saturating_add(race)
        .saturating_add(trained)
        .saturating_add(feat)
        .clamp(0, i32::from(skill.max_rank));
    SkillBreakdown {
        scaling,
        class,
        race,
        trained,
        feat,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classes::ClassDatabase;
    use crate::races::RaceDatabase;
    use crate::skills::SkillDatabase;
    use crate::stats::Stats;
    use crate::types::ContentId;

    #[test]
    fn test_effective_skill_sums_sources_and_clamps() -> Result<(), Box<dyn std::error::Error>> {
        let skills = SkillDatabase::from_ron(
            r#"[(id: "stealth", name: "Stealth", category: Utility, scaling: Linear(per_level: 1), max_rank: 10)]"#,
        )?;
        let classes = ClassDatabase::from_ron(
            r#"[(id: "rogue", name: "Rogue", hit_die: 8, skill_grants: [(skill_id: "stealth", flat_bonus: 3)])]"#,
        )?;
        let races = RaceDatabase::from_ron(
            r#"[(id: "elf", name: "Elf", skill_grants: [(skill_id: "stealth", flat_bonus: 2)])]"#,
        )?;
        let id = ContentId::new("stealth")?;
        let skill = skills.get(&id).ok_or("skill")?;
        let class = classes.get(&ContentId::new("rogue")?).ok_or("class")?;
        let race = races.get(&ContentId::new("elf")?).ok_or("race")?;
        let mut sheet =
            CharacterSheet::create(ContentId::new("v")?, "V", class, race, Stats::default());
        sheet.level = 3;
        for (trained, expected) in [(0, 7), (50, 10)] {
            sheet.skill_ranks.insert(id.clone(), trained);
            assert_eq!(effective_skill(skill, &sheet, class, race).total, expected);
        }
        Ok(())
    }
}
