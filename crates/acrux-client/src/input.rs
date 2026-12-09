// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Keyboard, mouse, and 3D picking input.
//!
//! Nothing here mutates domain state. Input only writes
//! [`SimCommand`](crate::session::SimCommand) and
//! [`SnapCameraToLead`](crate::session::SnapCameraToLead) messages and the
//! [`HoverState`](crate::session::HoverState) resource.
//!
//! Picking casts the cursor ray from the [`MainCamera`](crate::session::MainCamera)
//! with Bevy's `MeshRayCast`. Entities with `Pickable::is_hoverable == false`
//! are skipped, and geometry faded by the camera cutaway is click-through
//! whenever something lies behind it.

mod click;
pub(crate) mod formation;
mod hover;
mod keyboard;
mod movement;
mod picking;
#[cfg(test)]
mod tests;

pub use click::{ClickAction, DRAG_THRESHOLD_PX, DestinationMarker, classify_click};
pub use hover::hover_label;
pub use keyboard::DoubleTap;
pub use movement::{camera_relative_direction, screen_right};
pub use picking::{MIN_GROUND_NORMAL_Y, PointerProbe, PointerTarget, is_ground_normal};

use crate::session::AcruxSet;
use bevy::gizmos::config::GizmoConfigStore;
use bevy::input::keyboard::KeyboardFocusLost;
use bevy::prelude::*;
use bevy::window::WindowFocused;

/// Keyboard, mouse, and 3D picking input.
///
/// Works headlessly: systems whose engine resources are missing (keyboard,
/// mouse, mesh assets, gizmos) are skipped.
pub struct GameInputPlugin;

impl Plugin for GameInputPlugin {
    fn build(&self, app: &mut App) {
        crate::session::ensure_session(app);
        app.add_message::<WindowFocused>()
            .add_message::<KeyboardFocusLost>()
            .init_resource::<PointerProbe>()
            .init_resource::<DestinationMarker>()
            .add_systems(
                Update,
                (
                    (
                        keyboard::switch_lead,
                        keyboard::cancel_orders,
                        formation::party_orders,
                        movement::steer_lead,
                    )
                        .chain()
                        .run_if(resource_exists::<ButtonInput<KeyCode>>),
                    (
                        picking::ignore_decorative_meshes,
                        picking::probe_pointer.run_if(resource_exists::<Assets<Mesh>>),
                        hover::update_hover,
                        click::handle_clicks
                            .run_if(resource_exists::<ButtonInput<MouseButton>>)
                            .run_if(crate::combat::not_in_combat),
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(AcruxSet::Input),
            )
            .add_systems(
                Update,
                (
                    hover::update_cursor_icon,
                    click::update_destination_marker,
                    (hover::draw_hover_outline, click::draw_destination_marker)
                        .run_if(resource_exists::<GizmoConfigStore>),
                )
                    .chain()
                    .in_set(AcruxSet::Present),
            );
    }
}
