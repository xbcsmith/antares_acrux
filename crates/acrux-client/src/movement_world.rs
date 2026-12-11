// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! [`MovementWorld`] backed by the terrain sampler, `avian3d` spatial queries,
//! and the live navigation mesh.

use crate::session::WorldLayer;
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_sim::{MovementWorld, PathOutcome};
use acrux_terrain::TerrainSampler;
use avian3d::prelude::{Collider, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

/// Highest ledge a character steps up or down without being blocked.
pub const MAX_STEP_HEIGHT_M: f32 = 0.45;
const BODY_RADIUS_M: f32 = 0.3;
const CHEST_HEIGHT_M: f32 = 0.9;
/// How far past the navigation mesh edge a step may land.
const NAV_EDGE_TOLERANCE_M: f32 = 0.3;

/// Navigation mesh and crowd steering answers, as the client sees them.
///
/// [`crate::navigation::LiveNavigation`] implements it over `acrux-nav`.
pub trait NavSource {
    /// Whether the area's mesh has finished its first bake.
    fn has_settled(&self) -> bool;
    /// Whether the tile under `point` has been baked.
    fn covers(&self, point: WorldPos) -> bool;
    /// Nearest walkable point near `point`.
    fn project(&self, point: WorldPos) -> Option<WorldPos>;
    /// Waypoints from `from` to `to`, or `None` when no route connects them.
    fn find_path(&self, from: WorldPos, to: WorldPos) -> Option<Vec<WorldPos>>;
    /// Crowd-avoidance velocity of a moving agent.
    fn steering(&self, uid: EntityUid) -> Option<[f32; 3]>;
}

/// Ground, obstacle, navigation, and sight queries for the simulation.
///
/// Outdoors the ground comes from the deterministic terrain sampler, so members
/// outside the streamed chunks still follow the hills. Indoors it comes from a
/// downward ray against floor colliders; no floor means the step is refused.
pub struct ClientMovementWorld<'a, 'w, 's> {
    /// Outdoor height source, `None` indoors.
    pub sampler: Option<&'a TerrainSampler>,
    /// Physics queries, `None` when physics is not running (headless tests).
    pub spatial: Option<&'a SpatialQuery<'w, 's>>,
    /// Navigation mesh, `None` without `acrux-nav`'s plugins.
    pub nav: Option<&'a dyn NavSource>,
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
    /// let world = ClientMovementWorld { sampler: None, spatial: None, nav: None };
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

    /// Whether `point` is on the navigation mesh, or the mesh has nothing to
    /// say about it.
    fn on_nav(&self, point: WorldPos) -> bool {
        self.nav.is_none_or(|nav| {
            !nav.covers(point)
                || nav
                    .project(point)
                    .is_some_and(|p| p.distance_xz(point) <= NAV_EDGE_TOLERANCE_M)
        })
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
        let next = WorldPos::from_xyz(to_x, y, to_z);
        // Companions path on the mesh, so nobody may walk where it does not
        // go. Someone already off it is free to walk back.
        (self.on_nav(next) || !self.on_nav(from)).then_some(next)
    }

    fn navigation_ready(&self) -> bool {
        self.nav.is_none_or(NavSource::has_settled)
    }

    fn find_path(&self, from: WorldPos, to: WorldPos) -> PathOutcome {
        match self.nav {
            Some(nav) if nav.covers(from) && nav.covers(to) => nav
                .find_path(from, to)
                .map_or(PathOutcome::Unreachable, PathOutcome::Path),
            _ => PathOutcome::NoNavigation,
        }
    }

    fn project_to_nav(&self, point: WorldPos) -> Option<WorldPos> {
        match self.nav {
            Some(nav) if nav.covers(point) => nav.project(point),
            _ => Some(point),
        }
    }

    fn has_line_of_sight(&self, from_eye: WorldPos, to_eye: WorldPos) -> bool {
        let Some(spatial) = self.spatial else {
            return true;
        };
        let from = Vec3::from_array(from_eye.to_array());
        let delta = Vec3::from_array(to_eye.to_array()) - from;
        let Ok(direction) = Dir3::new(delta) else {
            return true;
        };
        spatial
            .cast_ray(
                from,
                direction,
                delta.length(),
                true,
                &SpatialQueryFilter::from_mask(WorldLayer::World),
            )
            .is_none()
    }

    fn steering_velocity(&self, uid: EntityUid) -> Option<[f32; 3]> {
        self.nav?.steering(uid)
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
            nav: None,
        };
        let next = world.resolve_step(WorldPos::from_xyz(0.0, 3.0, 0.0), 1.0, 2.0);
        assert_eq!(next, Some(WorldPos::from_xyz(1.0, 3.0, 2.0)));
    }

    /// Baked for `x < 10`, with walkable ground only where `x < 5`.
    struct HalfBaked;

    impl NavSource for HalfBaked {
        fn has_settled(&self) -> bool {
            true
        }
        fn covers(&self, point: WorldPos) -> bool {
            point.x() < 10.0
        }
        fn project(&self, point: WorldPos) -> Option<WorldPos> {
            (point.x() < 5.0).then_some(point)
        }
        fn find_path(&self, _from: WorldPos, to: WorldPos) -> Option<Vec<WorldPos>> {
            (to.x() < 5.0).then(|| vec![to])
        }
        fn steering(&self, _uid: EntityUid) -> Option<[f32; 3]> {
            None
        }
    }

    #[test]
    fn test_resolve_step_with_navigation_stays_on_the_mesh() {
        let world = ClientMovementWorld {
            sampler: None,
            spatial: None,
            nav: Some(&HalfBaked),
        };
        // (from x, to x, allowed): the mesh ends at 5 and is baked up to 10.
        for (from, to, allowed) in [
            (4.0, 4.5, true),
            (4.9, 5.5, false),
            (7.0, 8.0, true),
            (11.0, 12.0, true),
        ] {
            let step = world.resolve_step(WorldPos::from_xyz(from, 0.0, 0.0), to, 0.0);
            assert_eq!(step.is_some(), allowed, "{from} -> {to}");
        }
    }

    #[test]
    fn test_navigation_answers_depend_on_baked_coverage() {
        let world = ClientMovementWorld {
            sampler: None,
            spatial: None,
            nav: Some(&HalfBaked),
        };
        let at = |x| WorldPos::from_xyz(x, 0.0, 0.0);
        let cases = [
            (1.0, PathOutcome::Path(vec![at(1.0)]), Some(at(1.0))),
            (7.0, PathOutcome::Unreachable, None),
            (20.0, PathOutcome::NoNavigation, Some(at(20.0))),
        ];
        for (x, path, projected) in cases {
            assert_eq!(world.find_path(WorldPos::ZERO, at(x)), path, "x {x}");
            assert_eq!(world.project_to_nav(at(x)), projected, "x {x}");
        }
    }
}
