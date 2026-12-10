// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Camera, controls, and audio settings stored in a campaign's `config.ron`.
//!
//! Every field has a default, so a `config.ron` may override any subset.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Which gameplay camera is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    /// Follow/orbit camera behind the Lead Character with `WASD` locomotion.
    #[default]
    ThirdPerson,
    /// Free-panning tactical camera with click-to-move.
    Isometric,
}

impl CameraMode {
    /// Returns the other camera mode.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::CameraMode;
    ///
    /// assert_eq!(CameraMode::ThirdPerson.toggled(), CameraMode::Isometric);
    /// assert_eq!(CameraMode::Isometric.toggled(), CameraMode::ThirdPerson);
    /// ```
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::ThirdPerson => Self::Isometric,
            Self::Isometric => Self::ThirdPerson,
        }
    }
}

/// Settings for the Isometric Tactical camera.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IsometricCameraConfig {
    /// Focus pan speed in meters per second.
    pub pan_speed: f32,
    /// Whether moving the cursor to a window edge pans the camera.
    pub edge_pan_enabled: bool,
    /// Width of the edge-pan band in logical pixels.
    pub edge_pan_margin_px: f32,
    /// Closest allowed zoom distance in meters.
    pub zoom_min_m: f32,
    /// Farthest allowed zoom distance in meters.
    pub zoom_max_m: f32,
    /// Zoom distance used when the camera is first created.
    pub zoom_default_m: f32,
    /// Distance change in meters per scroll-wheel notch.
    pub zoom_step_m: f32,
    /// Shallowest downward pitch in degrees.
    pub pitch_min_deg: f32,
    /// Steepest downward pitch in degrees.
    pub pitch_max_deg: f32,
    /// Initial downward pitch in degrees.
    pub pitch_default_deg: f32,
    /// Initial yaw in degrees.
    pub yaw_default_deg: f32,
    /// Orbit rate in degrees per pixel of middle-mouse drag.
    pub orbit_sensitivity: f32,
    /// Horizontal radius around the view line within which occluders are cut away.
    pub cutaway_radius_m: f32,
    /// Opacity of cut-away geometry in `[0.0, 1.0]`.
    pub cutaway_alpha: f32,
}

impl Default for IsometricCameraConfig {
    fn default() -> Self {
        Self {
            pan_speed: 12.0,
            edge_pan_enabled: true,
            edge_pan_margin_px: 12.0,
            zoom_min_m: 6.0,
            zoom_max_m: 35.0,
            zoom_default_m: 18.0,
            zoom_step_m: 2.0,
            pitch_min_deg: 35.0,
            pitch_max_deg: 70.0,
            pitch_default_deg: 50.0,
            yaw_default_deg: 45.0,
            orbit_sensitivity: 0.35,
            cutaway_radius_m: 1.5,
            cutaway_alpha: 0.25,
        }
    }
}

/// Settings for the Third-Person follow/orbit camera.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThirdPersonCameraConfig {
    /// Desired spring-arm length in meters.
    pub follow_distance_m: f32,
    /// Shortest length the spring arm may collapse to.
    pub min_distance_m: f32,
    /// Height of the Lead Character's eye pivot above its feet.
    pub eye_height_m: f32,
    /// Sideways offset of the pivot (`> 0` looks over the right shoulder).
    pub shoulder_offset_m: f32,
    /// Look rate in degrees per pixel of mouse motion.
    pub mouse_sensitivity: f32,
    /// When `true`, mouse look is active only while the right button is held.
    pub mouse_look_requires_button: bool,
    /// Lowest pitch in degrees (negative looks up).
    pub pitch_min_deg: f32,
    /// Highest downward pitch in degrees.
    pub pitch_max_deg: f32,
    /// Initial downward pitch in degrees.
    pub pitch_default_deg: f32,
    /// Radius of the sphere cast that keeps the camera out of walls and terrain.
    pub collision_radius_m: f32,
    /// Exponential follow smoothing rate (higher is snappier).
    pub follow_smoothing: f32,
}

impl Default for ThirdPersonCameraConfig {
    fn default() -> Self {
        Self {
            follow_distance_m: 5.5,
            min_distance_m: 0.8,
            eye_height_m: 1.6,
            shoulder_offset_m: 0.45,
            mouse_sensitivity: 0.15,
            mouse_look_requires_button: true,
            pitch_min_deg: -35.0,
            pitch_max_deg: 65.0,
            pitch_default_deg: 22.0,
            collision_radius_m: 0.25,
            follow_smoothing: 14.0,
        }
    }
}

/// Camera settings for both modes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraConfig {
    /// Mode active when an area first loads.
    pub default_mode: CameraMode,
    /// Duration of the interpolated mode transition in seconds.
    pub transition_secs: f32,
    /// Isometric Tactical settings.
    pub isometric: IsometricCameraConfig,
    /// Third-Person settings.
    pub third_person: ThirdPersonCameraConfig,
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            default_mode: CameraMode::ThirdPerson,
            transition_secs: 0.6,
            isometric: IsometricCameraConfig::default(),
            third_person: ThirdPersonCameraConfig::default(),
        }
    }
}

/// Keyboard keys that may be bound in `config.ron`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(missing_docs)] // Variants are the physical keys they name.
pub enum InputKey {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Tab,
    Space,
    Escape,
    Home,
    ShiftLeft,
    ControlLeft,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}

/// Key bindings and locomotion tuning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlsConfig {
    /// Move forward / pan up.
    pub move_forward: InputKey,
    /// Move backward / pan down.
    pub move_backward: InputKey,
    /// Strafe or pan left.
    pub move_left: InputKey,
    /// Strafe or pan right.
    pub move_right: InputKey,
    /// Hold to walk instead of run.
    pub walk_modifier: InputKey,
    /// Switch between Third-Person and Isometric cameras.
    pub toggle_camera: InputKey,
    /// Select the next party member as Lead Character.
    pub cycle_lead: InputKey,
    /// Center the camera on the Lead Character.
    pub snap_to_lead: InputKey,
    /// Cancel queued movement and interaction.
    pub cancel: InputKey,
    /// Switch to the next party formation.
    pub cycle_formation: InputKey,
    /// Toggle between grouped following and moving the lead alone.
    pub toggle_group: InputKey,
    /// Toggle holding the companions' positions.
    pub toggle_hold: InputKey,
    /// Open the inventory and character screen.
    pub open_inventory: InputKey,
    /// Open the spellbook.
    pub open_spellbook: InputKey,
    /// Make camp (rest) outside combat.
    pub rest: InputKey,
    /// Open the character creation wizard outside combat.
    pub character_creation: InputKey,
    /// Open the multiclass level-up wizard outside combat.
    pub level_up: InputKey,
    /// Open the stronghold management screen outside combat.
    pub stronghold: InputKey,
    /// Keys using hotbar maneuvers `1..=5` during a party turn in combat.
    /// They take priority over `select_member` while a fight is under way.
    pub maneuver_hotbar: [InputKey; 5],
    /// Keys selecting party slots `1..=6`.
    pub select_member: [InputKey; 6],
    /// Two presses of a slot key within this window snap the camera to that member.
    pub double_tap_secs: f32,
    /// Distance in meters at which an interaction can be performed.
    pub interaction_radius_m: f32,
    /// Walking speed in meters per second.
    pub walk_speed_mps: f32,
    /// Running speed in meters per second.
    pub run_speed_mps: f32,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        Self {
            move_forward: InputKey::W,
            move_backward: InputKey::S,
            move_left: InputKey::A,
            move_right: InputKey::D,
            walk_modifier: InputKey::ShiftLeft,
            toggle_camera: InputKey::V,
            cycle_lead: InputKey::Tab,
            snap_to_lead: InputKey::C,
            cancel: InputKey::Escape,
            cycle_formation: InputKey::F,
            toggle_group: InputKey::G,
            toggle_hold: InputKey::H,
            open_inventory: InputKey::I,
            open_spellbook: InputKey::B,
            rest: InputKey::R,
            character_creation: InputKey::N,
            level_up: InputKey::U,
            stronghold: InputKey::K,
            maneuver_hotbar: [
                InputKey::F1,
                InputKey::F2,
                InputKey::F3,
                InputKey::F4,
                InputKey::F5,
            ],
            select_member: [
                InputKey::F1,
                InputKey::F2,
                InputKey::F3,
                InputKey::F4,
                InputKey::F5,
                InputKey::F6,
            ],
            double_tap_secs: 0.35,
            interaction_radius_m: 2.0,
            walk_speed_mps: 2.0,
            run_speed_mps: 4.5,
        }
    }
}

/// Mixer volumes in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Master volume applied to every bus.
    pub master_volume: f32,
    /// Music bus volume.
    pub music_volume: f32,
    /// Ambient bus volume.
    pub ambient_volume: f32,
    /// Sound-effect bus volume.
    pub sfx_volume: f32,
    /// Interface bus volume.
    pub ui_volume: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            music_volume: 0.5,
            ambient_volume: 0.6,
            sfx_volume: 0.8,
            ui_volume: 0.7,
        }
    }
}

/// A configuration value that is out of range.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[error("Invalid config value '{field}': {reason}")]
pub struct ConfigValueError {
    /// Dotted path of the offending field.
    pub field: &'static str,
    /// Why the value was rejected.
    pub reason: &'static str,
}

fn require(ok: bool, field: &'static str, reason: &'static str) -> Result<(), ConfigValueError> {
    if ok {
        Ok(())
    } else {
        Err(ConfigValueError { field, reason })
    }
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn unit_interval(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

impl CameraConfig {
    /// Checks that all camera values are finite and mutually consistent.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigValueError`] naming the first invalid field.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::CameraConfig;
    ///
    /// let mut camera = CameraConfig::default();
    /// assert!(camera.validate().is_ok());
    /// camera.isometric.zoom_max_m = 1.0;
    /// assert!(camera.validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), ConfigValueError> {
        let iso = &self.isometric;
        let tp = &self.third_person;
        require(
            self.transition_secs.is_finite() && self.transition_secs >= 0.0,
            "camera.transition_secs",
            "must be >= 0",
        )?;
        require(
            positive(iso.pan_speed),
            "camera.isometric.pan_speed",
            "must be > 0",
        )?;
        require(
            positive(iso.zoom_min_m)
                && iso.zoom_max_m.is_finite()
                && iso.zoom_max_m >= iso.zoom_min_m,
            "camera.isometric.zoom_max_m",
            "zoom bounds must satisfy 0 < min <= max",
        )?;
        require(
            (iso.zoom_min_m..=iso.zoom_max_m).contains(&iso.zoom_default_m),
            "camera.isometric.zoom_default_m",
            "must lie within the zoom bounds",
        )?;
        require(
            iso.pitch_min_deg > 0.0
                && iso.pitch_max_deg < 90.0
                && iso.pitch_min_deg <= iso.pitch_max_deg,
            "camera.isometric.pitch_max_deg",
            "pitch bounds must satisfy 0 < min <= max < 90",
        )?;
        require(
            (iso.pitch_min_deg..=iso.pitch_max_deg).contains(&iso.pitch_default_deg),
            "camera.isometric.pitch_default_deg",
            "must lie within the pitch bounds",
        )?;
        require(
            iso.cutaway_radius_m.is_finite() && iso.cutaway_radius_m >= 0.0,
            "camera.isometric.cutaway_radius_m",
            "must be >= 0",
        )?;
        require(
            unit_interval(iso.cutaway_alpha),
            "camera.isometric.cutaway_alpha",
            "must be within 0..=1",
        )?;
        require(
            positive(tp.min_distance_m)
                && tp.follow_distance_m.is_finite()
                && tp.follow_distance_m >= tp.min_distance_m,
            "camera.third_person.follow_distance_m",
            "distances must satisfy 0 < min <= follow",
        )?;
        require(
            tp.pitch_min_deg > -90.0
                && tp.pitch_max_deg < 90.0
                && tp.pitch_min_deg <= tp.pitch_max_deg,
            "camera.third_person.pitch_max_deg",
            "pitch bounds must satisfy -90 < min <= max < 90",
        )?;
        require(
            positive(tp.collision_radius_m),
            "camera.third_person.collision_radius_m",
            "must be > 0",
        )?;
        require(
            positive(tp.mouse_sensitivity),
            "camera.third_person.mouse_sensitivity",
            "must be > 0",
        )
    }
}

impl ControlsConfig {
    /// Checks that speeds, radii, and timing windows are positive.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigValueError`] naming the first invalid field.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::ControlsConfig;
    ///
    /// let mut controls = ControlsConfig::default();
    /// assert!(controls.validate().is_ok());
    /// controls.walk_speed_mps = 0.0;
    /// let field = controls.validate().map_err(|e| e.field);
    /// assert_eq!(field, Err("controls.walk_speed_mps"));
    /// ```
    pub fn validate(&self) -> Result<(), ConfigValueError> {
        require(
            positive(self.interaction_radius_m),
            "controls.interaction_radius_m",
            "must be > 0",
        )?;
        require(
            positive(self.walk_speed_mps),
            "controls.walk_speed_mps",
            "must be > 0",
        )?;
        require(
            positive(self.run_speed_mps),
            "controls.run_speed_mps",
            "must be > 0",
        )?;
        require(
            positive(self.double_tap_secs),
            "controls.double_tap_secs",
            "must be > 0",
        )
    }
}

impl AudioConfig {
    /// Checks that every volume lies within `0..=1`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigValueError`] naming the first invalid field.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::AudioConfig;
    ///
    /// let mut audio = AudioConfig::default();
    /// assert!(audio.validate().is_ok());
    /// audio.music_volume = 1.5;
    /// let field = audio.validate().map_err(|e| e.field);
    /// assert_eq!(field, Err("audio.music_volume"));
    /// ```
    pub fn validate(&self) -> Result<(), ConfigValueError> {
        require(
            unit_interval(self.master_volume),
            "audio.master_volume",
            "must be within 0..=1",
        )?;
        require(
            unit_interval(self.music_volume),
            "audio.music_volume",
            "must be within 0..=1",
        )?;
        require(
            unit_interval(self.ambient_volume),
            "audio.ambient_volume",
            "must be within 0..=1",
        )?;
        require(
            unit_interval(self.sfx_volume),
            "audio.sfx_volume",
            "must be within 0..=1",
        )?;
        require(
            unit_interval(self.ui_volume),
            "audio.ui_volume",
            "must be within 0..=1",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_configs_validate() {
        assert!(CameraConfig::default().validate().is_ok());
        assert!(ControlsConfig::default().validate().is_ok());
        assert!(AudioConfig::default().validate().is_ok());
    }

    #[test]
    fn test_camera_config_partial_ron_keeps_defaults() {
        let parsed: Result<CameraConfig, _> =
            ron::from_str("(isometric: (zoom_max_m: 30.0), default_mode: Isometric)");
        assert!(parsed.is_ok());
        if let Ok(camera) = parsed {
            assert_eq!(camera.default_mode, CameraMode::Isometric);
            assert!((camera.isometric.zoom_max_m - 30.0).abs() < 1e-6);
            assert!((camera.isometric.zoom_min_m - 6.0).abs() < 1e-6);
        }
    }

    #[test]
    fn test_camera_config_rejects_inverted_bounds() {
        let mut camera = CameraConfig::default();
        camera.third_person.pitch_min_deg = 70.0;
        camera.third_person.pitch_max_deg = 10.0;
        assert_eq!(
            camera.validate().map_err(|e| e.field),
            Err("camera.third_person.pitch_max_deg")
        );
    }

    #[test]
    fn test_controls_config_rejects_zero_radius_and_unknown_key() {
        let controls = ControlsConfig {
            interaction_radius_m: 0.0,
            ..ControlsConfig::default()
        };
        assert!(controls.validate().is_err());
        assert!(ron::from_str::<ControlsConfig>("(toggle_camera: Banana)").is_err());
    }

    #[test]
    fn test_audio_config_rejects_out_of_range_volume() {
        let audio = AudioConfig {
            sfx_volume: 1.5,
            ..AudioConfig::default()
        };
        assert_eq!(
            audio.validate().map_err(|e| e.field),
            Err("audio.sfx_volume")
        );
    }
}
