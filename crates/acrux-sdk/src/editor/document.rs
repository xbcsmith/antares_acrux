// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The files a campaign is made of, and their typed RON round trip.
//!
//! Every edit is a [`serde_json::Value`]; text only reaches disk after it has
//! been deserialized into the domain type the client loads, so the builder can
//! never write a file the schema rejects.

use super::schema::{RefKind, Shape, content, rules, story, world};
use acrux_domain::areas::AreaDefinition;
use acrux_domain::audio::AudioManifest;
use acrux_domain::banter::BanterDefinition;
use acrux_domain::campaign::{CampaignMetadata, GameConfig};
use acrux_domain::classes::ClassDefinition;
use acrux_domain::combat::monster::MonsterDefinition;
use acrux_domain::companion::CompanionDefinition;
use acrux_domain::conditions::ConditionDefinition;
use acrux_domain::dialogue::DialogueTree;
use acrux_domain::feats::FeatDefinition;
use acrux_domain::items::types::Item;
use acrux_domain::levels::ClassLevelThresholds;
use acrux_domain::magic::Spell;
use acrux_domain::models::ModelAssetDef;
use acrux_domain::npc::{MerchantStockTemplate, NpcDefinition};
use acrux_domain::party::CharactersFile;
use acrux_domain::proficiency::ProficiencyDefinition;
use acrux_domain::quest::Quest;
use acrux_domain::races::RaceDefinition;
use acrux_domain::skills::SkillDefinition;
use acrux_domain::stronghold::StrongholdDefinition;
use ron::ser::PrettyConfig;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// How a table's records are arranged in its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The file is a RON list of records.
    List,
    /// The file is a struct whose named field is the list of records.
    Wrapped(&'static str),
    /// The file is a single struct.
    Single,
}

/// A fixed campaign file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Table {
    /// `campaign.ron`.
    Metadata,
    /// `config.ron`.
    Config,
    /// `data/audio.ron`.
    Audio,
    /// `data/models.ron`.
    Models,
    /// `data/characters.ron`.
    Party,
    /// `data/items.ron`.
    Items,
    /// `data/spells.ron`.
    Spells,
    /// `data/conditions.ron`.
    Conditions,
    /// `data/monsters.ron`.
    Monsters,
    /// `data/classes.ron`.
    Classes,
    /// `data/levels.ron`.
    Levels,
    /// `data/races.ron`.
    Races,
    /// `data/proficiencies.ron`.
    Proficiencies,
    /// `data/skills.ron`.
    Skills,
    /// `data/quests.ron`.
    Quests,
    /// `data/dialogues.ron`.
    Dialogues,
    /// `data/npcs.ron`.
    Npcs,
    /// `data/npc_stock_templates.ron`.
    StockTemplates,
    /// `data/feats.ron`.
    Feats,
    /// `data/companions.ron`.
    Companions,
    /// `data/banter.ron`.
    Banter,
    /// `data/stronghold.ron`, or the path named by `campaign.ron`.
    Stronghold,
}

fn parse_as<T: DeserializeOwned + Serialize>(text: &str) -> Result<Value, String> {
    let typed: T = ron::from_str(text).map_err(|e| e.to_string())?;
    serde_json::to_value(typed).map_err(|e| e.to_string())
}

fn render_as<T: DeserializeOwned + Serialize>(value: &Value) -> Result<String, String> {
    let typed: T = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    let mut text =
        ron::ser::to_string_pretty(&typed, PrettyConfig::new()).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// Renders a list, naming the first record that does not fit its type.
fn render_list<T: DeserializeOwned + Serialize>(value: &Value) -> Result<String, String> {
    for (index, record) in value.as_array().into_iter().flatten().enumerate() {
        if let Err(err) = serde_json::from_value::<T>(record.clone()) {
            let id = record_id(record).unwrap_or_default();
            return Err(format!("record {} '{id}': {err}", index + 1));
        }
    }
    render_as::<Vec<T>>(value)
}

/// The `id` of a record, if it has one.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::document::record_id;
///
/// assert_eq!(record_id(&serde_json::json!({"id": "goblin"})), Some("goblin"));
/// ```
#[must_use]
pub fn record_id(record: &Value) -> Option<&str> {
    record.get("id").and_then(Value::as_str)
}

/// Parses an area file into its editable form.
///
/// # Errors
///
/// Returns the parser's message.
pub fn parse_area(text: &str) -> Result<Value, String> {
    parse_as::<AreaDefinition>(text)
}

/// Renders an area value as RON.
///
/// # Errors
///
/// Returns why the value is not a valid area.
pub fn render_area(value: &Value) -> Result<String, String> {
    render_as::<AreaDefinition>(value)
}

macro_rules! tables {
    ($($table:ident => $title:literal, $file:literal, $layout:expr, $shape:expr, $refs:expr,
       $parse:ty, $render:ident::<$record:ty>;)*) => {
        impl Table {
            /// Every table, in the order the builder lists them.
            pub const ALL: &'static [Self] = &[$(Self::$table),*];

            /// Tab title.
            #[must_use]
            pub const fn title(self) -> &'static str {
                match self { $(Self::$table => $title),* }
            }

            /// Default campaign-relative path.
            #[must_use]
            pub const fn file(self) -> &'static str {
                match self { $(Self::$table => $file),* }
            }

            /// How records are arranged in the file.
            #[must_use]
            pub const fn layout(self) -> Layout {
                match self { $(Self::$table => $layout),* }
            }

            /// Shape of one record, or of the whole file for single structs.
            #[must_use]
            pub fn shape(self) -> &'static Shape {
                match self { $(Self::$table => $shape),* }
            }

            /// For single-struct files that hold record lists: the shape of the
            /// fields that are not lists. Such tabs show a list beside an editor.
            #[must_use]
            pub fn settings(self) -> Option<&'static Shape> {
                match self {
                    Self::Party => Some(&world::PARTY_SETTINGS),
                    Self::Stronghold => Some(&world::STRONGHOLD_SETTINGS),
                    _ => None,
                }
            }

            /// The reference kind this table's record ids satisfy.
            #[must_use]
            pub const fn defines(self) -> Option<RefKind> {
                match self { $(Self::$table => $refs),* }
            }

            /// Parses file text into the editable value (the record list for
            /// list tables).
            ///
            /// # Errors
            ///
            /// Returns the parser's message.
            pub fn parse(self, text: &str) -> Result<Value, String> {
                let value = match self { $(Self::$table => parse_as::<$parse>(text)?),* };
                match self.layout() {
                    Layout::Wrapped(field) => value
                        .get(field)
                        .cloned()
                        .ok_or_else(|| format!("missing field '{field}'")),
                    Layout::List | Layout::Single => Ok(value),
                }
            }

            /// Renders the editable value as the file's RON text.
            ///
            /// # Errors
            ///
            /// Returns why the value does not fit the file's schema.
            pub fn render(self, value: &Value) -> Result<String, String> {
                let wrapped;
                let value = match self.layout() {
                    Layout::Wrapped(field) => {
                        wrapped = serde_json::json!({ field: value });
                        &wrapped
                    }
                    Layout::List | Layout::Single => value,
                };
                match self { $(Self::$table => $render::<$record>(value)),* }
            }
        }
    };
}

tables! {
    Metadata => "Metadata", "campaign.ron", Layout::Single, &world::METADATA, None,
        CampaignMetadata, render_as::<CampaignMetadata>;
    Config => "Config", "config.ron", Layout::Single, &world::CONFIG, None,
        GameConfig, render_as::<GameConfig>;
    Audio => "Audio", "data/audio.ron", Layout::Wrapped("clips"), &world::AUDIO_RECORD,
        Some(RefKind::Audio), AudioManifest, render_as::<AudioManifest>;
    Models => "Models", "data/models.ron", Layout::List, &world::MODEL_RECORD,
        Some(RefKind::Model), Vec<ModelAssetDef>, render_list::<ModelAssetDef>;
    Party => "Characters", "data/characters.ron", Layout::Single, &world::PARTY, None,
        CharactersFile, render_as::<CharactersFile>;
    Items => "Items", "data/items.ron", Layout::List, &content::ITEM_RECORD,
        Some(RefKind::Item), Vec<Item>, render_list::<Item>;
    Spells => "Spells", "data/spells.ron", Layout::List, &content::SPELL_RECORD,
        Some(RefKind::Spell), Vec<Spell>, render_list::<Spell>;
    Conditions => "Conditions", "data/conditions.ron", Layout::List, &content::CONDITION_RECORD,
        Some(RefKind::Condition), Vec<ConditionDefinition>, render_list::<ConditionDefinition>;
    Monsters => "Monsters", "data/monsters.ron", Layout::List, &content::MONSTER_RECORD,
        Some(RefKind::Monster), Vec<MonsterDefinition>, render_list::<MonsterDefinition>;
    Classes => "Classes", "data/classes.ron", Layout::List, &rules::CLASS_RECORD,
        Some(RefKind::Class), Vec<ClassDefinition>, render_list::<ClassDefinition>;
    Levels => "Levels", "data/levels.ron", Layout::List, &rules::LEVEL_RECORD, None,
        Vec<ClassLevelThresholds>, render_list::<ClassLevelThresholds>;
    Races => "Races", "data/races.ron", Layout::List, &rules::RACE_RECORD,
        Some(RefKind::Race), Vec<RaceDefinition>, render_list::<RaceDefinition>;
    Proficiencies => "Proficiencies", "data/proficiencies.ron", Layout::List,
        &rules::PROFICIENCY_RECORD, Some(RefKind::Proficiency), Vec<ProficiencyDefinition>,
        render_list::<ProficiencyDefinition>;
    Skills => "Skills", "data/skills.ron", Layout::List, &rules::SKILL_RECORD,
        Some(RefKind::Skill), Vec<SkillDefinition>, render_list::<SkillDefinition>;
    Quests => "Quests", "data/quests.ron", Layout::List, &story::QUEST_RECORD,
        Some(RefKind::Quest), Vec<Quest>, render_list::<Quest>;
    Dialogues => "Dialogues", "data/dialogues.ron", Layout::List, &story::DIALOGUE_RECORD,
        Some(RefKind::Dialogue), Vec<DialogueTree>, render_list::<DialogueTree>;
    Npcs => "NPCs", "data/npcs.ron", Layout::List, &story::NPC_RECORD, Some(RefKind::Npc),
        Vec<NpcDefinition>, render_list::<NpcDefinition>;
    StockTemplates => "Stock Templates", "data/npc_stock_templates.ron", Layout::List,
        &story::STOCK_RECORD, Some(RefKind::StockTemplate), Vec<MerchantStockTemplate>,
        render_list::<MerchantStockTemplate>;
    Feats => "Feats", "data/feats.ron", Layout::List, &rules::FEAT_RECORD, Some(RefKind::Feat),
        Vec<FeatDefinition>, render_list::<FeatDefinition>;
    Companions => "Companions", "data/companions.ron", Layout::List, &story::COMPANION_RECORD,
        Some(RefKind::Companion), Vec<CompanionDefinition>, render_list::<CompanionDefinition>;
    Banter => "Banter", "data/banter.ron", Layout::List, &story::BANTER_RECORD, None,
        Vec<BanterDefinition>, render_list::<BanterDefinition>;
    Stronghold => "Stronghold", "data/stronghold.ron", Layout::Single, &world::STRONGHOLD, None,
        StrongholdDefinition, render_as::<StrongholdDefinition>;
}

/// One editable file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocKey {
    /// A fixed campaign file.
    Table(Table),
    /// `data/areas/<stem>.ron`.
    Area(String),
    /// `scripts/<stem>.rhai`; the value is the source text.
    Script(String),
}
