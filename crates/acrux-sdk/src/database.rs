// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign content database loader for RON manifests, models, and area definitions.

use acrux_domain::areas::{AreaDefinition, AreaError, AreaGenerator};
use acrux_domain::audio::{AudioManifest, AudioManifestError};
use acrux_domain::campaign::{CampaignConfigError, CampaignMetadata, GameConfig};
use acrux_domain::models::{ModelDatabase, ModelDatabaseError};
use acrux_domain::party::{PartyDefinition, PartyError};
use acrux_domain::path_security::{PathSecurityError, validate_campaign_relative_path};
use acrux_domain::rules::{RulesContent, RulesContentError};
use acrux_domain::stronghold::{StrongholdDefinition, StrongholdError};
use acrux_domain::types::ContentId;
use acrux_script::{ScriptError, ScriptLibrary};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors returned while loading a campaign into a [`ContentDatabase`].
#[derive(Error, Debug)]
pub enum DatabaseError {
    /// Failed to load `campaign.ron`.
    #[error("Failed to load campaign metadata: {0}")]
    CampaignMetadata(#[source] Box<CampaignConfigError>),
    /// Failed to load `config.ron`.
    #[error("Failed to load campaign config: {0}")]
    GameConfig(#[source] Box<CampaignConfigError>),
    /// Failed to load `data/models.ron`.
    #[error("Failed to load model database: {0}")]
    Models(#[source] Box<ModelDatabaseError>),
    /// Failed to load `data/characters.ron`.
    #[error("Failed to load data/characters.ron: {0}")]
    Party(#[source] Box<PartyError>),
    /// Failed to load `data/audio.ron`.
    #[error("Failed to load data/audio.ron: {0}")]
    Audio(#[source] Box<AudioManifestError>),
    /// Failed to load a rules database from `data/`.
    #[error("Failed to load rules content: {0}")]
    Rules(#[source] Box<RulesContentError>),
    /// The `stronghold` path in `campaign.ron` leaves the campaign directory.
    #[error("Unsafe stronghold path '{path}' in campaign.ron: {source}")]
    UnsafeStrongholdPath {
        /// Offending path string.
        path: String,
        /// Path security failure.
        source: PathSecurityError,
    },
    /// The stronghold file named by `campaign.ron` is missing or invalid.
    #[error("Failed to load stronghold file '{path}': {source}")]
    Stronghold {
        /// Campaign-relative path.
        path: String,
        /// Underlying stronghold load error.
        source: Box<StrongholdError>,
    },
    /// Failed to read the `scripts/` directory.
    #[error("Failed to load scripts: {0}")]
    Scripts(#[source] Box<ScriptError>),
    /// Failed to enumerate `data/areas/`.
    #[error("Failed to read areas directory '{path}': {source}")]
    AreasDirIo {
        /// Path to the areas directory.
        path: String,
        /// Underlying filesystem error.
        source: std::io::Error,
    },
    /// Failed to load or parse a single area RON file.
    #[error("Failed to load area file '{path}': {source}")]
    AreaLoad {
        /// Path to the area RON file.
        path: String,
        /// Underlying area load error.
        source: Box<AreaError>,
    },
    /// Two area RON files declared the same [`ContentId`].
    #[error("Duplicate area id '{area_id}' found in '{path}'")]
    DuplicateAreaId {
        /// Duplicate area identifier.
        area_id: ContentId,
        /// File path where the duplicate was encountered.
        path: String,
    },
}

/// Complete in-memory campaign content database loaded from a campaign root directory.
#[derive(Debug, Clone)]
pub struct ContentDatabase {
    /// Root filesystem directory of the loaded campaign.
    pub campaign_root: PathBuf,
    /// Top-level campaign metadata loaded from `campaign.ron`.
    pub metadata: CampaignMetadata,
    /// Runtime campaign configuration loaded from `config.ron` (or defaults).
    pub config: GameConfig,
    /// Authoritative `.glb` model manifest loaded from `data/models.ron`.
    pub models: ModelDatabase,
    /// All area definitions loaded from `data/areas/*.ron`, keyed by [`ContentId`].
    pub areas: BTreeMap<ContentId, AreaDefinition>,
    /// Starting party from `data/characters.ron`, if the campaign declares one.
    pub party: Option<PartyDefinition>,
    /// Audio clips from `data/audio.ron` (empty when absent).
    pub audio: AudioManifest,
    /// Rules databases from `data/` (classes, items, spells, monsters, quests, ...).
    pub rules: RulesContent,
    /// Compiled Rhai scripts from `scripts/*.rhai` (empty when absent). Scripts
    /// that fail to compile are kept in [`ScriptLibrary::failures`].
    pub scripts: ScriptLibrary,
}

impl ContentDatabase {
    /// Loads a campaign directory into a [`ContentDatabase`].
    ///
    /// Reads `campaign.ron`, `config.ron` (falling back to [`GameConfig::default()`] when
    /// absent), `data/models.ron`, the optional `data/characters.ron` and
    /// `data/audio.ron`, every `*.rhai` script in `scripts/`, and every `*.ron` file in
    /// `data/areas/` sorted deterministically by filename.
    ///
    /// A `stronghold` path in `campaign.ron` replaces `data/stronghold.ron`; it
    /// must be a safe campaign-relative path to an existing file. When the
    /// stronghold's hub area is outdoor, each building slot's flattened terrain
    /// pad is appended to that area's stamps, so the client, the NavMesh bake,
    /// and the validator all see the same ground.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if any required manifest is missing, unreadable, fails
    /// RON deserialization, or declares duplicate IDs.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use acrux_sdk::database::ContentDatabase;
    ///
    /// fn main() -> Result<(), Box<dyn std::error::Error>> {
    ///     let db = ContentDatabase::load_campaign(Path::new("data/test_campaign"))?;
    ///     assert_eq!(db.metadata.id.as_str(), "test_campaign");
    ///     Ok(())
    /// }
    /// ```
    pub fn load_campaign(campaign_dir: &Path) -> Result<Self, DatabaseError> {
        let campaign_path = campaign_dir.join("campaign.ron");
        let metadata = CampaignMetadata::load_from_file(&campaign_path)
            .map_err(|e| DatabaseError::CampaignMetadata(Box::new(e)))?;

        let config_path = campaign_dir.join("config.ron");
        let mut config = if config_path.exists() {
            GameConfig::load_from_file(&config_path)
                .map_err(|e| DatabaseError::GameConfig(Box::new(e)))?
        } else {
            GameConfig::default()
        };
        // The key map belongs to the campaign metadata, not `config.ron`.
        config.controls.keys = metadata.key_map.clone();

        let models_path = campaign_dir.join("data").join("models.ron");
        let models = ModelDatabase::load_from_file(&models_path)
            .map_err(|e| DatabaseError::Models(Box::new(e)))?;

        // A campaign from before the rename still has `party.ron`; it is read
        // as if it were `characters.ron`.
        let party_path = ["characters.ron", "party.ron"]
            .into_iter()
            .map(|name| campaign_dir.join("data").join(name))
            .find(|path| path.exists())
            .unwrap_or_else(|| campaign_dir.join("data").join("characters.ron"));
        let party = if party_path.exists() {
            let mut def = PartyDefinition::load_from_file(&party_path)
                .map_err(|e| DatabaseError::Party(Box::new(e)))?;
            def.load_lore(campaign_dir)
                .map_err(|e| DatabaseError::Party(Box::new(e)))?;
            Some(def)
        } else {
            None
        };

        let audio_path = campaign_dir.join("data").join("audio.ron");
        let audio = if audio_path.exists() {
            AudioManifest::load_from_file(&audio_path)
                .map_err(|e| DatabaseError::Audio(Box::new(e)))?
        } else {
            AudioManifest::default()
        };

        let mut rules = RulesContent::load_from_dir(&campaign_dir.join("data"))
            .map_err(|e| DatabaseError::Rules(Box::new(e)))?;
        // The stat and leveling rules belong to the campaign metadata.
        rules.levels.system = metadata.rules.clone();
        if let Some(path) = &metadata.stronghold {
            rules.stronghold = Some(load_stronghold(campaign_dir, path)?);
        }

        let scripts = ScriptLibrary::load_dir(&campaign_dir.join("scripts"))
            .map_err(|e| DatabaseError::Scripts(Box::new(e)))?;

        let mut areas = load_areas_dir(&campaign_dir.join("data").join("areas"))?;
        if let Some(stronghold) = &rules.stronghold {
            flatten_building_pads(stronghold, &mut areas);
        }

        Ok(Self {
            campaign_root: campaign_dir.to_path_buf(),
            metadata,
            config,
            models,
            areas,
            party,
            audio,
            rules,
            scripts,
        })
    }

    /// Retrieves an [`AreaDefinition`] by [`ContentId`].
    #[must_use]
    pub fn area(&self, id: &ContentId) -> Option<&AreaDefinition> {
        self.areas.get(id)
    }

    /// Returns the campaign's configured starting [`AreaDefinition`], if present.
    #[must_use]
    pub fn starting_area(&self) -> Option<&AreaDefinition> {
        self.areas.get(&self.metadata.starting_area)
    }
}

fn load_stronghold(campaign_dir: &Path, path: &str) -> Result<StrongholdDefinition, DatabaseError> {
    let resolved = validate_campaign_relative_path(campaign_dir, path).map_err(|source| {
        DatabaseError::UnsafeStrongholdPath {
            path: path.to_string(),
            source,
        }
    })?;
    StrongholdDefinition::load_from_file(&resolved).map_err(|source| DatabaseError::Stronghold {
        path: path.to_string(),
        source: Box::new(source),
    })
}

/// Appends every building pad to the hub area's outdoor stamps. Dungeon hubs
/// have no terrain to flatten; the validator warns about them.
fn flatten_building_pads(
    stronghold: &StrongholdDefinition,
    areas: &mut BTreeMap<ContentId, AreaDefinition>,
) {
    if let Some(area) = areas.get_mut(&stronghold.hub_area)
        && let AreaGenerator::Outdoor(config) = &mut area.generator
    {
        config.stamps.extend(
            stronghold
                .building_slots
                .iter()
                .map(|slot| slot.pad_stamp()),
        );
    }
}

fn load_areas_dir(areas_dir: &Path) -> Result<BTreeMap<ContentId, AreaDefinition>, DatabaseError> {
    let mut areas = BTreeMap::new();
    if !areas_dir.exists() {
        return Ok(areas);
    }

    let entries = std::fs::read_dir(areas_dir).map_err(|source| DatabaseError::AreasDirIo {
        path: areas_dir.display().to_string(),
        source,
    })?;

    let mut ron_paths: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|source| DatabaseError::AreasDirIo {
            path: areas_dir.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("ron") {
            ron_paths.push(path);
        }
    }

    ron_paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    for path in ron_paths {
        let area =
            AreaDefinition::load_from_file(&path).map_err(|source| DatabaseError::AreaLoad {
                path: path.display().to_string(),
                source: Box::new(source),
            })?;
        if areas.contains_key(&area.id) {
            return Err(DatabaseError::DuplicateAreaId {
                area_id: area.id,
                path: path.display().to_string(),
            });
        }
        areas.insert(area.id.clone(), area);
    }

    Ok(areas)
}
