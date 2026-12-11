// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Experience awards and level-ups, automatic or through an NPC trainer.

use crate::character::CharacterSheet;
use crate::classes::ClassDefinition;
use crate::levels::LevelDatabase;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// When earned levels are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProgressionMode {
    /// As soon as the experience is earned.
    #[default]
    Auto,
    /// Only when a trainer is paid.
    NpcTrainer,
}

/// Errors produced by progression.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ProgressionError {
    /// Already at the campaign's maximum level.
    #[error("Maximum level reached")]
    MaxLevelReached,
    /// The next level is not yet earned.
    #[error("Need {needed} experience, have {current}")]
    NotEnoughExperience {
        /// Threshold of the next level.
        needed: u64,
        /// Experience held.
        current: u64,
    },
    /// The dead gain nothing.
    #[error("Character is dead")]
    CharacterDead,
    /// The trainer's fee exceeds the party gold.
    #[error("Training costs {cost} gold, have {gold}")]
    NotEnoughGold {
        /// Fee.
        cost: u64,
        /// Gold held.
        gold: u64,
    },
}

/// Result of one gained level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelUp {
    /// Level reached.
    pub level: u32,
    /// Hit points gained.
    pub hp_gained: u16,
    /// Spell points gained.
    pub sp_gained: u16,
}

/// Gold a trainer charges to raise a character from `level`.
#[must_use]
pub fn training_cost(level: u32, base_cost: u64) -> u64 {
    base_cost.saturating_mul(u64::from(level))
}

/// Whether the next level is earned.
#[must_use]
pub fn can_level_up(sheet: &CharacterSheet, levels: &LevelDatabase) -> bool {
    sheet.is_alive()
        && sheet.level < levels.system.leveling.max_level
        && sheet.experience >= levels.xp_for_level(&sheet.class_id, sheet.level + 1)
}

/// Gains one level. `roll(sides)` returns a die result in `1..=sides`.
///
/// # Errors
///
/// Returns [`ProgressionError`] when the character is dead, capped, or short of
/// experience.
pub fn level_up(
    sheet: &mut CharacterSheet,
    class: &ClassDefinition,
    levels: &LevelDatabase,
    roll: &mut dyn FnMut(u8) -> u8,
) -> Result<LevelUp, ProgressionError> {
    if !sheet.is_alive() {
        return Err(ProgressionError::CharacterDead);
    }
    if sheet.level >= levels.system.leveling.max_level {
        return Err(ProgressionError::MaxLevelReached);
    }
    let needed = levels.xp_for_level(&sheet.class_id, sheet.level + 1);
    if sheet.experience < needed {
        return Err(ProgressionError::NotEnoughExperience {
            needed,
            current: sheet.experience,
        });
    }
    sheet.level += 1;
    let system = &levels.system;
    let hp = system.leveling.hp_for_level(
        class.hit_die,
        roll(class.hit_die),
        system.bonus(sheet.stats.endurance),
    );
    let hp_gained = u16::try_from(hp)
        .unwrap_or(1)
        .saturating_add(sheet.feat_bonuses.hp_per_level);
    sheet.hp.base = sheet.hp.base.saturating_add(hp_gained);
    sheet.hp.current = sheet.hp.current.saturating_add(hp_gained);
    let sp_gained = class.caster.as_ref().map_or(0, |caster| {
        let total = caster.spell_points(sheet.level, sheet.stats.get(caster.stat).current);
        total
            .saturating_add(sheet.feat_bonuses.spell_points)
            .saturating_sub(sheet.sp.base)
    });
    sheet.sp.base = sheet.sp.base.saturating_add(sp_gained);
    sheet.sp.current = sheet.sp.current.saturating_add(sp_gained);
    Ok(LevelUp {
        level: sheet.level,
        hp_gained,
        sp_gained,
    })
}

/// Adds experience and, in [`ProgressionMode::Auto`], applies every earned level.
///
/// # Errors
///
/// Returns [`ProgressionError::CharacterDead`] for a dead character.
pub fn award_experience(
    sheet: &mut CharacterSheet,
    amount: u64,
    mode: ProgressionMode,
    class: &ClassDefinition,
    levels: &LevelDatabase,
    roll: &mut dyn FnMut(u8) -> u8,
) -> Result<Vec<LevelUp>, ProgressionError> {
    if !sheet.is_alive() {
        return Err(ProgressionError::CharacterDead);
    }
    sheet.experience = sheet.experience.saturating_add(amount);
    let mut gained = Vec::new();
    while mode == ProgressionMode::Auto && can_level_up(sheet, levels) {
        gained.push(level_up(sheet, class, levels, roll)?);
    }
    Ok(gained)
}

/// Pays a trainer for one level. Gold is only spent when the level is gained.
///
/// # Errors
///
/// Returns [`ProgressionError`] for insufficient gold or experience.
pub fn train(
    sheet: &mut CharacterSheet,
    gold: &mut u64,
    base_cost: u64,
    class: &ClassDefinition,
    levels: &LevelDatabase,
    roll: &mut dyn FnMut(u8) -> u8,
) -> Result<LevelUp, ProgressionError> {
    let cost = training_cost(sheet.level, base_cost);
    if *gold < cost {
        return Err(ProgressionError::NotEnoughGold { cost, gold: *gold });
    }
    let result = level_up(sheet, class, levels, roll)?;
    *gold -= cost;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classes::ClassDatabase;
    use crate::races::RaceDatabase;
    use crate::stats::Stats;
    use crate::types::ContentId;

    #[test]
    fn test_award_experience_and_train_follow_mode_and_gold()
    -> Result<(), Box<dyn std::error::Error>> {
        let classes = ClassDatabase::from_ron(
            r#"[(id: "mage", name: "Mage", hit_die: 4, caster: Some((school: "arcane", stat: Intellect, full_caster: true)))]"#,
        )?;
        let races = RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
        let class = classes.get(&ContentId::new("mage")?).ok_or("class")?;
        let race = races.get(&ContentId::new("human")?).ok_or("race")?;
        let levels = LevelDatabase::default();
        let mut roll = |_| 3;
        let fresh =
            CharacterSheet::create(ContentId::new("m")?, "M", class, race, Stats::default());

        // Level 3 needs 2828 experience on the fallback curve.
        for (mode, expected_level) in [(ProgressionMode::Auto, 3), (ProgressionMode::NpcTrainer, 1)]
        {
            let mut sheet = fresh.clone();
            award_experience(&mut sheet, 3000, mode, class, &levels, &mut roll)?;
            assert_eq!(sheet.level, expected_level, "{mode:?}");
        }

        let mut sheet = fresh.clone();
        sheet.experience = 1000;
        let mut gold = 50;
        let poor = train(&mut sheet, &mut gold, 100, class, &levels, &mut roll);
        assert_eq!(
            poor,
            Err(ProgressionError::NotEnoughGold {
                cost: 100,
                gold: 50
            })
        );
        gold = 150;
        let up = train(&mut sheet, &mut gold, 100, class, &levels, &mut roll)?;
        assert_eq!((up.level, up.hp_gained, up.sp_gained, gold), (2, 3, 2, 50));
        Ok(())
    }

    #[test]
    fn test_level_up_follows_campaign_level_cap_and_hp_rules()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::system_rules::HpGain;
        let classes = ClassDatabase::from_ron(r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
        let races = RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
        let class = classes.get(&ContentId::new("knight")?).ok_or("class")?;
        let race = races.get(&ContentId::new("human")?).ok_or("race")?;
        let mut levels = LevelDatabase::default();
        levels.system.leveling.max_level = 2;
        levels.system.leveling.hp_gain = HpGain::Max;
        levels.system.modifier.divisor = 0;
        let mut sheet = CharacterSheet::create_with(
            ContentId::new("k")?,
            "K",
            class,
            race,
            Stats::default(),
            &levels,
        );
        sheet.experience = 1_000_000;
        let up = level_up(&mut sheet, class, &levels, &mut |_| 1)?;
        // The maximum of a d10, with no Endurance modifier.
        assert_eq!((up.level, up.hp_gained), (2, 10));
        assert!(!can_level_up(&sheet, &levels));
        assert_eq!(
            level_up(&mut sheet, class, &levels, &mut |_| 1),
            Err(ProgressionError::MaxLevelReached)
        );
        Ok(())
    }
}
