// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Multiclassing: up to three classes per character, chosen on level-up.
//!
//! The character level is the sum of all class levels. The primary class
//! (`CharacterSheet::class_id`) holds `level` minus the levels in
//! `extra_classes`.

use crate::character::{CharacterSheet, ClassLevel};
use crate::classes::ClassDatabase;
use crate::progression::ProgressionError;
use crate::rules::RulesContent;
use crate::stats::Attribute;
use crate::types::ContentId;
use std::collections::BTreeSet;
use thiserror::Error;

/// Most classes a character can hold, primary included.
pub const MAX_CLASSES: usize = 3;

/// Why a multiclass level-up is refused.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum MulticlassError {
    /// The class is not in `classes.ron`.
    #[error("Unknown class '{0}'")]
    UnknownClass(ContentId),
    /// A fourth class was requested.
    #[error("A character holds at most {MAX_CLASSES} classes")]
    TooManyClasses,
    /// The class's attribute requirement is not met.
    #[error("Class '{class}' needs {attribute:?} {required}, have {actual}")]
    RequirementNotMet {
        /// Class being taken.
        class: ContentId,
        /// Attribute required.
        attribute: Attribute,
        /// Value required.
        required: u8,
        /// Value held.
        actual: u8,
    },
    /// The character is dead, capped, or short of experience.
    #[error(transparent)]
    Progression(#[from] ProgressionError),
}

/// Result of one multiclass level-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MulticlassLevelUp {
    /// Character level reached.
    pub level: u32,
    /// Class that gained the level.
    pub class_id: ContentId,
    /// Hit points gained.
    pub hp_gained: u16,
    /// Spell points gained.
    pub sp_gained: u16,
    /// New split of levels per class, primary first.
    pub class_levels: Vec<(ContentId, u32)>,
}

/// Levels per held class, primary first. The primary holds the levels not
/// assigned to extra classes (at least one when the level is at least one).
///
/// # Examples
///
/// ```
/// use acrux_domain::character::{CharacterSheet, ClassLevel};
/// use acrux_domain::classes::ClassDatabase;
/// use acrux_domain::multiclass::class_levels;
/// use acrux_domain::races::RaceDatabase;
/// use acrux_domain::stats::Stats;
/// use acrux_domain::types::ContentId;
///
/// let classes = ClassDatabase::from_ron(r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
/// let races = RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
/// let class = classes.iter().next().ok_or("class")?;
/// let race = races.iter().next().ok_or("race")?;
/// let mut sheet = CharacterSheet::create(ContentId::new("a")?, "A", class, race, Stats::default());
/// sheet.level = 4;
/// sheet.extra_classes.push(ClassLevel { class_id: ContentId::new("rogue")?, levels: 1 });
/// let split = class_levels(&sheet);
/// assert_eq!((split[0].1, split[1].1), (3, 1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn class_levels(sheet: &CharacterSheet) -> Vec<(ContentId, u32)> {
    let extra: u32 = sheet.extra_classes.iter().map(|c| c.levels).sum();
    let mut split = vec![(sheet.class_id.clone(), sheet.level.saturating_sub(extra))];
    split.extend(
        sheet
            .extra_classes
            .iter()
            .map(|c| (c.class_id.clone(), c.levels)),
    );
    split
}

/// Total hit dice: one per character level, whatever the class.
#[must_use]
pub const fn total_hit_dice(sheet: &CharacterSheet) -> u32 {
    sheet.level
}

/// Hit dice per class as `(faces, count)`, primary first. Classes missing from
/// `classes` are skipped.
#[must_use]
pub fn hit_dice(sheet: &CharacterSheet, classes: &ClassDatabase) -> Vec<(u8, u32)> {
    class_levels(sheet)
        .into_iter()
        .filter_map(|(id, n)| classes.get(&id).map(|c| (c.hit_die, n)))
        .collect()
}

/// The union of proficiencies granted by every held class.
#[must_use]
pub fn proficiencies(sheet: &CharacterSheet, classes: &ClassDatabase) -> BTreeSet<ContentId> {
    class_levels(sheet)
        .iter()
        .filter_map(|(id, _)| classes.get(id))
        .flat_map(|c| c.proficiencies.iter().cloned())
        .collect()
}

/// Whether a level in `class` may be taken. A class already held can always be
/// advanced. A new class needs a free class slot (at most [`MAX_CLASSES`]) and
/// its `multiclass_requirement`, if any.
///
/// # Errors
///
/// Returns [`MulticlassError`] for an unknown class, a full class list, or an
/// unmet requirement.
pub fn can_multiclass(
    sheet: &CharacterSheet,
    class: &ContentId,
    rules: &RulesContent,
) -> Result<(), MulticlassError> {
    let def = rules
        .classes
        .get(class)
        .ok_or_else(|| MulticlassError::UnknownClass(class.clone()))?;
    if sheet.has_class(class) {
        return Ok(());
    }
    if sheet.extra_classes.len() + 1 >= MAX_CLASSES {
        return Err(MulticlassError::TooManyClasses);
    }
    if let Some((attribute, required)) = def.multiclass_requirement {
        let actual = sheet.stats.get(attribute).current;
        if actual < required {
            return Err(MulticlassError::RequirementNotMet {
                class: class.clone(),
                attribute,
                required,
                actual,
            });
        }
    }
    Ok(())
}

/// Maximum spell points from every held caster class, each at its own level.
fn aggregate_spell_points(sheet: &CharacterSheet, classes: &ClassDatabase) -> u16 {
    class_levels(sheet)
        .iter()
        .filter_map(|(id, level)| {
            let caster = classes.get(id)?.caster.as_ref()?;
            Some(caster.spell_points(*level, sheet.stats.get(caster.stat).current))
        })
        .fold(0u16, u16::saturating_add)
}

/// Gains one character level in `class_id`, a held class or a new one.
///
/// The level threshold is read from the PRIMARY class's experience curve in
/// `rules.levels`. Hit points gained are a roll of the advanced class's hit die
/// plus the endurance modifier (at least 1), as in
/// [`crate::progression::level_up`]. Spell points are recomputed by summing
/// each caster class's points at that class's own level; the pool only ever
/// rises, by the difference. `roll(sides)` returns a die result in `1..=sides`.
///
/// # Errors
///
/// Returns [`MulticlassError`] when the character is dead, capped, short of
/// experience, or the class is refused by [`can_multiclass`]. The sheet is
/// unchanged on error.
///
/// # Examples
///
/// ```
/// use acrux_domain::character::CharacterSheet;
/// use acrux_domain::multiclass::level_up_in_class;
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::stats::Stats;
/// use acrux_domain::types::ContentId;
///
/// let mut rules = RulesContent::default();
/// rules.classes = acrux_domain::classes::ClassDatabase::from_ron(
///     r#"[(id: "knight", name: "Knight", hit_die: 10), (id: "rogue", name: "Rogue", hit_die: 8)]"#)?;
/// rules.races = acrux_domain::races::RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
/// let knight = rules.classes.get(&ContentId::new("knight")?).ok_or("class")?;
/// let race = rules.races.iter().next().ok_or("race")?;
/// let mut sheet = CharacterSheet::create(ContentId::new("a")?, "A", knight, race, Stats::default());
/// sheet.experience = 1000;
/// let up = level_up_in_class(&mut sheet, &ContentId::new("rogue")?, &rules, &mut |sides| sides)?;
/// assert_eq!((up.level, up.hp_gained), (2, 8));
/// assert_eq!(sheet.extra_classes.len(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn level_up_in_class(
    sheet: &mut CharacterSheet,
    class_id: &ContentId,
    rules: &RulesContent,
    roll: &mut dyn FnMut(u8) -> u8,
) -> Result<MulticlassLevelUp, MulticlassError> {
    if !sheet.is_alive() {
        return Err(ProgressionError::CharacterDead.into());
    }
    if sheet.level >= rules.levels.system.leveling.max_level {
        return Err(ProgressionError::MaxLevelReached.into());
    }
    can_multiclass(sheet, class_id, rules)?;
    let needed = rules.levels.xp_for_level(&sheet.class_id, sheet.level + 1);
    if sheet.experience < needed {
        return Err(ProgressionError::NotEnoughExperience {
            needed,
            current: sheet.experience,
        }
        .into());
    }
    let hit_die = rules
        .classes
        .get(class_id)
        .map(|c| c.hit_die)
        .ok_or_else(|| MulticlassError::UnknownClass(class_id.clone()))?;

    sheet.level += 1;
    if *class_id != sheet.class_id {
        match sheet
            .extra_classes
            .iter_mut()
            .find(|c| c.class_id == *class_id)
        {
            Some(entry) => entry.levels += 1,
            None => sheet.extra_classes.push(ClassLevel {
                class_id: class_id.clone(),
                levels: 1,
            }),
        }
    }
    let system = &rules.levels.system;
    let hp =
        system
            .leveling
            .hp_for_level(hit_die, roll(hit_die), system.bonus(sheet.stats.endurance));
    let hp_gained = u16::try_from(hp)
        .unwrap_or(1)
        .saturating_add(sheet.feat_bonuses.hp_per_level);
    sheet.hp.base = sheet.hp.base.saturating_add(hp_gained);
    sheet.hp.current = sheet.hp.current.saturating_add(hp_gained);
    let total = aggregate_spell_points(sheet, &rules.classes)
        .saturating_add(sheet.feat_bonuses.spell_points);
    let sp_gained = total.saturating_sub(sheet.sp.base);
    sheet.sp.base = sheet.sp.base.saturating_add(sp_gained);
    sheet.sp.current = sheet.sp.current.saturating_add(sp_gained);
    Ok(MulticlassLevelUp {
        level: sheet.level,
        class_id: class_id.clone(),
        hp_gained,
        sp_gained,
        class_levels: class_levels(sheet),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progression::{ProgressionError as PE, level_up};
    use crate::races::RaceDatabase;
    use crate::stats::Stats;

    fn id(s: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
        Ok(ContentId::new(s)?)
    }

    fn setup() -> Result<(RulesContent, CharacterSheet), Box<dyn std::error::Error>> {
        let mut rules = RulesContent {
            races: RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?,
            levels: crate::levels::LevelDatabase::from_ron(
                r#"[(id: "mage", thresholds: [0, 10, 20, 30, 40]),
                (id: "knight", thresholds: [0, 500, 1000, 1500, 2000])]"#,
            )?,
            ..RulesContent::default()
        };
        rules.classes = ClassDatabase::from_ron(
            r#"[
            (id: "mage", name: "Mage", hit_die: 4, proficiencies: ["staff"],
             caster: Some((school: "arcane", stat: Intellect, full_caster: true))),
            (id: "cleric", name: "Cleric", hit_die: 8, proficiencies: ["mace", "staff"],
             caster: Some((school: "divine", stat: Personality, full_caster: false))),
            (id: "rogue", name: "Rogue", hit_die: 8, multiclass_requirement: Some((Speed, 13))),
            (id: "knight", name: "Knight", hit_die: 10),
            ]"#,
        )?;
        let mage = rules.classes.get(&id("mage")?).ok_or("class")?;
        let race = rules.races.get(&id("human")?).ok_or("race")?;
        let sheet = CharacterSheet::create(id("a")?, "A", mage, race, Stats::default());
        Ok((rules, sheet))
    }

    #[test]
    fn test_level_up_in_class_aggregates_hp_sp_and_class_split()
    -> Result<(), Box<dyn std::error::Error>> {
        let (rules, mut sheet) = setup()?;
        sheet.experience = 1_000_000;
        let mut max = |sides: u8| sides;
        // Level 2 in cleric: mage 1 level (2 sp) + half caster 1 level (0 sp).
        let up = level_up_in_class(&mut sheet, &id("cleric")?, &rules, &mut max)?;
        assert_eq!((up.level, up.hp_gained, up.sp_gained), (2, 8, 0));
        // Level 3 in cleric: half caster at 2 levels adds 2 sp.
        let up = level_up_in_class(&mut sheet, &id("cleric")?, &rules, &mut max)?;
        assert_eq!((up.hp_gained, up.sp_gained), (8, 2));
        assert_eq!(up.class_levels, vec![(id("mage")?, 1), (id("cleric")?, 2)]);
        // Mage level 4: full caster at 2 levels adds 2 more.
        let up = level_up_in_class(&mut sheet, &id("mage")?, &rules, &mut max)?;
        assert_eq!((up.hp_gained, up.sp_gained), (4, 2));
        assert_eq!((sheet.hp.base, sheet.sp.base), (4 + 8 + 8 + 4, 6));
        assert_eq!(total_hit_dice(&sheet), 4);
        assert_eq!(hit_dice(&sheet, &rules.classes), vec![(4, 2), (8, 2)]);
        assert_eq!(
            proficiencies(&sheet, &rules.classes),
            [id("mace")?, id("staff")?].into_iter().collect()
        );
        Ok(())
    }

    #[test]
    fn test_level_up_in_class_enforces_limits_and_primary_curve()
    -> Result<(), Box<dyn std::error::Error>> {
        let (rules, mut sheet) = setup()?;
        let mut max = |sides: u8| sides;
        // Primary (mage) curve needs 10 xp for level 2.
        sheet.experience = 9;
        assert_eq!(
            level_up_in_class(&mut sheet, &id("knight")?, &rules, &mut max),
            Err(MulticlassError::Progression(PE::NotEnoughExperience {
                needed: 10,
                current: 9
            }))
        );
        sheet.experience = 1000;
        // Requirement: rogue needs Speed 13.
        assert!(matches!(
            level_up_in_class(&mut sheet, &id("rogue")?, &rules, &mut max),
            Err(MulticlassError::RequirementNotMet {
                required: 13,
                actual: 10,
                ..
            })
        ));
        assert_eq!(
            level_up_in_class(&mut sheet, &id("ghost")?, &rules, &mut max),
            Err(MulticlassError::UnknownClass(id("ghost")?))
        );
        assert_eq!(sheet.level, 1);
        sheet.stats.speed = crate::stats::AttributePair::new(13);
        level_up_in_class(&mut sheet, &id("rogue")?, &rules, &mut max)?;
        level_up_in_class(&mut sheet, &id("knight")?, &rules, &mut max)?;
        // A fourth class is refused, but advancing a held one is fine.
        assert_eq!(
            level_up_in_class(&mut sheet, &id("cleric")?, &rules, &mut max),
            Err(MulticlassError::TooManyClasses)
        );
        level_up_in_class(&mut sheet, &id("rogue")?, &rules, &mut max)?;
        assert_eq!(sheet.extra_classes.len(), 2);
        assert_eq!(sheet.level, 4);
        Ok(())
    }

    #[test]
    fn test_level_up_single_class_matches_multiclass_in_primary()
    -> Result<(), Box<dyn std::error::Error>> {
        let (rules, sheet) = setup()?;
        let mage = rules.classes.get(&id("mage")?).ok_or("class")?;
        let mut a = sheet.clone();
        let mut b = sheet;
        a.experience = 100;
        b.experience = 100;
        let mut roll = |_| 3;
        let single = level_up(&mut a, mage, &rules.levels, &mut roll)?;
        let multi = level_up_in_class(&mut b, &id("mage")?, &rules, &mut roll)?;
        assert_eq!(
            (single.level, single.hp_gained, single.sp_gained),
            (multi.level, multi.hp_gained, multi.sp_gained)
        );
        assert_eq!(a, b);
        Ok(())
    }
}
