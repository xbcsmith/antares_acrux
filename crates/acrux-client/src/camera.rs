// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Third-Person and Isometric Tactical cameras.
//!
//! One [`MainCamera`](crate::session::MainCamera) serves both modes. It follows
//! [`CameraState::mode`](crate::session::CameraState), which the configured
//! toggle key flips, and publishes the view heading and focus point back into
//! [`CameraState`](crate::session::CameraState) every frame.

/// Alpha cutaway of geometry hiding the party.
pub mod cutaway;
/// Isometric Tactical pan, zoom, and orbit math.
pub mod isometric;
/// Orbit-camera math shared by both modes.
pub mod orbit;
mod systems;
#[cfg(test)]
mod tests;
/// Third-Person spring arm.
pub mod third_person;
/// Interpolation between the two modes.
pub mod transition;

use crate::building_material::BuildingWeatheringMaterial;
use crate::foliage_material::FoliageWindMaterial;
use crate::session::{AcruxSet, ensure_session};
use bevy::prelude::*;

/// Third-Person and Isometric Tactical cameras.
///
/// Spawns the gameplay camera, so applications must not spawn another
/// [`Camera3d`].
///
/// # Examples
///
/// ```
/// use acrux_client::camera::DualCameraPlugin;
/// use acrux_client::session::MainCamera;
/// use bevy::prelude::*;
///
/// let mut app = App::new();
/// app.add_plugins((MinimalPlugins, DualCameraPlugin));
/// app.update();
/// let cameras = app.world_mut().query::<&MainCamera>().iter(app.world()).count();
/// assert_eq!(cameras, 1);
/// ```
pub struct DualCameraPlugin;

impl Plugin for DualCameraPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<cutaway::CutawayCache<StandardMaterial>>()
            .init_resource::<cutaway::CutawayCache<FoliageWindMaterial>>()
            .init_resource::<cutaway::CutawayCache<BuildingWeatheringMaterial>>()
            .add_systems(Startup, systems::spawn_camera)
            .add_systems(
                Update,
                (
                    (
                        systems::sync_rig,
                        systems::apply_controls,
                        systems::drive_camera,
                    )
                        .chain()
                        .in_set(AcruxSet::Camera),
                    cutaway::update_cutaway.in_set(AcruxSet::Present),
                ),
            );
    }
}
