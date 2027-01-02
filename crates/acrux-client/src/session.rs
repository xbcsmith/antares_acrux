// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shared gameplay contract between the camera, input, HUD, audio, and party
//! plugins: resources, messages, components, physics layers, and system order.
//!
//! Input and UI never mutate domain state. They write [`SimCommand`] messages,
//! the party plugin applies them to [`GameSession`], and every resulting
//! [`SimEvent`] is broadcast to whoever cares.

use acrux_domain::campaign::GameConfig;
use acrux_domain::config::{CameraMode, InputKey};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::Simulation;
use avian3d::prelude::PhysicsLayer;
use bevy::prelude::*;
use std::collections::VecDeque;

/// Maximum number of lines kept in the [`GameLog`].
pub const GAME_LOG_CAPACITY: usize = 200;

/// Ordering of gameplay systems within `Update`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AcruxSet {
    /// Keyboard, mouse, picking, and UI clicks write [`SimCommand`]s.
    Input,
    /// Commands are applied to the simulation and [`SimEvent`]s are written.
    Simulate,
    /// Entity transforms and animations follow the simulation.
    Sync,
    /// Cameras read the synchronized transforms.
    Camera,
    /// HUD, outlines, cutaway, and audio.
    Present,
}

/// The authoritative simulation hosted by the client.
#[derive(Resource, Debug)]
pub struct GameSession(pub Simulation);

/// A command for the simulation.
#[derive(Message, Debug, Clone)]
pub struct SimCommand(pub GameCommand);

/// An event emitted by the simulation.
#[derive(Message, Debug, Clone)]
pub struct SimEvent(pub GameEvent);

/// Request to play the audio clip with this logical identifier.
#[derive(Message, Debug, Clone)]
pub struct PlayAudioCue(pub ContentId);

/// Request to center the camera on the Lead Character.
#[derive(Message, Debug, Clone, Copy)]
pub struct SnapCameraToLead;

/// Campaign configuration (`config.ron`) in effect.
#[derive(Resource, Debug, Clone, Default)]
pub struct ClientSettings(pub GameConfig);

/// Camera state shared with input and terrain streaming. Written by the camera plugin.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct CameraState {
    /// Active (or target, during a transition) camera mode.
    pub mode: CameraMode,
    /// Heading of the camera's forward direction on the ground plane, in
    /// radians; forward is `(sin(yaw), cos(yaw))` in `(x, z)`.
    pub yaw: f32,
    /// World point the camera is looking at.
    pub focus: Vec3,
}

/// What the cursor is currently over. Written by the input plugin.
#[derive(Resource, Debug, Clone, Default)]
pub struct HoverState {
    /// Hovered interactable entity.
    pub entity: Option<Entity>,
    /// Tooltip text, such as `"Open Iron Chest (4.2 m)"`.
    pub label: Option<String>,
}

/// Whether the cursor is over an interface element. Written by the HUD.
///
/// World zoom, edge panning, and clicks are suppressed while `over_ui` is set.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct UiPointerState {
    /// `true` while the cursor is over a HUD panel.
    pub over_ui: bool,
}

/// Scrollable record of notable events.
#[derive(Resource, Debug, Clone, Default)]
pub struct GameLog {
    entries: VecDeque<String>,
}

impl GameLog {
    /// Appends a line, discarding the oldest past [`GAME_LOG_CAPACITY`].
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::session::GameLog;
    ///
    /// let mut log = GameLog::default();
    /// log.push("Welcome");
    /// assert_eq!(log.entries().next(), Some("Welcome"));
    /// ```
    pub fn push(&mut self, line: impl Into<String>) {
        if self.entries.len() >= GAME_LOG_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(line.into());
    }

    /// Lines from oldest to newest.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::session::GameLog;
    ///
    /// let mut log = GameLog::default();
    /// log.push("first");
    /// log.push("second");
    /// assert_eq!(log.entries().collect::<Vec<_>>(), ["first", "second"]);
    /// assert_eq!(log.entries().next_back(), Some("second"));
    /// ```
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &str> + ExactSizeIterator {
        self.entries.iter().map(String::as_str)
    }
}

/// Marker on the one gameplay camera.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct MainCamera;

/// A spawned party avatar.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartyAvatar {
    /// Runtime member identifier.
    pub uid: EntityUid,
    /// Zero-based party slot.
    pub slot: usize,
}

/// A world entity registered as interactable with the simulation.
#[derive(Component, Debug, Clone)]
pub struct InteractableEntity {
    /// Runtime identifier used in [`GameCommand::Interact`].
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Category.
    pub kind: InteractableKind,
    /// Local half extents of its bounds; the box rests on the entity origin.
    pub half_extents: Vec3,
}

/// Static geometry that may hide party avatars from the tactical camera.
///
/// The local-space box is centered at `(0, half_extents.y, 0)`.
#[derive(Component, Debug, Clone, Copy)]
pub struct Occluder {
    /// Local half extents in meters.
    pub half_extents: Vec3,
}

/// `avian3d` collision layers used to filter spatial queries.
#[derive(PhysicsLayer, Debug, Clone, Copy, Default)]
pub enum WorldLayer {
    /// Terrain, walls, props, and doors.
    #[default]
    World,
    /// Party members, NPCs, and monsters.
    Actor,
}

/// The bindable key a Bevy [`KeyCode`] stands for, if any.
///
/// # Examples
///
/// ```
/// use acrux_client::session::input_key;
/// use acrux_domain::config::InputKey;
/// use bevy::prelude::KeyCode;
///
/// assert_eq!(input_key(KeyCode::KeyJ), Some(InputKey::J));
/// assert_eq!(input_key(KeyCode::Digit1), None);
/// ```
#[must_use]
pub fn input_key(code: KeyCode) -> Option<InputKey> {
    InputKey::ALL.into_iter().find(|k| key_code(*k) == code)
}

/// Maps a bindable [`InputKey`] to a Bevy [`KeyCode`].
///
/// # Examples
///
/// ```
/// use acrux_client::session::key_code;
/// use acrux_domain::config::InputKey;
/// use bevy::prelude::KeyCode;
///
/// assert_eq!(key_code(InputKey::W), KeyCode::KeyW);
/// ```
#[must_use]
pub const fn key_code(key: InputKey) -> KeyCode {
    match key {
        InputKey::A => KeyCode::KeyA,
        InputKey::B => KeyCode::KeyB,
        InputKey::C => KeyCode::KeyC,
        InputKey::D => KeyCode::KeyD,
        InputKey::E => KeyCode::KeyE,
        InputKey::F => KeyCode::KeyF,
        InputKey::G => KeyCode::KeyG,
        InputKey::H => KeyCode::KeyH,
        InputKey::I => KeyCode::KeyI,
        InputKey::J => KeyCode::KeyJ,
        InputKey::K => KeyCode::KeyK,
        InputKey::L => KeyCode::KeyL,
        InputKey::M => KeyCode::KeyM,
        InputKey::N => KeyCode::KeyN,
        InputKey::O => KeyCode::KeyO,
        InputKey::P => KeyCode::KeyP,
        InputKey::Q => KeyCode::KeyQ,
        InputKey::R => KeyCode::KeyR,
        InputKey::S => KeyCode::KeyS,
        InputKey::T => KeyCode::KeyT,
        InputKey::U => KeyCode::KeyU,
        InputKey::V => KeyCode::KeyV,
        InputKey::W => KeyCode::KeyW,
        InputKey::X => KeyCode::KeyX,
        InputKey::Y => KeyCode::KeyY,
        InputKey::Z => KeyCode::KeyZ,
        InputKey::F1 => KeyCode::F1,
        InputKey::F2 => KeyCode::F2,
        InputKey::F3 => KeyCode::F3,
        InputKey::F4 => KeyCode::F4,
        InputKey::F5 => KeyCode::F5,
        InputKey::F6 => KeyCode::F6,
        InputKey::F7 => KeyCode::F7,
        InputKey::F8 => KeyCode::F8,
        InputKey::F9 => KeyCode::F9,
        InputKey::F10 => KeyCode::F10,
        InputKey::F11 => KeyCode::F11,
        InputKey::F12 => KeyCode::F12,
        InputKey::Tab => KeyCode::Tab,
        InputKey::Space => KeyCode::Space,
        InputKey::Enter => KeyCode::Enter,
        InputKey::Escape => KeyCode::Escape,
        InputKey::Home => KeyCode::Home,
        InputKey::ShiftLeft => KeyCode::ShiftLeft,
        InputKey::ControlLeft => KeyCode::ControlLeft,
        InputKey::ArrowUp => KeyCode::ArrowUp,
        InputKey::ArrowDown => KeyCode::ArrowDown,
        InputKey::ArrowLeft => KeyCode::ArrowLeft,
        InputKey::ArrowRight => KeyCode::ArrowRight,
    }
}

/// Registers the shared resources, messages, and system ordering.
///
/// Idempotent, so each gameplay plugin adds it and works on its own in tests.
/// Reads [`ClientSettings`] from [`crate::area_loader::ActiveCampaign`] when
/// that resource is inserted first.
pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        let settings = app
            .world()
            .get_resource::<crate::area_loader::ActiveCampaign>()
            .map(|c| c.database.config.clone())
            .unwrap_or_default();
        let mut simulation = Simulation::new(0);
        simulation.set_controls(settings.controls.clone());
        simulation.set_search_bodies(settings.search_bodies);
        simulation.set_automap_config(settings.automap);
        simulation.time.hour = settings.initial_hour % 24;

        app.insert_resource(CameraState {
            mode: settings.camera.default_mode,
            ..default()
        })
        .insert_resource(ClientSettings(settings))
        .insert_resource(GameSession(simulation))
        .init_resource::<HoverState>()
        .init_resource::<GameLog>()
        .init_resource::<UiPointerState>()
        .add_message::<SimCommand>()
        .add_message::<SimEvent>()
        .add_message::<PlayAudioCue>()
        .add_message::<SnapCameraToLead>()
        .configure_sets(
            Update,
            (
                AcruxSet::Input,
                AcruxSet::Simulate,
                AcruxSet::Sync,
                AcruxSet::Camera,
                AcruxSet::Present,
            )
                .chain()
                .after(crate::area_loader::sync_active_area),
        );
    }
}

/// Adds [`SessionPlugin`] unless another plugin already has.
///
/// # Examples
///
/// ```
/// use acrux_client::session::{GameSession, SessionPlugin, ensure_session};
/// use bevy::prelude::App;
///
/// let mut app = App::new();
/// ensure_session(&mut app);
/// ensure_session(&mut app);
/// assert!(app.is_plugin_added::<SessionPlugin>());
/// assert!(app.world().get_resource::<GameSession>().is_some());
/// ```
pub fn ensure_session(app: &mut App) {
    if !app.is_plugin_added::<SessionPlugin>() {
        app.add_plugins(SessionPlugin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_log_discards_oldest_past_capacity() {
        let mut log = GameLog::default();
        for i in 0..GAME_LOG_CAPACITY + 5 {
            log.push(i.to_string());
        }
        assert_eq!(log.entries().len(), GAME_LOG_CAPACITY);
        assert_eq!(log.entries().next(), Some("5"));
    }

    #[test]
    fn test_session_plugin_is_idempotent_with_defaults() {
        let mut app = App::new();
        ensure_session(&mut app);
        ensure_session(&mut app);
        assert!(app.world().get_resource::<GameSession>().is_some());
        assert_eq!(
            app.world().resource::<CameraState>().mode,
            CameraMode::ThirdPerson
        );
    }
}
