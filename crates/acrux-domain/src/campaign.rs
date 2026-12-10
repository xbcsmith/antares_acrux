// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign metadata (`campaign.ron`) and runtime configuration (`config.ron`).

use crate::config::{AudioConfig, CameraConfig, ControlsConfig};
use crate::types::{ContentId, DisplayUnit};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Top-level campaign manifest loaded from `campaign.ron`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
