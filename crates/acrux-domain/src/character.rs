// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The RPG sheet of one character, independent of its place in the world.

use crate::classes::ClassDefinition;
use crate::inventory::{Equipment, Inventory};
use crate::items::types::Alignment;
use crate::levels::LevelDatabase;
use crate::races::RaceDefinition;
use crate::stats::{AttributePair16, Resistances, Stats};
use crate::system_rules::{HpGain, LevelRules};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Levels a character holds in one class beyond its primary class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassLevel {
    /// Class in `classes.ron`.
    pub class_id: ContentId,
    /// Levels taken in that class, from 1.
    pub levels: u32,
}

/// Passive feat bonuses that outlast the moment the feat is taken.
///
/// # Examples
///
/// ```
/// use acrux_domain::character::FeatBonuses;
///
/// assert_eq!(FeatBonuses::default().hp_per_level, 0);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatBonuses {
    /// Extra hit points gained with every level.
    #[serde(default)]
    pub hp_per_level: u16,
    /// Spell points on top of what the character's classes give.
    #[serde(default)]
    pub spell_points: u16,
    /// Bonus per skill.
    #[serde(default)]
    pub skills: BTreeMap<ContentId, i32>,
}

/// Rules-side state of a character: build, pools, belongings, and training.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterSheet {
    /// Authored identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Class in `classes.ron`.
    pub class_id: ContentId,
    /// Race in `races.ron`.
    pub race_id: ContentId,
    /// Level, from 1.
    pub level: u32,
    /// Total experience.
    pub experience: u64,
    /// Primary attributes.
    #[serde(default)]
    pub stats: Stats,
    /// Resistances.
    #[serde(default)]
    pub resistances: Resistances,
    /// Hit points.
    pub hp: AttributePair16,
    /// Spell points.
    #[serde(default)]
    pub sp: AttributePair16,
    /// Backpack.
    #[serde(default)]
    pub inventory: Inventory,
    /// Worn and wielded items.
    #[serde(default)]
    pub equipment: Equipment,
    /// Spells in `spells.ron` this character knows.
    #[serde(default)]
    pub known_spells: BTreeSet<ContentId>,
    /// Trained ranks by skill.
    #[serde(default)]
    pub skill_ranks: BTreeMap<ContentId, u16>,
    /// Moral alignment.
    #[serde(default)]
    pub alignment: Alignment,
    /// Feats in `feats.ron` this character has taken.
    #[serde(default)]
    pub feats: BTreeSet<ContentId>,
    /// Further classes beyond `class_id` (multiclassing, at most two). The
    /// primary class holds `level` minus the sum of these levels.
    #[serde(default)]
    pub extra_classes: Vec<ClassLevel>,
    /// What taken feats keep granting as the character grows.
    #[serde(default)]
    pub feat_bonuses: FeatBonuses,
}

impl CharacterSheet {
    /// Creates a level 1 character: racial modifiers and resistances applied,
    /// a full hit die plus the endurance modifier, and starting spell points.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::character::CharacterSheet;
    /// use acrux_domain::classes::ClassDatabase;
    /// use acrux_domain::races::RaceDatabase;
    /// use acrux_domain::stats::Stats;
    /// use acrux_domain::types::ContentId;
    ///
    /// let classes = ClassDatabase::from_ron(r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
    /// let races = RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
    /// let class = classes.get(&ContentId::new("knight")?).ok_or("class")?;
    /// let race = races.get(&ContentId::new("human")?).ok_or("race")?;
    /// let hero = CharacterSheet::create(ContentId::new("ada")?, "Ada", class, race, Stats::default());
    /// assert_eq!(hero.hp.current, 10);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn create(
        id: ContentId,
        name: impl Into<String>,
        class: &ClassDefinition,
        race: &RaceDefinition,
        stats: Stats,
    ) -> Self {
        Self::create_with(id, name, class, race, stats, &LevelDatabase::default())
    }

    /// Like [`CharacterSheet::create`], following the campaign's rules held by
    /// `levels`: attributes are kept inside the stat limits, the bonus formula
    /// and the starting level apply. Levels above the first add the average hit
    /// die, so a new character is the same every time.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::character::CharacterSheet;
    /// use acrux_domain::classes::ClassDatabase;
    /// use acrux_domain::levels::LevelDatabase;
    /// use acrux_domain::races::RaceDatabase;
    /// use acrux_domain::stats::Stats;
    /// use acrux_domain::types::ContentId;
    ///
    /// let classes = ClassDatabase::from_ron(r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
    /// let races = RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?;
    /// let class = classes.get(&ContentId::new("knight")?).ok_or("class")?;
    /// let race = races.get(&ContentId::new("human")?).ok_or("race")?;
    /// let mut levels = LevelDatabase::default();
    /// levels.system.leveling.starting_level = 3;
    /// let hero = CharacterSheet::create_with(
    ///     ContentId::new("ada")?, "Ada", class, race, Stats::default(), &levels);
    /// assert_eq!(hero.level, 3);
    /// assert_eq!(hero.hp.current, 10 + 2 * 6);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn create_with(
        id: ContentId,
        name: impl Into<String>,
        class: &ClassDefinition,
        race: &RaceDefinition,
        mut stats: Stats,
        levels: &LevelDatabase,
    ) -> Self {
        let system = &levels.system;
        race.apply_modifiers(&mut stats);
        system.stats.clamp_stats(&mut stats);
        let level = system
            .leveling
            .starting_level
            .clamp(1, system.leveling.max_level.max(1));
        let endurance = system.bonus(stats.endurance);
        let mut hp = (i32::from(class.hit_die) + endurance).max(1);
        let average = LevelRules {
            hp_gain: HpGain::Average,
            ..system.leveling
        };
        for _ in 1..level {
            hp = hp.saturating_add(average.hp_for_level(class.hit_die, 1, endurance));
        }
        let sp = class.caster.as_ref().map_or(0, |caster| {
            // Half casters start with one level of points, like full casters.
            let first = if caster.full_caster { 1 } else { 2 };
            caster.spell_points(first.max(level), stats.get(caster.stat).current)
        });
        let experience = levels.xp_for_level(&class.id, level);
        Self {
            id,
            name: name.into(),
            class_id: class.id.clone(),
            race_id: race.id.clone(),
            level,
            experience,
            stats,
            resistances: race.resistances,
            hp: AttributePair16::new(u16::try_from(hp).unwrap_or(u16::MAX)),
            sp: AttributePair16::new(sp),
            inventory: Inventory::default(),
            equipment: Equipment::default(),
            known_spells: BTreeSet::new(),
            skill_ranks: BTreeMap::new(),
            alignment: Alignment::default(),
            feats: BTreeSet::new(),
            extra_classes: Vec::new(),
            feat_bonuses: FeatBonuses::default(),
        }
    }

    /// Whether the character holds any level in `class`.
    #[must_use]
    pub fn has_class(&self, class: &ContentId) -> bool {
        self.class_id == *class || self.extra_classes.iter().any(|c| c.class_id == *class)
    }

    /// Whether hit points remain.
    #[must_use]
    pub const fn is_alive(&self) -> bool {
        self.hp.current > 0
    }

    /// Trained rank in `skill_id`.
    #[must_use]
    pub fn trained_rank(&self, skill_id: &ContentId) -> u16 {
        self.skill_ranks.get(skill_id).copied().unwrap_or(0)
    }

    /// Restores hit points, spell points, and temporary modifiers, as a full
    /// rest does. The dead are not revived.
    pub fn rest(&mut self) {
        if !self.is_alive() {
            return;
        }
        self.hp.reset();
        self.sp.reset();
        for attribute in [
            &mut self.stats.might,
            &mut self.stats.intellect,
            &mut self.stats.personality,
            &mut self.stats.endurance,
            &mut self.stats.speed,
            &mut self.stats.accuracy,
            &mut self.stats.luck,
        ] {
            attribute.reset();
        }
    }
}
