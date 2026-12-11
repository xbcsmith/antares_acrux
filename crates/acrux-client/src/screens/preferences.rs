// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Player preferences set from the pause menu: volumes and display options.
//!
//! These belong to the player, not the campaign, so they are kept in one file
//! in the per-user data directory and apply to every campaign. They never
//! change the campaign's `config.ron`.

use crate::session::ClientSettings;
use acrux_domain::config::AudioConfig;
use bevy::prelude::*;
use bevy::ui::UiScale;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Smallest interface scale offered.
pub const MIN_UI_SCALE: f32 = 0.75;
/// Largest interface scale offered.
pub const MAX_UI_SCALE: f32 = 2.0;
/// Window sizes offered in the display settings, as width by height.
pub const WINDOW_SIZES: [(u32, u32); 5] = [
    (1280, 720),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
];

/// Display options.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayPrefs {
    /// Borderless fullscreen instead of a window.
    pub fullscreen: bool,
    /// Window width in pixels when windowed.
    pub width: u32,
    /// Window height in pixels when windowed.
    pub height: u32,
    /// Scale of the whole interface.
    pub ui_scale: f32,
}

impl Default for DisplayPrefs {
    fn default() -> Self {
        let (width, height) = WINDOW_SIZES[0];
        Self {
            fullscreen: false,
            width,
            height,
            ui_scale: 1.0,
        }
    }
}

impl DisplayPrefs {
    /// Brings every value into range, so a hand-edited file cannot produce an
    /// unusable window.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::DisplayPrefs;
    ///
    /// let wild = DisplayPrefs { width: 10, height: 99_999, ui_scale: f32::NAN, ..Default::default() };
    /// let fixed = wild.sanitized();
    /// assert_eq!((fixed.width, fixed.height), (640, 4320));
    /// assert_eq!(fixed.ui_scale, 1.0);
    /// ```
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            fullscreen: self.fullscreen,
            width: self.width.clamp(640, 7680),
            height: self.height.clamp(480, 4320),
            ui_scale: if self.ui_scale.is_finite() {
                self.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)
            } else {
                1.0
            },
        }
    }
}

/// What the player chose in the pause menu.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerPreferences {
    /// Volumes the player set; `None` keeps the campaign's.
    pub audio: Option<AudioConfig>,
    /// Display options.
    pub display: DisplayPrefs,
}

impl PlayerPreferences {
    /// Brings every value into range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            audio: self.audio.filter(|a| a.validate().is_ok()),
            display: self.display.sanitized(),
        }
    }

    /// Reads preferences from `path`. A missing or unreadable file gives the
    /// defaults, since preferences are never worth refusing to start for.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::PlayerPreferences;
    /// use std::path::Path;
    ///
    /// let prefs = PlayerPreferences::load(Path::new("/no/such/file.ron"));
    /// assert_eq!(prefs, PlayerPreferences::default());
    /// ```
    #[must_use]
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => ron::from_str::<Self>(&text).map_or_else(
                |err| {
                    warn!(
                        "Ignoring unreadable preferences '{}': {err}",
                        path.display()
                    );
                    Self::default()
                },
                Self::sanitized,
            ),
            Err(_) => Self::default(),
        }
    }

    /// Writes preferences to `path`, creating its directory.
    ///
    /// # Errors
    ///
    /// Returns the I/O or encoding failure as text.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

/// Where the preferences file lives.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct PreferencesPath(pub PathBuf);

/// Picks `<data>/acrux/preferences.ron` from the environment values that
/// locate the per-user data directory (see [`super::save_dir_from`]).
///
/// # Examples
///
/// ```
/// use acrux_client::screens::preferences_path_from;
/// use std::path::Path;
///
/// let path = preferences_path_from(None, Some(Path::new("/data")), None);
/// assert_eq!(path, Some(Path::new("/data/acrux/preferences.ron").to_path_buf()));
/// assert_eq!(preferences_path_from(None, None, None), None);
/// ```
#[must_use]
pub fn preferences_path_from(
    home: Option<&Path>,
    xdg_data_home: Option<&Path>,
    appdata: Option<&Path>,
) -> Option<PathBuf> {
    let base = xdg_data_home
        .map(Path::to_path_buf)
        .or_else(|| appdata.map(Path::to_path_buf))
        .or_else(|| {
            home.map(|h| {
                if cfg!(target_os = "macos") {
                    h.join("Library/Application Support")
                } else {
                    h.join(".local/share")
                }
            })
        })?;
    Some(base.join("acrux").join("preferences.ron"))
}

/// [`preferences_path_from`] using the process environment.
#[must_use]
pub fn default_preferences_path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    preferences_path_from(
        var("HOME").as_deref(),
        var("XDG_DATA_HOME").as_deref(),
        var("APPDATA").as_deref(),
    )
}

/// Applies the preferences to the running game and writes them to disk
/// whenever they change.
pub fn apply_preferences(
    prefs: Res<PlayerPreferences>,
    path: Option<Res<PreferencesPath>>,
    mut settings: ResMut<ClientSettings>,
    mut ui_scale: ResMut<UiScale>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !prefs.is_changed() {
        return;
    }
    if let Some(audio) = prefs.audio {
        settings.0.audio = audio;
    }
    ui_scale.0 = prefs.display.ui_scale;
    for mut window in &mut windows {
        let mode = if prefs.display.fullscreen {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
        if window.mode != mode {
            window.mode = mode;
        }
        if !prefs.display.fullscreen {
            #[allow(clippy::cast_precision_loss)] // sizes are small whole pixel counts
            let (w, h) = (prefs.display.width as f32, prefs.display.height as f32);
            if (window.width(), window.height()) != (w, h) {
                window.resolution.set(w, h);
            }
        }
    }
    if let Some(path) = path
        && let Err(err) = prefs.save(&path.0)
    {
        warn!(
            "Could not save preferences to '{}': {err}",
            path.0.display()
        );
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests use temp files; a failure is the assertion.
mod tests {
    use super::*;

    #[test]
    fn test_preferences_round_trip_and_sanitize_bad_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("sub/preferences.ron");
        let prefs = PlayerPreferences {
            audio: Some(AudioConfig {
                music_volume: 0.1,
                ..AudioConfig::default()
            }),
            display: DisplayPrefs {
                fullscreen: true,
                ui_scale: 1.5,
                ..DisplayPrefs::default()
            },
        };
        prefs.save(&path).expect("save");
        assert_eq!(PlayerPreferences::load(&path), prefs);

        let cases = [
            ("(", PlayerPreferences::default()),
            (
                "(audio: Some((master_volume: 4.0)))",
                PlayerPreferences::default(),
            ),
            (
                "(display: (width: 1, ui_scale: 9.0))",
                PlayerPreferences {
                    display: DisplayPrefs {
                        width: 640,
                        ui_scale: MAX_UI_SCALE,
                        ..DisplayPrefs::default()
                    },
                    ..PlayerPreferences::default()
                },
            ),
        ];
        for (text, expected) in cases {
            std::fs::write(&path, text).expect("write");
            assert_eq!(PlayerPreferences::load(&path), expected, "{text}");
        }
    }
}
