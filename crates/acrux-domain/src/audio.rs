// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Logical-ID audio manifest (`data/audio.ron`).

use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use thiserror::Error;

/// Mixer bus a clip plays on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioBus {
    /// Background music.
    Music,
    /// Environmental loops.
    Ambient,
    /// Gameplay sound effects.
    Sfx,
    /// Interface sounds.
    Ui,
}

fn default_volume() -> f32 {
    1.0
}

/// One playable clip addressed by its logical identifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioClipDef {
    /// Logical identifier used by gameplay code and area files.
    pub id: ContentId,
    /// Campaign-relative audio file path (`.wav` or `.ogg`).
    pub path: String,
    /// Mixer bus.
    pub bus: AudioBus,
    /// Per-clip volume in `[0.0, 1.0]`.
    #[serde(default = "default_volume")]
    pub volume: f32,
    /// Whether the clip repeats until replaced.
    #[serde(default)]
    pub looping: bool,
}

/// All clips declared by a campaign.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioManifest {
    /// Declared clips.
    #[serde(default)]
    pub clips: Vec<AudioClipDef>,
}

/// Errors produced when loading an [`AudioManifest`].
#[derive(Error, Debug)]
pub enum AudioManifestError {
    /// Failed to read the manifest.
    #[error("Failed to read audio manifest '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse the manifest.
    #[error("Failed to parse audio manifest RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two clips share an identifier.
    #[error("Duplicate audio clip id '{0}'")]
    DuplicateClip(ContentId),
}

impl AudioManifest {
    /// Returns the clip registered under `id`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::audio::AudioManifest;
    /// use acrux_domain::types::ContentId;
    ///
    /// let manifest = AudioManifest::load_from_str(
    ///     r#"(clips: [(id: "click", path: "click.wav", bus: Ui)])"#,
    /// )
    /// .expect("valid manifest");
    /// let click = ContentId::new("click").expect("valid slug");
    /// assert_eq!(manifest.get(&click).map(|c| c.path.as_str()), Some("click.wav"));
    /// let other = ContentId::new("thud").expect("valid slug");
    /// assert!(manifest.get(&other).is_none());
    /// ```
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&AudioClipDef> {
        self.clips.iter().find(|c| &c.id == id)
    }

    /// Parses a manifest from RON and rejects duplicate identifiers.
    ///
    /// # Errors
    ///
    /// Returns [`AudioManifestError`] on parse failure or duplicate IDs.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::audio::AudioManifest;
    ///
    /// let manifest = AudioManifest::load_from_str(
    ///     r#"(clips: [(id: "click", path: "assets/audio/click.wav", bus: Ui)])"#,
    /// )
    /// .expect("valid manifest");
    /// assert_eq!(manifest.clips.len(), 1);
    /// ```
    pub fn load_from_str(contents: &str) -> Result<Self, AudioManifestError> {
        let manifest: Self = ron::from_str(contents)?;
        let mut seen = BTreeSet::new();
        for clip in &manifest.clips {
            if !seen.insert(&clip.id) {
                return Err(AudioManifestError::DuplicateClip(clip.id.clone()));
            }
        }
        Ok(manifest)
    }

    /// Loads a manifest from disk.
    ///
    /// # Errors
    ///
    /// Returns [`AudioManifestError`] on I/O, parse, or duplicate-ID failure.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::audio::{AudioManifest, AudioManifestError};
    ///
    /// let missing = std::env::temp_dir().join("acrux_no_such_dir/audio.ron");
    /// let result = AudioManifest::load_from_file(&missing);
    /// assert!(matches!(result, Err(AudioManifestError::Io { .. })));
    /// ```
    pub fn load_from_file(path: &Path) -> Result<Self, AudioManifestError> {
        let text = std::fs::read_to_string(path).map_err(|source| AudioManifestError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::load_from_str(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_manifest_lookup_and_duplicate_rejection() {
        let ok = AudioManifest::load_from_str(
            r#"(clips: [(id: "a", path: "a.wav", bus: Sfx, looping: true)])"#,
        );
        let Ok(manifest) = ok else {
            panic!("valid manifest");
        };
        let Ok(id) = ContentId::new("a") else {
            panic!("valid id");
        };
        assert!(manifest.get(&id).is_some_and(|c| c.looping));

        let dup = AudioManifest::load_from_str(
            r#"(clips: [(id: "a", path: "a.wav", bus: Sfx), (id: "a", path: "b.wav", bus: Ui)])"#,
        );
        assert!(matches!(dup, Err(AudioManifestError::DuplicateClip(_))));
    }
}
