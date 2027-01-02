// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign metadata (`campaign.ron`) and runtime configuration (`config.ron`).

use crate::config::{AudioConfig, AutomapConfig, CameraConfig, ControlsConfig, KeyMap};
use crate::system_rules::SystemRules;
use crate::types::{ContentId, DisplayUnit};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Top-level campaign manifest loaded from `campaign.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignMetadata {
    /// Unique slug identifier for the campaign.
    pub id: ContentId,
    /// Human-readable campaign title.
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Campaign author name.
    pub author: String,
    /// Short campaign description.
    pub description: String,
    /// Default starting area ID when launching this campaign.
    pub starting_area: ContentId,
    /// Campaign-relative stronghold file, when it is not the default
    /// `data/stronghold.ron`.
    #[serde(default)]
    pub stronghold: Option<String>,
    /// The campaign's key map. Players start from it, and changes they make in
    /// game are kept in the save game, not here.
    #[serde(default)]
    pub key_map: KeyMap,
    /// Stat limits, the modifier formula, and leveling rules.
    #[serde(default)]
    pub rules: SystemRules,
}

/// Per-campaign runtime configuration loaded from `config.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameConfig {
    /// Preferred distance unit in UI overlays (`Meters` or `Feet`).
    #[serde(default)]
    pub display_unit: DisplayUnit,
    /// Default chunk streaming radius override (`1` = `3x3`, `2` = `5x5`).
    #[serde(default = "default_stream_radius")]
    pub terrain_stream_radius: u32,
    /// Enables GPU-instanced grass when supported by the area.
    #[serde(default = "default_true")]
    pub enable_grass_instancing: bool,
    /// Initial in-game hour (`0..24`) when loading an area.
    #[serde(default = "default_start_hour")]
    pub initial_hour: u8,
    /// Third-Person and Isometric camera settings.
    #[serde(default)]
    pub camera: CameraConfig,
    /// Key bindings, interaction radius, and movement speeds.
    #[serde(default)]
    pub controls: ControlsConfig,
    /// Mixer volumes.
    #[serde(default)]
    pub audio: AudioConfig,
    /// Fog-of-war and automap settings.
    #[serde(default)]
    pub automap: AutomapConfig,
    /// When `true`, what slain monsters carried stays on their bodies to be
    /// searched. When `false` it goes to the party as the fight is won.
    #[serde(default)]
    pub search_bodies: bool,
}

fn default_stream_radius() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_start_hour() -> u8 {
    10
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            display_unit: DisplayUnit::Meters,
            terrain_stream_radius: 1,
            enable_grass_instancing: true,
            initial_hour: 10,
            camera: CameraConfig::default(),
            controls: ControlsConfig::default(),
            audio: AudioConfig::default(),
            automap: AutomapConfig::default(),
            search_bodies: false,
        }
    }
}

/// Errors produced when loading campaign manifests or configurations.
#[derive(Error, Debug)]
pub enum CampaignConfigError {
    /// Failed to read file from disk.
    #[error("Failed to read '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse RON syntax.
    #[error("Failed to parse RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
}

impl CampaignMetadata {
    /// Loads [`CampaignMetadata`] from `campaign.ron`.
    ///
    /// # Errors
    ///
    /// Returns [`CampaignConfigError`] on I/O or RON parse errors.
    pub fn load_from_file(path: &Path) -> Result<Self, CampaignConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| CampaignConfigError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Ok(ron::from_str(&text)?)
    }
}

impl GameConfig {
    /// Loads [`GameConfig`] from `config.ron`.
    ///
    /// # Errors
    ///
    /// Returns [`CampaignConfigError`] on I/O or RON parse errors.
    pub fn load_from_file(path: &Path) -> Result<Self, CampaignConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| CampaignConfigError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Ok(ron::from_str(&text)?)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests parse literals; a failure is the assertion.
mod key_map_tests {
    use super::*;
    use crate::config::InputKey;

    #[test]
    fn test_metadata_key_map_defaults_and_overrides() {
        let base = r#"(id: "c", name: "C", version: "1", author: "a", description: "d", starting_area: "s""#;
        let plain: CampaignMetadata = ron::from_str(&format!("{base})")).expect("metadata");
        assert_eq!(plain.key_map, KeyMap::default());
        let custom: CampaignMetadata =
            ron::from_str(&format!("{base}, key_map: (rotate_left: Z))")).expect("metadata");
        assert_eq!(custom.key_map.rotate_left, InputKey::Z);
        assert_eq!(custom.key_map.rotate_right, InputKey::E);
    }

    #[test]
    fn test_controls_config_ignores_keys_in_config_ron() {
        let config: ControlsConfig =
            ron::from_str("(rotate_left: Z, walk_speed_mps: 3.0)").expect("controls");
        assert_eq!(config.keys, KeyMap::default());
        assert_eq!(config.walk_speed_mps, 3.0);
    }
}
