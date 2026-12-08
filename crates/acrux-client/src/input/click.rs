// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Left-click orders and the destination marker.

use super::picking::{PointerProbe, PointerTarget};
use crate::session::{CameraState, SimCommand, SimEvent, UiPointerState};
use acrux_domain::config::CameraMode;
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_protocol::{GameCommand, GameEvent};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use std::f32::consts::FRAC_PI_2;

/// Cursor travel in logical pixels beyond which a press is a drag, not a click.
pub const DRAG_THRESHOLD_PX: f32 = 6.0;

const MARKER_SECS: f32 = 1.2;
const MARKER_RADIUS_M: f32 = 0.5;
const MARKER_LIFT_M: f32 = 0.05;

/// What a left click means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClickAction {
    /// Use the object, approaching it first when needed.
    Interact(EntityUid),
    /// Walk the party to this point.
    MoveTo(Vec3),
    /// Do nothing.
    Ignore,
}

/// Decides what a completed left click does.
///
/// # Arguments
///
/// * `mode` - Active camera mode; ground orders exist only in Isometric
/// * `over_ui` - The press or release was over the interface
/// * `dragged` - The cursor travelled past [`DRAG_THRESHOLD_PX`]
/// * `target` - What was under the cursor on release
///
/// # Examples
///
/// ```
/// use acrux_client::input::{ClickAction, PointerTarget, classify_click};
/// use acrux_domain::config::CameraMode;
/// use bevy::math::Vec3;
///
/// let ground = PointerTarget::Ground(Vec3::X);
/// let action = classify_click(CameraMode::Isometric, false, false, ground);
/// assert_eq!(action, ClickAction::MoveTo(Vec3::X));
/// let action = classify_click(CameraMode::ThirdPerson, false, false, ground);
/// assert_eq!(action, ClickAction::Ignore);
/// ```
#[must_use]
pub fn classify_click(
    mode: CameraMode,
    over_ui: bool,
    dragged: bool,
    target: PointerTarget,
) -> ClickAction {
    if over_ui || dragged {
        return ClickAction::Ignore;
    }
    match target {
        PointerTarget::Interactable { uid, .. } => ClickAction::Interact(uid),
        PointerTarget::Ground(point) if mode == CameraMode::Isometric => ClickAction::MoveTo(point),
        _ => ClickAction::Ignore,
    }
}

/// A left button press that has not been released yet.
#[derive(Debug, Clone, Copy)]
pub(super) struct Press {
    start: Option<Vec2>,
    over_ui: bool,
    dragged: bool,
}

/// Turns left clicks into [`GameCommand`]s.
pub(super) fn handle_clicks(
    buttons: Res<ButtonInput<MouseButton>>,
    ui: Res<UiPointerState>,
    camera: Res<CameraState>,
    probe: Res<PointerProbe>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut press: Local<Option<Press>>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if buttons.just_pressed(MouseButton::Left) {
        *press = Some(Press {
            start: cursor,
            over_ui: ui.over_ui,
            dragged: false,
        });
    }
    let Some(current) = press.as_mut() else {
        return;
    };
    if let (Some(start), Some(now)) = (current.start, cursor) {
        current.dragged |= start.distance(now) > DRAG_THRESHOLD_PX;
    }
    if !buttons.just_released(MouseButton::Left) {
        // A release swallowed by the window system leaves no click behind.
        if !buttons.pressed(MouseButton::Left) {
            *press = None;
        }
        return;
    }
    let action = classify_click(
        camera.mode,
        current.over_ui || ui.over_ui,
        current.dragged,
        probe.0,
    );
    *press = None;
    let command = match action {
        ClickAction::Interact(target_uid) => GameCommand::Interact { target_uid },
        ClickAction::MoveTo(point) => GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(point.x, point.y, point.z),
        },
        ClickAction::Ignore => return,
    };
    commands_out.write(SimCommand(command));
}

/// Short-lived marker shown where the party was ordered to go.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct DestinationMarker {
    /// Ordered destination while the marker is visible.
    pub point: Option<Vec3>,
    /// Seconds until the marker disappears.
    pub remaining_secs: f32,
}

/// Shows the marker for accepted move orders and expires it.
pub(super) fn update_destination_marker(
    time: Res<Time>,
    mut events: MessageReader<SimEvent>,
    mut marker: ResMut<DestinationMarker>,
) {
    if marker.point.is_some() {
        marker.remaining_secs -= time.delta_secs();
        if marker.remaining_secs <= 0.0 {
            marker.point = None;
        }
    }
    for event in events.read() {
        match &event.0 {
            GameEvent::MoveOrdered { target } => {
                marker.point = Some(Vec3::from_array(target.to_array()));
                marker.remaining_secs = MARKER_SECS;
            }
            GameEvent::AreaLoaded { .. } => marker.point = None,
            _ => {}
        }
    }
}

/// Draws the destination marker as a shrinking ground ring.
pub(super) fn draw_destination_marker(marker: Res<DestinationMarker>, mut gizmos: Gizmos) {
    let Some(point) = marker.point else {
        return;
    };
    let fraction = (marker.remaining_secs / MARKER_SECS).clamp(0.0, 1.0);
    let center = point + Vec3::Y * MARKER_LIFT_M;
    let flat = Quat::from_rotation_x(FRAC_PI_2);
    let color = Color::srgb(0.3, 1.0, 0.4);
    gizmos.circle(
        Isometry3d::new(center, flat),
        MARKER_RADIUS_M * (0.4 + 0.6 * fraction),
        color,
    );
    gizmos.circle(Isometry3d::new(center, flat), 0.08, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interactable(uid: EntityUid) -> PointerTarget {
        PointerTarget::Interactable {
            entity: Entity::PLACEHOLDER,
            uid,
        }
    }

    #[test]
    fn test_classify_click_interactable_in_either_mode() {
        let uid = EntityUid::new();
        for mode in [CameraMode::ThirdPerson, CameraMode::Isometric] {
            assert_eq!(
                classify_click(mode, false, false, interactable(uid)),
                ClickAction::Interact(uid)
            );
        }
    }

    #[test]
    fn test_classify_click_over_ui_or_drag_is_ignored() {
        let targets = [
            interactable(EntityUid::new()),
            PointerTarget::Ground(Vec3::ONE),
        ];
        for target in targets {
            for (over_ui, dragged) in [(true, false), (false, true), (true, true)] {
                assert_eq!(
                    classify_click(CameraMode::Isometric, over_ui, dragged, target),
                    ClickAction::Ignore
                );
            }
        }
    }

    #[test]
    fn test_classify_click_non_ground_hits_are_ignored() {
        for target in [PointerTarget::Nothing, PointerTarget::Obstacle] {
            assert_eq!(
                classify_click(CameraMode::Isometric, false, false, target),
                ClickAction::Ignore
            );
        }
    }
}
