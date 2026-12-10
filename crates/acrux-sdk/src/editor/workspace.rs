// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Editor workspace settings: `sdk_config.yaml`, overridden by `ACRUX_SDK_*`
//! environment variables, overridden by command-line flags.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Default settings file name.
pub const CONFIG_FILE: &str = "sdk_config.yaml";

/// Environment variable naming the settings file.
pub const ENV_CONFIG: &str = "ACRUX_SDK_CONFIG";

/// Errors reading the settings.
#[derive(Error, Debug)]
pub enum WorkspaceError {
    /// The file could not be read.
    #[error("Failed to read '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The YAML does not match the schema.
    #[error("Invalid settings in '{path}': {message}")]
    Parse {
        /// File path.
        path: String,
        /// Parser message.
        message: String,
    },
    /// A value is out of range or not a number.
    #[error("Invalid value for {name}: {value}")]
    Value {
        /// Setting or variable name.
        name: &'static str,
        /// What was given.
        value: String,
    },
}

/// Settings as written in `sdk_config.yaml`; every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Overrides {
    /// Campaign to open at startup.
    pub campaign: Option<PathBuf>,
    /// `acrux-client` binary used for playtesting.
    pub client_path: Option<PathBuf>,
    /// Terrain preview radius in chunks (`0` = 1x1, `1` = 3x3, `2` = 5x5).
    pub preview_radius_chunks: Option<u32>,
    /// Interface zoom factor.
    pub ui_scale: Option<f32>,
}

/// The effective settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    /// Campaign to open at startup.
    pub campaign: Option<PathBuf>,
    /// `acrux-client` binary used for playtesting.
    pub client_path: Option<PathBuf>,
    /// Terrain preview radius in chunks.
    pub preview_radius_chunks: u32,
    /// Interface zoom factor.
    pub ui_scale: f32,
}

/// Largest preview radius: 5x5 chunks.
pub const MAX_PREVIEW_RADIUS: u32 = 2;

fn number<T: std::str::FromStr>(
    env: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Option<T>, WorkspaceError> {
    env(name)
        .map(|value| {
            value
                .parse()
                .map_err(|_| WorkspaceError::Value { name, value })
        })
        .transpose()
}

fn from_env(env: &impl Fn(&str) -> Option<String>) -> Result<Overrides, WorkspaceError> {
    Ok(Overrides {
        campaign: env("ACRUX_SDK_CAMPAIGN").map(PathBuf::from),
        client_path: env("ACRUX_SDK_CLIENT").map(PathBuf::from),
        preview_radius_chunks: number(env, "ACRUX_SDK_PREVIEW_RADIUS")?,
        ui_scale: number(env, "ACRUX_SDK_UI_SCALE")?,
    })
}

fn load_file(path: &Path, required: bool) -> Result<Overrides, WorkspaceError> {
    let display = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Overrides::default());
        }
        Err(source) => {
            return Err(WorkspaceError::Io {
                path: display,
                source,
            });
        }
    };
    if text.trim().is_empty() {
        return Ok(Overrides::default());
    }
    serde_norway::from_str(&text).map_err(|e| WorkspaceError::Parse {
        path: display,
        message: e.to_string(),
    })
}

impl Workspace {
    /// Merges the settings file, environment, and flags, in rising priority.
    ///
    /// The file is `config_flag`, else `$ACRUX_SDK_CONFIG`, else
    /// `default_file`. Only an explicitly named file must exist.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError`] for unreadable, malformed, or out-of-range
    /// settings.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::workspace::{Overrides, Workspace};
    /// use std::path::Path;
    ///
    /// let flags = Overrides { ui_scale: Some(1.5), ..Overrides::default() };
    /// let ws = Workspace::resolve(None, Path::new("absent.yaml"), |_| None, flags)?;
    /// assert_eq!(ws.ui_scale, 1.5);
    /// assert_eq!(ws.preview_radius_chunks, 1);
    /// # Ok::<(), acrux_sdk::editor::workspace::WorkspaceError>(())
    /// ```
    pub fn resolve(
        config_flag: Option<&Path>,
        default_file: &Path,
        env: impl Fn(&str) -> Option<String>,
        flags: Overrides,
    ) -> Result<Self, WorkspaceError> {
        let named = config_flag
            .map(Path::to_path_buf)
            .or_else(|| env(ENV_CONFIG).map(PathBuf::from));
        let file = match &named {
            Some(path) => load_file(path, true)?,
            None => load_file(default_file, false)?,
        };
        let env = from_env(&env)?;
        let preview_radius_chunks = flags
            .preview_radius_chunks
            .or(env.preview_radius_chunks)
            .or(file.preview_radius_chunks)
            .unwrap_or(1);
        if preview_radius_chunks > MAX_PREVIEW_RADIUS {
            return Err(WorkspaceError::Value {
                name: "preview_radius_chunks",
                value: preview_radius_chunks.to_string(),
            });
        }
        let ui_scale = flags
            .ui_scale
            .or(env.ui_scale)
            .or(file.ui_scale)
            .unwrap_or(1.0);
        if !(0.5..=3.0).contains(&ui_scale) {
            return Err(WorkspaceError::Value {
                name: "ui_scale",
                value: ui_scale.to_string(),
            });
        }
        Ok(Self {
            campaign: flags.campaign.or(env.campaign).or(file.campaign),
            client_path: flags.client_path.or(env.client_path).or(file.client_path),
            preview_radius_chunks,
            ui_scale,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_layers_file_environment_and_flags() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join(CONFIG_FILE);
        std::fs::write(
            &file,
            "campaign: from_file\nui_scale: 2.0\npreview_radius_chunks: 0\n",
        )?;
        let env = |name: &str| match name {
            "ACRUX_SDK_UI_SCALE" => Some("1.5".to_string()),
            "ACRUX_SDK_CAMPAIGN" => Some("from_env".to_string()),
            _ => None,
        };
        let flags = Overrides {
            campaign: Some("from_flag".into()),
            ..Overrides::default()
        };
        let ws = Workspace::resolve(None, &file, env, flags)?;
        assert_eq!(ws.campaign, Some("from_flag".into()));
        assert_eq!((ws.ui_scale, ws.preview_radius_chunks), (1.5, 0));

        let absent = dir.path().join("absent.yaml");
        let bad = dir.path().join("bad.yaml");
        std::fs::write(&bad, "unknown_key: 1\n")?;
        type Env = fn(&str) -> Option<String>;
        let cases: [(&str, Option<&Path>, Env, bool); 5] = [
            ("defaults", None, |_| None, true),
            ("named but absent", Some(&absent), |_| None, false),
            ("unknown key", Some(&bad), |_| None, false),
            (
                "not a number",
                None,
                |n| (n == "ACRUX_SDK_UI_SCALE").then(|| "x".into()),
                false,
            ),
            (
                "out of range",
                None,
                |n| (n == "ACRUX_SDK_PREVIEW_RADIUS").then(|| "9".into()),
                false,
            ),
        ];
        for (name, config, env, ok) in cases {
            let result = Workspace::resolve(config, &absent, env, Overrides::default());
            assert_eq!(result.is_ok(), ok, "{name}: {result:?}");
        }
        Ok(())
    }
}
