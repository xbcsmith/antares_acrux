// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Camera-relative direct steering of the Lead Character.

use crate::party::PartySpawnState;
use crate::session::{CameraState, ClientSettings, GameSession, SimCommand, SimEvent, key_code};
use acrux_domain::config::CameraMode;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::{GameCommand, GameEvent};
use bevy::input::keyboard::KeyboardFocusLost;
use bevy::prelude::*;
use bevy::window::WindowFocused;

/// Smallest change of a direction component worth telling the simulation about.
const DIRECTION_EPSILON: f32 = 1e-3;

/// Screen-right on the ground plane, as `[x, z]`, for a camera heading `yaw`.
///
/// Forward is `(sin(yaw), cos(yaw))`. In Bevy's right-handed, Y-up world
/// `right = forward x up`, which is `(-cos(yaw), sin(yaw))`.
///
/// # Examples
///
/// ```
/// use acrux_client::input::screen_right;
///
/// // Looking down -Z (Bevy's default camera), right is +X.
/// let [x, z] = screen_right(std::f32::consts::PI);
/// assert!((x - 1.0).abs() < 1e-5 && z.abs() < 1e-5);
/// ```
#[must_use]
pub fn screen_right(yaw: f32) -> [f32; 2] {
    let (sin, cos) = yaw.sin_cos();
    [-cos, sin]
}

/// Projects movement keys through the camera heading into a world `[x, z]`
/// direction of length one, or zero when no net movement is requested.
///
/// # Arguments
///
/// * `yaw` - Camera heading, see [`CameraState::yaw`]
/// * `forward`, `backward`, `left`, `right` - Whether each key is held
///
/// # Examples
///
/// ```
/// use acrux_client::input::camera_relative_direction;
///
/// assert_eq!(camera_relative_direction(0.0, true, false, false, false), [0.0, 1.0]);
/// assert_eq!(camera_relative_direction(0.0, true, true, false, false), [0.0, 0.0]);
/// ```
#[must_use]
pub fn camera_relative_direction(
    yaw: f32,
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
) -> [f32; 2] {
    let axis = |positive: bool, negative: bool| {
        f32::from(u8::from(positive)) - f32::from(u8::from(negative))
    };
    let ahead = axis(forward, backward);
    let side = axis(right, left);
    if ahead == 0.0 && side == 0.0 {
        return [0.0; 2];
    }
    let (sin, cos) = yaw.sin_cos();
    let [right_x, right_z] = screen_right(yaw);
    let direction =
        Vec2::new(sin * ahead + right_x * side, cos * ahead + right_z * side).normalize_or_zero();
    [direction.x, direction.y]
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Steer {
    direction: [f32; 2],
    run: bool,
}

impl Steer {
    fn is_stopped(self) -> bool {
        self.direction == [0.0; 2]
    }

    fn differs_from(self, other: Self) -> bool {
        if self.is_stopped() || other.is_stopped() {
            return self.is_stopped() != other.is_stopped();
        }
        self.run != other.run
            || (self.direction[0] - other.direction[0]).abs() > DIRECTION_EPSILON
            || (self.direction[1] - other.direction[1]).abs() > DIRECTION_EPSILON
    }
}

/// What the simulation was last told, and for whom.
#[derive(Debug, Default)]
pub(super) struct SteerMemory {
    sent: Steer,
    lead: Option<EntityUid>,
    area: Option<ContentId>,
    unfocused: bool,
}

/// Writes [`GameCommand::SteerLead`] whenever the requested steering changes.
#[allow(clippy::too_many_arguments)]
pub(super) fn steer_lead(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    camera: Res<CameraState>,
    session: Res<GameSession>,
    spawn: Option<Res<PartySpawnState>>,
    mut focus: MessageReader<WindowFocused>,
    mut focus_lost: MessageReader<KeyboardFocusLost>,
    mut events: MessageReader<SimEvent>,
    mut memory: Local<SteerMemory>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    for change in focus.read() {
        memory.unfocused = !change.focused;
    }
    let lost_keyboard = focus_lost.read().count() > 0;

    // The simulation drops steering on lead change, area load, and interaction,
    // so held keys have to be sent again afterwards.
    let lead = session.0.party().map(|p| p.lead_member_uid());
    let area = spawn.and_then(|s| s.spawned_area.clone());
    let interacted = events
        .read()
        .filter(|e| matches!(e.0, GameEvent::Interacted { .. }))
        .count()
        > 0;
    if lead != memory.lead || area != memory.area || interacted {
        memory.sent = Steer::default();
        memory.lead = lead;
        memory.area = area;
    }

    let controls = &settings.0.controls;
    let held = |key| keys.pressed(key_code(key));
    let direction = if camera.mode == CameraMode::ThirdPerson && !memory.unfocused && !lost_keyboard
    {
        camera_relative_direction(
            camera.yaw,
            held(controls.keys.move_forward),
            held(controls.keys.move_backward),
            held(controls.keys.move_left),
            held(controls.keys.move_right),
        )
    } else {
        [0.0; 2]
    };
    let desired = Steer {
        direction,
        run: direction != [0.0; 2] && !held(controls.keys.walk_modifier),
    };

    if desired.differs_from(memory.sent) {
        memory.sent = desired;
        commands_out.write(SimCommand(GameCommand::SteerLead {
            direction: desired.direction,
            run: desired.run,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    const YAWS: [f32; 7] = [0.0, FRAC_PI_4, FRAC_PI_2, PI, -FRAC_PI_2, 2.3, -5.9];

    fn assert_close(actual: [f32; 2], expected: Vec2) {
        let actual = Vec2::from_array(actual);
        assert!(
            actual.distance(expected) < 1e-5,
            "{actual} is not {expected}"
        );
    }

    /// Ground-plane forward and right of a real Bevy camera heading `yaw`.
    fn bevy_camera_axes(yaw: f32) -> (Vec2, Vec2) {
        let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let camera = Transform::IDENTITY.looking_to(forward, Vec3::Y);
        let flat = |v: Dir3| Vec2::new(v.x, v.z);
        (flat(camera.forward()), flat(camera.right()))
    }

    #[test]
    fn test_camera_relative_direction_four_keys_match_bevy_camera_axes() {
        for yaw in YAWS {
            let (forward, right) = bevy_camera_axes(yaw);
            assert_close(
                camera_relative_direction(yaw, true, false, false, false),
                forward,
            );
            assert_close(
                camera_relative_direction(yaw, false, true, false, false),
                -forward,
            );
            assert_close(
                camera_relative_direction(yaw, false, false, true, false),
                -right,
            );
            assert_close(
                camera_relative_direction(yaw, false, false, false, true),
                right,
            );
        }
    }

    #[test]
    fn test_camera_relative_direction_diagonals_are_normalized() {
        for yaw in YAWS {
            let (forward, right) = bevy_camera_axes(yaw);
            for (ahead, side) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let direction = camera_relative_direction(
                    yaw,
                    ahead > 0.0,
                    ahead < 0.0,
                    side < 0.0,
                    side > 0.0,
                );
                assert_close(direction, (forward * ahead + right * side).normalize());
            }
        }
    }

    #[test]
    fn test_camera_relative_direction_opposite_keys_cancel() {
        for yaw in YAWS {
            assert_eq!(
                camera_relative_direction(yaw, true, true, false, false),
                [0.0; 2]
            );
            assert_eq!(
                camera_relative_direction(yaw, false, false, true, true),
                [0.0; 2]
            );
            assert_eq!(
                camera_relative_direction(yaw, true, true, true, true),
                [0.0; 2]
            );
            let (forward, _) = bevy_camera_axes(yaw);
            assert_close(
                camera_relative_direction(yaw, true, false, true, true),
                forward,
            );
        }
    }

    #[test]
    fn test_steer_differs_ignores_run_flag_while_stopped() {
        let stopped = Steer::default();
        let stopped_running = Steer {
            run: true,
            ..stopped
        };
        assert!(!stopped.differs_from(stopped_running));
        let walking = Steer {
            direction: [0.0, 1.0],
            run: false,
        };
        assert!(walking.differs_from(stopped));
        assert!(walking.differs_from(Steer {
            run: true,
            ..walking
        }));
        assert!(!walking.differs_from(walking));
    }
}
