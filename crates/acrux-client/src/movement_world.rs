// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! [`MovementWorld`] backed by the terrain sampler and `avian3d` spatial queries.

use crate::session::WorldLayer;
use acrux_domain::types::WorldPos;
use acrux_sim::MovementWorld;
use acrux_terrain::TerrainSampler;
use avian3d::prelude::{Collider, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

/// Highest ledge a character steps up or down without being blocked.
pub const MAX_STEP_HEIGHT_M: f32 = 0.45;
const BODY_RADIUS_M: f32 = 0.3;
const CHEST_HEIGHT_M: f32 = 0.9;

/// Ground and obstacle queries for party movement.
///
/// Outdoors the ground comes from the deterministic terrain sampler, so members
/// outside the streamed chunks still follow the hills. Indoors it comes from a
/// downward ray against floor colliders; no floor means the step is refused.
pub struct ClientMovementWorld<'a, 'w, 's> {
    /// Outdoor height source, `None` indoors.
    pub sampler: Option<&'a TerrainSampler>,
    /// Physics queries, `None` when physics is not running (headless tests).
    pub spatial: Option<&'a SpatialQuery<'w, 's>>,
}

impl ClientMovementWorld<'_, '_, '_> {
    /// Ground height under `(x, z)` for a character currently standing at `from_y`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::movement_world::ClientMovementWorld;
    ///
    /// // With neither terrain nor physics the character keeps its height.
    /// let world = ClientMovementWorld { sampler: None, spatial: None };
    /// assert_eq!(world.ground_height(4.0, -2.0, 3.0), Some(3.0));
    /// ```
    #[must_use]
    pub fn ground_height(&self, x: f32, z: f32, from_y: f32) -> Option<f32> {
        if let Some(sampler) = self.sampler {
            return Some(sampler.sample_height(x, z));
        }
        let Some(spatial) = self.spatial else {
            return Some(from_y);
        };
        let origin = Vec3::new(x, from_y + MAX_STEP_HEIGHT_M, z);
        let hit = spatial.cast_ray(
            origin,
            Dir3::NEG_Y,
            2.0 * MAX_STEP_HEIGHT_M,
            true,
            &SpatialQueryFilter::from_mask(WorldLayer::World),
        )?;
        // Zero distance means the ray started inside solid geometry.
        (hit.distance > 0.0).then_some(origin.y - hit.distance)
    }

    fn is_obstructed(&self, from: Vec3, to: Vec3) -> bool {
        let Some(spatial) = self.spatial else {
            return false;
        };
        let lift = Vec3::Y * CHEST_HEIGHT_M;
        let delta = to - from;
        let Ok(direction) = Dir3::new(delta) else {
            return false;
        };
        let config = ShapeCastConfig {
            max_distance: delta.length(),
            ignore_origin_penetration: true,
            ..default()
        };
        spatial
            .cast_shape(
                &Collider::sphere(BODY_RADIUS_M),
                from + lift,
                Quat::IDENTITY,
                direction,
                &config,
                &SpatialQueryFilter::from_mask(WorldLayer::World),
            )
            .is_some()
    }
}

impl MovementWorld for ClientMovementWorld<'_, '_, '_> {
    fn resolve_step(&self, from: WorldPos, to_x: f32, to_z: f32) -> Option<WorldPos> {
        let y = self.ground_height(to_x, to_z, from.y())?;
        if self.sampler.is_none() && (y - from.y()).abs() > MAX_STEP_HEIGHT_M {
            return None;
        }
        let start = Vec3::from_array(from.to_array());
        if self.is_obstructed(start, Vec3::new(to_x, start.y, to_z)) {
            return None;
        }
        Some(WorldPos::from_xyz(to_x, y, to_z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_step_without_terrain_or_physics_keeps_height() {
        let world = ClientMovementWorld {
            sampler: None,
            spatial: None,
        };
        let next = world.resolve_step(WorldPos::from_xyz(0.0, 3.0, 0.0), 1.0, 2.0);
        assert_eq!(next, Some(WorldPos::from_xyz(1.0, 3.0, 2.0)));
    }
}
