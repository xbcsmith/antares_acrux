// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! ECS systems driving the one gameplay camera.
//!
//! Every input and physics parameter is optional so the camera also runs
//! headless.

use crate::camera::isometric::{
    IsometricRig, edge_pan_direction, pan_offset, scroll_notches, zoom_distance,
};
use crate::camera::orbit::{clamp_above_ground, drag_orbit, key_rotate};
use crate::camera::third_person::ThirdPersonRig;
use crate::camera::transition::{blend_pose, ease, step_progress, target_progress};
use crate::movement_world::ClientMovementWorld;
use crate::party::PartySpawnState;
use crate::session::{
    CameraState, ClientSettings, GameSession, MainCamera, SnapCameraToLead, UiPointerState,
    key_code,
};
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::config::{CameraConfig, CameraMode};
use acrux_domain::types::ContentId;
use avian3d::prelude::SpatialQuery;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// Height the tactical camera keeps above the terrain.
const ISOMETRIC_GROUND_MARGIN_M: f32 = 1.0;

/// Private state of both camera modes and the transition between them.
#[derive(Resource, Debug)]
pub(crate) struct CameraRig {
    pub third: ThirdPersonRig,
    pub iso: IsometricRig,
    /// `0.0` is Third-Person, `1.0` is Isometric.
    pub progress: f32,
    last_mode: CameraMode,
    area: Option<ContentId>,
    looking: bool,
    orbiting: bool,
    cursor_locked: bool,
}

impl CameraRig {
    fn new(config: &CameraConfig, mode: CameraMode) -> Self {
        Self {
            third: ThirdPersonRig::new(&config.third_person),
            iso: IsometricRig::new(&config.isometric),
            progress: target_progress(mode),
            last_mode: mode,
            area: None,
            looking: false,
            orbiting: false,
            cursor_locked: false,
        }
    }
}

/// Feet position and heading of the Lead Character.
fn lead_pose(session: &GameSession) -> Option<(Vec3, f32)> {
    let lead = session.0.party()?.lead();
    Some((Vec3::from_array(lead.position.to_array()), lead.yaw_rad))
}

pub(crate) fn spawn_camera(
    mut commands: Commands,
    settings: Res<ClientSettings>,
    state: Res<CameraState>,
) {
    let rig = CameraRig::new(&settings.0.camera, state.mode);
    let pose = rig.iso.pose();
    commands.spawn((
        Camera3d::default(),
        MainCamera,
        Name::new("Main Camera"),
        Transform::from_translation(pose.position()).looking_at(pose.pivot, Vec3::Y),
    ));
    commands.insert_resource(rig);
}

/// Handles mode toggling, area changes, and snap-to-lead requests.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_rig(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    settings: Res<ClientSettings>,
    session: Res<GameSession>,
    spawn: Option<Res<PartySpawnState>>,
    mut snaps: MessageReader<SnapCameraToLead>,
    mut state: ResMut<CameraState>,
    mut rig: ResMut<CameraRig>,
) {
    let controls = &settings.0.controls;
    let just_pressed = |key| keys.as_ref().is_some_and(|k| k.just_pressed(key_code(key)));
    if just_pressed(controls.keys.toggle_camera) {
        state.mode = state.mode.toggled();
    }
    let lead = lead_pose(&session);
    let third = &settings.0.camera.third_person;

    let area = spawn.as_ref().and_then(|s| s.spawned_area.as_ref());
    if area.is_some() && area != rig.area.as_ref() {
        rig.area = area.cloned();
        let (feet, yaw) = lead.unwrap_or((state.focus, rig.third.yaw));
        rig.iso.focus = feet;
        rig.third.snap(third, yaw);
        rig.progress = target_progress(state.mode);
        rig.last_mode = state.mode;
    }

    // The mode being entered is repositioned only while it is not visible at
    // all, so reversing a transition midway never jumps.
    if state.mode != rig.last_mode {
        rig.last_mode = state.mode;
        if let Some((feet, yaw)) = lead {
            match state.mode {
                CameraMode::Isometric if rig.progress <= 0.0 => rig.iso.focus = feet,
                CameraMode::ThirdPerson if rig.progress >= 1.0 => rig.third.snap(third, yaw),
                _ => {}
            }
        }
    }

    let snap_requested = snaps.read().count() > 0 || just_pressed(controls.keys.snap_to_lead);
    if snap_requested && let Some((feet, _)) = lead {
        rig.iso.focus = feet;
    }
}

/// Applies mouse look, orbit, zoom, and panning to the active mode.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_controls(
    time: Res<Time>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    scroll: Option<Res<AccumulatedMouseScroll>>,
    settings: Res<ClientSettings>,
    state: Res<CameraState>,
    ui: Res<UiPointerState>,
    mut windows: Query<(&Window, Option<&mut CursorOptions>), With<PrimaryWindow>>,
    mut rig: ResMut<CameraRig>,
) {
    let config = &settings.0.camera;
    let controls = &settings.0.controls;
    let mut window = windows.iter_mut().next();
    let focused = window.as_ref().is_none_or(|(w, _)| w.focused);
    let third_person = state.mode == CameraMode::ThirdPerson;
    let delta = motion.map_or(Vec2::ZERO, |m| m.delta);

    // A drag starts only on the world, and continues even if it crosses the UI.
    let drag = |button: MouseButton, active: bool, allowed: bool| {
        buttons.as_ref().is_some_and(|b| {
            allowed
                && focused
                && b.pressed(button)
                && (active || b.just_pressed(button) && !ui.over_ui)
        })
    };
    rig.looking = drag(MouseButton::Right, rig.looking, third_person);
    rig.orbiting = drag(MouseButton::Middle, rig.orbiting, !third_person);

    let tp = &config.third_person;
    let free_look = !tp.mouse_look_requires_button && focused && !ui.over_ui;
    if third_person && (rig.looking || free_look) {
        (rig.third.yaw, rig.third.pitch) = drag_orbit(
            (rig.third.yaw, rig.third.pitch),
            delta,
            tp.mouse_sensitivity,
            (tp.pitch_min_deg, tp.pitch_max_deg),
        );
    }

    let lock = rig.looking && tp.mouse_look_requires_button;
    if lock != rig.cursor_locked
        && let Some((_, Some(cursor))) = window.as_mut()
    {
        cursor.grab_mode = if lock {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        cursor.visible = !lock;
        rig.cursor_locked = lock;
    }

    let pressed = |key| focused && keys.as_ref().is_some_and(|k| k.pressed(key_code(key)));
    let turning = (
        pressed(controls.keys.rotate_left),
        pressed(controls.keys.rotate_right),
    );
    let (rate, dt) = (config.key_rotate_deg_per_sec, time.delta_secs());
    if third_person {
        rig.third.yaw = key_rotate(rig.third.yaw, turning, rate, dt);
        return;
    }
    rig.iso.yaw = key_rotate(rig.iso.yaw, turning, rate, dt);
    let iso = &config.isometric;
    if rig.orbiting {
        (rig.iso.yaw, rig.iso.pitch) = drag_orbit(
            (rig.iso.yaw, rig.iso.pitch),
            delta,
            iso.orbit_sensitivity,
            (iso.pitch_min_deg, iso.pitch_max_deg),
        );
    }
    if let Some(scroll) = scroll
        && !ui.over_ui
    {
        rig.iso.zoom = zoom_distance(
            rig.iso.zoom,
            scroll_notches(scroll.unit, scroll.delta.y),
            iso.zoom_step_m,
            iso.zoom_min_m,
            iso.zoom_max_m,
        );
    }

    let axis = |positive, negative| {
        keys.as_ref().map_or(0.0, |k| {
            f32::from(k.pressed(key_code(positive))) - f32::from(k.pressed(key_code(negative)))
        })
    };
    let mut pan = Vec2::new(
        axis(controls.keys.move_right, controls.keys.move_left),
        axis(controls.keys.move_forward, controls.keys.move_backward),
    );
    if iso.edge_pan_enabled
        && !ui.over_ui
        && !rig.orbiting
        && let Some((window, _)) = window.as_ref()
        && window.focused
        && let Some(cursor) = window.cursor_position()
    {
        pan += edge_pan_direction(
            cursor,
            Vec2::new(window.width(), window.height()),
            iso.edge_pan_margin_px,
        );
    }
    let step = pan_offset(rig.iso.yaw, pan, iso.pan_speed, time.delta_secs());
    rig.iso.focus += step;
}

/// Advances the transition and writes the camera transform and [`CameraState`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn drive_camera(
    time: Res<Time>,
    settings: Res<ClientSettings>,
    session: Res<GameSession>,
    terrain: Option<Res<ActiveTerrainState>>,
    spatial: Option<SpatialQuery>,
    mut state: ResMut<CameraState>,
    mut rig: ResMut<CameraRig>,
    mut cameras: Query<&mut Transform, With<MainCamera>>,
) {
    let config = &settings.0.camera;
    let dt = time.delta_secs();
    let sampler = terrain.as_ref().and_then(|t| t.sampler.as_deref());
    let spatial = spatial.as_ref();

    if state.mode == CameraMode::Isometric {
        let ground = ClientMovementWorld {
            sampler,
            spatial,
            nav: None,
        };
        let focus = rig.iso.focus;
        if let Some(height) = ground.ground_height(focus.x, focus.z, focus.y) {
            rig.iso.focus.y = height;
        }
    }

    let feet = lead_pose(&session).map_or(rig.iso.focus, |(feet, _)| feet);
    let third = rig.third.update(&config.third_person, feet, spatial, dt);
    rig.progress = step_progress(rig.progress, state.mode, config.transition_secs, dt);
    let weight = ease(rig.progress);
    let pose = blend_pose(third, rig.iso.pose(), weight);

    let position = pose.position();
    let low = config.third_person.collision_radius_m;
    let position = clamp_above_ground(
        position,
        sampler.map(|s| s.sample_height(position.x, position.z)),
        low + (ISOMETRIC_GROUND_MARGIN_M - low) * weight,
    );

    for mut transform in &mut cameras {
        *transform = Transform::from_translation(position).looking_at(pose.pivot, Vec3::Y);
    }
    state.yaw = pose.yaw;
    state.focus = pose.pivot;
}
