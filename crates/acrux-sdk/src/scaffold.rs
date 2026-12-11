// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! New campaign templates: a small outdoor area, a two-member party, a
//! wandering villager, and placeholder `.glb` models that validate and play.

use crate::glb_builder::{build_rigged_avatar_glb, build_static_mesh_glb};
use acrux_domain::campaign::{CampaignMetadata, GameConfig};
use acrux_domain::types::ContentId;
use ron::ser::PrettyConfig;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Template files copied into a new campaign.
const FILES: [(&str, &str); 11] = [
    ("data/classes.ron", include_str!("../templates/classes.ron")),
    ("data/races.ron", include_str!("../templates/races.ron")),
    (
        "data/proficiencies.ron",
        include_str!("../templates/proficiencies.ron"),
    ),
    ("data/skills.ron", include_str!("../templates/skills.ron")),
    ("data/levels.ron", include_str!("../templates/levels.ron")),
    ("data/items.ron", include_str!("../templates/items.ron")),
    (
        "data/conditions.ron",
        include_str!("../templates/conditions.ron"),
    ),
    (
        "data/monsters.ron",
        include_str!("../templates/monsters.ron"),
    ),
    ("data/quests.ron", include_str!("../templates/quests.ron")),
    (
        "data/characters.ron",
        include_str!("../templates/characters.ron"),
    ),
    ("data/models.ron", include_str!("../templates/models.ron")),
];

const AREA: &str = include_str!("../templates/area.ron");

/// Errors from creating a campaign.
#[derive(Error, Debug)]
pub enum ScaffoldError {
    /// The campaign id is not a slug.
    #[error("Invalid campaign id: {0}")]
    Id(String),
    /// The target directory already has content.
    #[error("'{0}' already exists and is not empty")]
    NotEmpty(String),
    /// Writing failed.
    #[error("Failed to write '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// A manifest could not be serialized.
    #[error("Failed to serialize a manifest: {0}")]
    Serialize(#[from] ron::Error),
}

/// Identity of a new campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignSpec {
    /// Slug; also used as the package name.
    pub id: String,
    /// Title.
    pub name: String,
    /// Author.
    pub author: String,
}

fn write(root: &Path, relative: &str, bytes: &[u8]) -> Result<PathBuf, ScaffoldError> {
    let path = root.join(relative);
    let io = |source| ScaffoldError::Io {
        path: path.display().to_string(),
        source,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    std::fs::write(&path, bytes).map_err(io)?;
    Ok(path)
}

fn to_ron<T: serde::Serialize>(value: &T) -> Result<String, ScaffoldError> {
    let mut text = ron::ser::to_string_pretty(value, PrettyConfig::new())?;
    text.push('\n');
    Ok(text)
}

/// Creates a playable campaign in `dir`, which must be empty or absent.
/// Returns the files written.
///
/// # Errors
///
/// Returns [`ScaffoldError`] for an invalid id, a non-empty directory, or a
/// write failure.
///
/// # Examples
///
/// ```
/// use acrux_sdk::scaffold::{CampaignSpec, init_campaign};
/// use acrux_sdk::{ContentDatabase, Validator};
///
/// let dir = tempfile::tempdir()?;
/// let spec = CampaignSpec {
///     id: "my_campaign".to_string(),
///     name: "My Campaign".to_string(),
///     author: "Me".to_string(),
/// };
/// init_campaign(dir.path(), &spec)?;
/// let db = ContentDatabase::load_campaign(dir.path())?;
/// assert!(!Validator::has_errors(&Validator::new(&db).validate_all()));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn init_campaign(dir: &Path, spec: &CampaignSpec) -> Result<Vec<PathBuf>, ScaffoldError> {
    let id = ContentId::new(spec.id.clone()).map_err(|e| ScaffoldError::Id(e.to_string()))?;
    let occupied = match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_some(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(source) => {
            return Err(ScaffoldError::Io {
                path: dir.display().to_string(),
                source,
            });
        }
    };
    if occupied {
        return Err(ScaffoldError::NotEmpty(dir.display().to_string()));
    }

    let area_id = ContentId::new("start").map_err(|e| ScaffoldError::Id(e.to_string()))?;
    let metadata = CampaignMetadata {
        id,
        name: spec.name.clone(),
        version: "0.1.0".to_string(),
        author: spec.author.clone(),
        description: "A new Acrux campaign.".to_string(),
        starting_area: area_id,
        stronghold: None,
        key_map: acrux_domain::config::KeyMap::default(),
        rules: acrux_domain::system_rules::SystemRules::default(),
    };

    let mut written = vec![
        write(dir, "campaign.ron", to_ron(&metadata)?.as_bytes())?,
        write(
            dir,
            "config.ron",
            to_ron(&GameConfig::default())?.as_bytes(),
        )?,
        write(dir, "data/areas/start.ron", AREA.as_bytes())?,
    ];
    for (relative, text) in FILES {
        written.push(write(dir, relative, text.as_bytes())?);
    }
    for (name, color) in [
        ("hero", [0.24, 0.34, 0.54, 1.0]),
        ("villager", [0.55, 0.42, 0.25, 1.0]),
    ] {
        let relative = format!("assets/models/{name}.glb");
        written.push(write(
            dir,
            &relative,
            &build_rigged_avatar_glb(name, color),
        )?);
    }
    let boulder = build_static_mesh_glb(
        "boulder",
        [0.8, 0.6, 0.8],
        [0.45, 0.45, 0.42, 1.0],
        0.9,
        0.0,
    );
    written.push(write(dir, "assets/models/boulder.glb", &boulder)?);
    let scripts = dir.join("scripts");
    std::fs::create_dir_all(&scripts).map_err(|source| ScaffoldError::Io {
        path: scripts.display().to_string(),
        source,
    })?;
    Ok(written)
}
