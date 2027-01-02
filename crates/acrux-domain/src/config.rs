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
    /// Turn rate while a rotate key is held, in degrees per second.
    pub key_rotate_deg_per_sec: f32,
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
            key_rotate_deg_per_sec: 90.0,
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
    Enter,
    Escape,
    Home,
    ShiftLeft,
    ControlLeft,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}

impl InputKey {
    /// Every bindable key.
    pub const ALL: [Self; 49] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
        Self::J,
        Self::K,
        Self::L,
        Self::M,
        Self::N,
        Self::O,
        Self::P,
        Self::Q,
        Self::R,
        Self::S,
        Self::T,
        Self::U,
        Self::V,
        Self::W,
        Self::X,
        Self::Y,
        Self::Z,
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::Tab,
        Self::Space,
        Self::Enter,
        Self::Escape,
        Self::Home,
        Self::ShiftLeft,
        Self::ControlLeft,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowLeft,
        Self::ArrowRight,
    ];
}

/// Every bindable key, shared by the campaign and the player.
///
/// A campaign stores its key map in `campaign.ron`. The player may change keys
/// in game; those changes are kept in the save game and never written back to
/// the campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyMap {
    /// Move forward / pan up.
    pub move_forward: InputKey,
    /// Move backward / pan down.
    pub move_backward: InputKey,
    /// Strafe or pan left.
    pub move_left: InputKey,
    /// Strafe or pan right.
    pub move_right: InputKey,
    /// Rotate the camera to the left.
    pub rotate_left: InputKey,
    /// Rotate the camera to the right.
    pub rotate_right: InputKey,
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
    /// Open the auto journal and quest log.
    pub open_journal: InputKey,
    /// Open the full-area automap.
    pub open_automap: InputKey,
    /// Make camp (rest) outside combat.
    pub rest: InputKey,
    /// Open the character creation wizard outside combat.
    pub character_creation: InputKey,
    /// Open the multiclass level-up wizard outside combat.
    pub level_up: InputKey,
    /// Open the stronghold management screen outside combat.
    pub stronghold: InputKey,
    /// Dash in combat.
    pub combat_dash: InputKey,
    /// Disengage in combat.
    pub combat_disengage: InputKey,
    /// End the turn in combat.
    pub combat_end_turn: InputKey,
    /// Flee from combat.
    pub combat_flee: InputKey,
    /// Save to the quick save slot.
    pub quick_save: InputKey,
    /// Load the quick save slot.
    pub quick_load: InputKey,
    /// Keys using hotbar maneuvers `1..=5` during a party turn in combat.
    /// They take priority over `select_member` while a fight is under way.
    pub maneuver_hotbar: [InputKey; 5],
    /// Keys selecting party slots `1..=6`.
    pub select_member: [InputKey; 6],
}

impl Default for KeyMap {
    fn default() -> Self {
        Self {
            move_forward: InputKey::W,
            move_backward: InputKey::S,
            move_left: InputKey::A,
            move_right: InputKey::D,
            rotate_left: InputKey::Q,
            rotate_right: InputKey::E,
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
            open_journal: InputKey::J,
            open_automap: InputKey::M,
            rest: InputKey::R,
            character_creation: InputKey::N,
            level_up: InputKey::U,
            stronghold: InputKey::K,
            combat_dash: InputKey::Z,
            combat_disengage: InputKey::X,
            combat_end_turn: InputKey::Enter,
            combat_flee: InputKey::B,
            quick_save: InputKey::F7,
            quick_load: InputKey::F8,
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
        }
    }
}

/// A single bindable action. Escape (cancel), the maneuver hotbar, and the
/// party slot keys are not listed because they are fixed groups, not single
/// rebindable actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // Variants are named by their label.
pub enum KeyAction {
    MoveForward,
    MoveBackward,
    MoveLeft,
    MoveRight,
    WalkModifier,
    RotateLeft,
    RotateRight,
    ToggleCamera,
    SnapToLead,
    CycleLead,
    CycleFormation,
    ToggleGroup,
    ToggleHold,
    OpenInventory,
    OpenSpellbook,
    OpenJournal,
    OpenAutomap,
    Rest,
    CharacterCreation,
    LevelUp,
    Stronghold,
    CombatDash,
    CombatDisengage,
    CombatEndTurn,
    CombatFlee,
    QuickSave,
    QuickLoad,
}

impl KeyAction {
    /// Every rebindable action, grouped as shown on the controls screen.
    pub const ALL: [Self; 27] = [
        Self::MoveForward,
        Self::MoveBackward,
        Self::MoveLeft,
        Self::MoveRight,
        Self::WalkModifier,
        Self::RotateLeft,
        Self::RotateRight,
        Self::ToggleCamera,
        Self::SnapToLead,
        Self::CycleLead,
        Self::CycleFormation,
        Self::ToggleGroup,
        Self::ToggleHold,
        Self::OpenInventory,
        Self::OpenSpellbook,
        Self::OpenJournal,
        Self::OpenAutomap,
        Self::Rest,
        Self::CharacterCreation,
        Self::LevelUp,
        Self::Stronghold,
        Self::CombatDash,
        Self::CombatDisengage,
        Self::CombatEndTurn,
        Self::CombatFlee,
        Self::QuickSave,
        Self::QuickLoad,
    ];

    /// What the action is called on the controls screen.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::KeyAction;
    ///
    /// assert_eq!(KeyAction::RotateLeft.label(), "Rotate camera left");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MoveForward => "Move forward",
            Self::MoveBackward => "Move backward",
            Self::MoveLeft => "Move left",
            Self::MoveRight => "Move right",
            Self::WalkModifier => "Hold to walk",
            Self::RotateLeft => "Rotate camera left",
            Self::RotateRight => "Rotate camera right",
            Self::ToggleCamera => "Switch camera",
            Self::SnapToLead => "Center on lead",
            Self::CycleLead => "Next lead character",
            Self::CycleFormation => "Next formation",
            Self::ToggleGroup => "Group or lone lead",
            Self::ToggleHold => "Hold companions",
            Self::OpenInventory => "Inventory",
            Self::OpenSpellbook => "Spellbook",
            Self::OpenJournal => "Journal",
            Self::OpenAutomap => "Automap",
            Self::Rest => "Make camp",
            Self::CharacterCreation => "Create character",
            Self::LevelUp => "Level up",
            Self::Stronghold => "Stronghold",
            Self::CombatDash => "Dash",
            Self::CombatDisengage => "Disengage",
            Self::CombatEndTurn => "End turn",
            Self::CombatFlee => "Flee",
            Self::QuickSave => "Quick save",
            Self::QuickLoad => "Quick load",
        }
    }

    /// The heading the action is listed under.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::KeyAction;
    ///
    /// assert_eq!(KeyAction::CombatDash.group(), "Combat");
    /// ```
    #[must_use]
    pub const fn group(self) -> &'static str {
        match self {
            Self::MoveForward => "Movement",
            Self::MoveBackward => "Movement",
            Self::MoveLeft => "Movement",
            Self::MoveRight => "Movement",
            Self::WalkModifier => "Movement",
            Self::RotateLeft => "Camera",
            Self::RotateRight => "Camera",
            Self::ToggleCamera => "Camera",
            Self::SnapToLead => "Camera",
            Self::CycleLead => "Party",
            Self::CycleFormation => "Party",
            Self::ToggleGroup => "Party",
            Self::ToggleHold => "Party",
            Self::OpenInventory => "Screens",
            Self::OpenSpellbook => "Screens",
            Self::OpenJournal => "Screens",
            Self::OpenAutomap => "Screens",
            Self::Rest => "Screens",
            Self::CharacterCreation => "Screens",
            Self::LevelUp => "Screens",
            Self::Stronghold => "Screens",
            Self::CombatDash => "Combat",
            Self::CombatDisengage => "Combat",
            Self::CombatEndTurn => "Combat",
            Self::CombatFlee => "Combat",
            Self::QuickSave => "Saving",
            Self::QuickLoad => "Saving",
        }
    }
}

impl KeyMap {
    /// The key bound to `action`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::{InputKey, KeyAction, KeyMap};
    ///
    /// assert_eq!(KeyMap::default().key(KeyAction::RotateRight), InputKey::E);
    /// ```
    #[must_use]
    pub const fn key(&self, action: KeyAction) -> InputKey {
        match action {
            KeyAction::MoveForward => self.move_forward,
            KeyAction::MoveBackward => self.move_backward,
            KeyAction::MoveLeft => self.move_left,
            KeyAction::MoveRight => self.move_right,
            KeyAction::WalkModifier => self.walk_modifier,
            KeyAction::RotateLeft => self.rotate_left,
            KeyAction::RotateRight => self.rotate_right,
            KeyAction::ToggleCamera => self.toggle_camera,
            KeyAction::SnapToLead => self.snap_to_lead,
            KeyAction::CycleLead => self.cycle_lead,
            KeyAction::CycleFormation => self.cycle_formation,
            KeyAction::ToggleGroup => self.toggle_group,
            KeyAction::ToggleHold => self.toggle_hold,
            KeyAction::OpenInventory => self.open_inventory,
            KeyAction::OpenSpellbook => self.open_spellbook,
            KeyAction::OpenJournal => self.open_journal,
            KeyAction::OpenAutomap => self.open_automap,
            KeyAction::Rest => self.rest,
            KeyAction::CharacterCreation => self.character_creation,
            KeyAction::LevelUp => self.level_up,
            KeyAction::Stronghold => self.stronghold,
            KeyAction::CombatDash => self.combat_dash,
            KeyAction::CombatDisengage => self.combat_disengage,
            KeyAction::CombatEndTurn => self.combat_end_turn,
            KeyAction::CombatFlee => self.combat_flee,
            KeyAction::QuickSave => self.quick_save,
            KeyAction::QuickLoad => self.quick_load,
        }
    }

    const fn slot_mut(&mut self, action: KeyAction) -> &mut InputKey {
        match action {
            KeyAction::MoveForward => &mut self.move_forward,
            KeyAction::MoveBackward => &mut self.move_backward,
            KeyAction::MoveLeft => &mut self.move_left,
            KeyAction::MoveRight => &mut self.move_right,
            KeyAction::WalkModifier => &mut self.walk_modifier,
            KeyAction::RotateLeft => &mut self.rotate_left,
            KeyAction::RotateRight => &mut self.rotate_right,
            KeyAction::ToggleCamera => &mut self.toggle_camera,
            KeyAction::SnapToLead => &mut self.snap_to_lead,
            KeyAction::CycleLead => &mut self.cycle_lead,
            KeyAction::CycleFormation => &mut self.cycle_formation,
            KeyAction::ToggleGroup => &mut self.toggle_group,
            KeyAction::ToggleHold => &mut self.toggle_hold,
            KeyAction::OpenInventory => &mut self.open_inventory,
            KeyAction::OpenSpellbook => &mut self.open_spellbook,
            KeyAction::OpenJournal => &mut self.open_journal,
            KeyAction::OpenAutomap => &mut self.open_automap,
            KeyAction::Rest => &mut self.rest,
            KeyAction::CharacterCreation => &mut self.character_creation,
            KeyAction::LevelUp => &mut self.level_up,
            KeyAction::Stronghold => &mut self.stronghold,
            KeyAction::CombatDash => &mut self.combat_dash,
            KeyAction::CombatDisengage => &mut self.combat_disengage,
            KeyAction::CombatEndTurn => &mut self.combat_end_turn,
            KeyAction::CombatFlee => &mut self.combat_flee,
            KeyAction::QuickSave => &mut self.quick_save,
            KeyAction::QuickLoad => &mut self.quick_load,
        }
    }

    /// Binds `key` to `action`. When another action already uses `key`, the
    /// two swap keys, so no key is left doing nothing by accident. Returns the
    /// action that took the old key, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::{InputKey, KeyAction, KeyMap};
    ///
    /// let mut map = KeyMap::default();
    /// let swapped = map.rebind(KeyAction::RotateLeft, InputKey::E);
    /// assert_eq!(swapped, Some(KeyAction::RotateRight));
    /// assert_eq!(map.key(KeyAction::RotateLeft), InputKey::E);
    /// assert_eq!(map.key(KeyAction::RotateRight), InputKey::Q);
    /// assert_eq!(map.rebind(KeyAction::Rest, InputKey::L), None);
    /// ```
    pub fn rebind(&mut self, action: KeyAction, key: InputKey) -> Option<KeyAction> {
        let old = self.key(action);
        let other = KeyAction::ALL
            .into_iter()
            .find(|a| *a != action && self.key(*a) == key);
        if let Some(other) = other {
            *self.slot_mut(other) = old;
        }
        *self.slot_mut(action) = key;
        other
    }
}

/// Locomotion tuning, plus the key map in effect.
///
/// Only the tuning is read from `config.ron`; the keys come from the campaign
/// metadata and the player's saved changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlsConfig {
    /// Key bindings in effect. Not stored in `config.ron`.
    #[serde(skip)]
    pub keys: KeyMap,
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
            keys: KeyMap::default(),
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

/// Fog-of-war and automap reveal settings stored in `config.ron`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomapConfig {
    /// Whether persistent fog of war is active for this campaign.
    pub fog_of_war_enabled: bool,
    /// Whether the HUD minimap honors fog of war and hides unseen entities.
    pub minimap_uses_fog_of_war: bool,
    /// Fog-of-war reveal radius in meters for outdoor areas.
    pub outdoor_reveal_radius_m: f32,
    /// Fog-of-war reveal radius in meters for indoor dungeon areas.
    pub indoor_reveal_radius_m: f32,
}

impl Default for AutomapConfig {
    fn default() -> Self {
        Self {
            fog_of_war_enabled: true,
            minimap_uses_fog_of_war: true,
            outdoor_reveal_radius_m: 24.0,
            indoor_reveal_radius_m: 14.0,
        }
    }
}

impl AutomapConfig {
    /// Checks that reveal radii are finite and positive.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigValueError`] naming the first invalid field.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::AutomapConfig;
    ///
    /// let mut automap = AutomapConfig::default();
    /// assert!(automap.validate().is_ok());
    /// automap.indoor_reveal_radius_m = 0.0;
    /// assert!(automap.validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), ConfigValueError> {
        require(
            positive(self.outdoor_reveal_radius_m),
            "automap.outdoor_reveal_radius_m",
            "must be > 0",
        )?;
        require(
            positive(self.indoor_reveal_radius_m),
            "automap.indoor_reveal_radius_m",
            "must be > 0",
        )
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
        assert!(AutomapConfig::default().validate().is_ok());
    }

    #[test]
    fn test_key_map_defaults_include_journal_and_automap() {
        let map = KeyMap::default();
        assert_eq!(map.key(KeyAction::OpenJournal), InputKey::J);
        assert_eq!(map.key(KeyAction::OpenAutomap), InputKey::M);
        assert_eq!(KeyAction::OpenJournal.group(), "Screens");
        assert_eq!(KeyAction::OpenAutomap.group(), "Screens");
    }

    #[test]
    fn test_automap_config_rejects_non_positive_radii() {
        let cases = [
            (0.0, 14.0, Err("automap.outdoor_reveal_radius_m")),
            (24.0, -1.0, Err("automap.indoor_reveal_radius_m")),
            (24.0, 14.0, Ok(())),
        ];
        for (outdoor, indoor, expected) in cases {
            let cfg = AutomapConfig {
                outdoor_reveal_radius_m: outdoor,
                indoor_reveal_radius_m: indoor,
                ..AutomapConfig::default()
            };
            assert_eq!(cfg.validate().map_err(|e| e.field), expected);
        }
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
        assert!(ron::from_str::<KeyMap>("(toggle_camera: Banana)").is_err());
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
