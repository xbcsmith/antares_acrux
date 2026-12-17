// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The authored rules content of a campaign, loaded from its `data/` directory.

use crate::classes::ClassDatabase;
use crate::combat::monster::MonsterDatabase;
use crate::conditions::ConditionDatabase;
use crate::dialogue::DialogueDatabase;
use crate::feats::FeatDatabase;
use crate::items::database::ItemDatabase;
use crate::levels::LevelDatabase;
use crate::magic::SpellDatabase;
use crate::npc::{NpcDatabase, StockTemplateDatabase};
use crate::proficiency::ProficiencyDatabase;
use crate::quest::QuestDatabase;
use crate::races::RaceDatabase;
use crate::skills::SkillDatabase;
use std::path::Path;
use thiserror::Error;

/// Error loading one of the rules databases.
#[derive(Error, Debug)]
#[error("Failed to load '{file}': {message}")]
pub struct RulesContentError {
    /// File name within the data directory.
    pub file: String,
    /// Underlying error text.
    pub message: String,
}

/// Every rules database a campaign can define. A file that is absent yields an
/// empty database, so campaigns only author what they use.
#[derive(Debug, Clone, Default)]
pub struct RulesContent {
    /// `classes.ron`.
    pub classes: ClassDatabase,
    /// `races.ron`.
    pub races: RaceDatabase,
    /// `proficiencies.ron`.
    pub proficiencies: ProficiencyDatabase,
    /// `skills.ron`.
    pub skills: SkillDatabase,
    /// `levels.ron`.
    pub levels: LevelDatabase,
    /// `items.ron`.
    pub items: ItemDatabase,
    /// `spells.ron`.
    pub spells: SpellDatabase,
    /// `conditions.ron`.
    pub conditions: ConditionDatabase,
    /// `monsters.ron`.
    pub monsters: MonsterDatabase,
    /// `npcs.ron`.
    pub npcs: NpcDatabase,
    /// `npc_stock_templates.ron`.
    pub stock_templates: StockTemplateDatabase,
    /// `quests.ron`.
    pub quests: QuestDatabase,
    /// `dialogues.ron`.
    pub dialogues: DialogueDatabase,
    /// `companions.ron`.
    pub companions: crate::companion::CompanionDatabase,
    /// `banter.ron`.
    pub banter: crate::banter::BanterDatabase,
    /// `feats.ron`.
    pub feats: FeatDatabase,
    /// `stronghold.ron`; `None` when the campaign has no stronghold.
    pub stronghold: Option<crate::stronghold::StrongholdDefinition>,
}

fn load_optional<T: Default>(
    dir: &Path,
    file: &str,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<T, RulesContentError> {
    let path = dir.join(file);
    if !path.is_file() {
        return Ok(T::default());
    }
    let wrap = |message: String| RulesContentError {
        file: file.to_string(),
        message,
    };
    let text = std::fs::read_to_string(&path).map_err(|e| wrap(e.to_string()))?;
    parse(&text).map_err(wrap)
}

impl RulesContent {
    /// Loads every database present in `data_dir` (a campaign's `data/`).
    ///
    /// # Errors
    ///
    /// Returns [`RulesContentError`] naming the first file that cannot be read
    /// or parsed.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::rules::RulesContent;
    ///
    /// let dir = std::env::temp_dir().join("acrux_no_rules_here");
    /// let rules = RulesContent::load_from_dir(&dir).expect("absent files are empty");
    /// assert!(rules.items.is_empty());
    /// ```
    pub fn load_from_dir(data_dir: &Path) -> Result<Self, RulesContentError> {
        let e = |e: &dyn std::fmt::Display| e.to_string();
        Ok(Self {
            classes: load_optional(data_dir, "classes.ron", |t| {
                ClassDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            races: load_optional(data_dir, "races.ron", |t| {
                RaceDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            proficiencies: load_optional(data_dir, "proficiencies.ron", |t| {
                ProficiencyDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            skills: load_optional(data_dir, "skills.ron", |t| {
                SkillDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            levels: load_optional(data_dir, "levels.ron", |t| {
                LevelDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            items: load_optional(data_dir, "items.ron", |t| {
                ItemDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            spells: load_optional(data_dir, "spells.ron", |t| {
                SpellDatabase::from_ron_str(t).map_err(|x| e(&x))
            })?,
            conditions: load_optional(data_dir, "conditions.ron", |t| {
                ConditionDatabase::from_ron_str(t).map_err(|x| e(&x))
            })?,
            monsters: load_optional(data_dir, "monsters.ron", |t| {
                MonsterDatabase::from_ron_str(t).map_err(|x| e(&x))
            })?,
            npcs: load_optional(data_dir, "npcs.ron", |t| {
                NpcDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            stock_templates: load_optional(data_dir, "npc_stock_templates.ron", |t| {
                StockTemplateDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            quests: load_optional(data_dir, "quests.ron", |t| {
                QuestDatabase::from_ron_str(t).map_err(|x| e(&x))
            })?,
            dialogues: load_optional(data_dir, "dialogues.ron", |t| {
                DialogueDatabase::from_ron_str(t).map_err(|x| e(&x))
            })?,
            companions: load_optional(data_dir, "companions.ron", |t| {
                crate::companion::CompanionDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            banter: load_optional(data_dir, "banter.ron", |t| {
                crate::banter::BanterDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            feats: load_optional(data_dir, "feats.ron", |t| {
                FeatDatabase::from_ron(t).map_err(|x| e(&x))
            })?,
            stronghold: load_optional(data_dir, "stronghold.ron", |t| {
                crate::stronghold::StrongholdDefinition::from_ron(t)
                    .map(Some)
                    .map_err(|x| e(&x))
            })?,
        })
    }
}
