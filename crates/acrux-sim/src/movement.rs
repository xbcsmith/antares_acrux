// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Host-provided world queries and ground-clamped stepping.

use acrux_domain::types::{EntityUid, WorldPos};

/// Result of asking the host for a walkable route.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_sim::{FlatGround, MovementWorld, PathOutcome};
///
/// let route = FlatGround.find_path(WorldPos::ZERO, WorldPos::ZERO);
/// assert_eq!(route, PathOutcome::NoNavigation);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum PathOutcome {
    /// Waypoints to visit in order, ending at the destination (start excluded).
    Path(Vec<WorldPos>),
    /// Navigation covers both points but no route connects them.
    Unreachable,
    /// No navigation data here; walk straight and rely on collision.
    NoNavigation,
}

/// Host-provided collision, ground, navigation, and sight queries.
///
/// Only [`MovementWorld::resolve_step`] is required; the defaults describe an
/// open world with no navigation mesh.
pub trait MovementWorld {
    /// Attempts one short horizontal step from `from` toward `(to_x, to_z)`.
    ///
    /// Returns the ground-clamped destination, or `None` when the step is
    /// blocked by an obstacle or leads off walkable ground.
    fn resolve_step(&self, from: WorldPos, to_x: f32, to_z: f32) -> Option<WorldPos>;

    /// `false` while navigation data is still being built; ambient AI waits.
    fn navigation_ready(&self) -> bool {
        true
    }

    /// A walkable route from `from` to `to`.
    fn find_path(&self, _from: WorldPos, _to: WorldPos) -> PathOutcome {
        PathOutcome::NoNavigation
    }

    /// Nearest walkable point to `point`, or `None` when there is none nearby.
    /// Hosts without navigation data return `point` unchanged.
    fn project_to_nav(&self, point: WorldPos) -> Option<WorldPos> {
        Some(point)
    }

    /// Whether nothing solid blocks the segment between two eye positions.
    fn has_line_of_sight(&self, _from_eye: WorldPos, _to_eye: WorldPos) -> bool {
        true
    }

    /// How much cover a target body gives against an observer's eye.
    ///
    /// The default casts eight rays through [`MovementWorld::has_line_of_sight`]
    /// at the target's silhouette; a host with a physics engine can override it.
    fn cover_level(
        &self,
        observer_eye: WorldPos,
        target_feet: WorldPos,
        radius_m: f32,
        height_m: f32,
    ) -> acrux_domain::combat::cover::CoverLevel {
        use acrux_domain::combat::cover::{CoverLevel, cover_sample_points};
        let points = cover_sample_points(observer_eye, target_feet, radius_m, height_m);
        let visible = points
            .iter()
            .filter(|point| self.has_line_of_sight(observer_eye, **point))
            .count();
        CoverLevel::from_visibility(visible, points.len())
    }

    /// Crowd-avoidance velocity (m/s) for an agent, when a steering system is
    /// moving it. `None` means follow the path directly.
    fn steering_velocity(&self, _uid: EntityUid) -> Option<[f32; 3]> {
        None
    }
}

/// A [`MovementWorld`] with no obstacles that keeps the current height.
#[derive(Debug, Clone, Copy, Default)]
pub struct FlatGround;

impl MovementWorld for FlatGround {
    fn resolve_step(&self, from: WorldPos, to_x: f32, to_z: f32) -> Option<WorldPos> {
        Some(WorldPos::from_xyz(to_x, from.y(), to_z))
    }
}

/// Moves up to `max_distance` toward `(x, z)`, sliding along one axis when the
/// direct step is blocked. Returns `None` if no progress is possible.
pub(crate) fn step_toward(
    world: &dyn MovementWorld,
    from: WorldPos,
    x: f32,
    z: f32,
    max_distance: f32,
) -> Option<WorldPos> {
    let (dx, dz) = (x - from.x(), z - from.z());
    let length = dx.hypot(dz);
    if length <= f32::EPSILON || max_distance <= 0.0 {
        return None;
    }
    let scale = max_distance.min(length) / length;
    let (sx, sz) = (dx * scale, dz * scale);

    world
        .resolve_step(from, from.x() + sx, from.z() + sz)
        .or_else(|| {
            (sx.abs() > 1e-4)
                .then(|| world.resolve_step(from, from.x() + sx, from.z()))
                .flatten()
        })
        .or_else(|| {
            (sz.abs() > 1e-4)
                .then(|| world.resolve_step(from, from.x(), from.z() + sz))
                .flatten()
        })
}

const MOVEMENT_SUBSTEP_M: f32 = 0.2;

/// Moves up to `distance` in short sub-steps so thin walls cannot be skipped.
pub(crate) fn walk(
    world: &dyn MovementWorld,
    from: WorldPos,
    x: f32,
    z: f32,
    distance: f32,
) -> Option<WorldPos> {
    let mut position = from;
    let mut remaining = distance;
    while remaining > 1e-5 {
        let step = remaining.min(MOVEMENT_SUBSTEP_M);
        let Some(next) = step_toward(world, position, x, z, step) else {
            break;
        };
        position = next;
        remaining -= step;
    }
    (position != from).then_some(position)
}

/// Yaw in radians (`0` faces `+Z`) pointing from `from` toward `to`.
pub(crate) fn yaw_toward(from: WorldPos, to: WorldPos) -> Option<f32> {
    let (dx, dz) = (to.x() - from.x(), to.z() - from.z());
    (dx.hypot(dz) > 1e-4).then(|| dx.atan2(dz))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct WallAtX(f32);

    impl MovementWorld for WallAtX {
        fn resolve_step(&self, from: WorldPos, to_x: f32, to_z: f32) -> Option<WorldPos> {
            (to_x <= self.0).then(|| WorldPos::from_xyz(to_x, from.y(), to_z))
        }
    }

    #[test]
    fn test_step_toward_does_not_overshoot() {
        let next = step_toward(&FlatGround, WorldPos::ZERO, 1.0, 0.0, 5.0);
        assert_eq!(next, Some(WorldPos::from_xyz(1.0, 0.0, 0.0)));
    }

    #[test]
    fn test_step_toward_slides_along_wall() {
        let next = step_toward(&WallAtX(0.0), WorldPos::ZERO, 3.0, 3.0, 1.0);
        assert!(next.is_some_and(|p| p.x() == 0.0 && p.z() > 0.0));
    }

    #[test]
    fn test_step_toward_blocked_head_on_returns_none() {
        assert_eq!(
            step_toward(&WallAtX(0.0), WorldPos::ZERO, 3.0, 0.0, 1.0),
            None
        );
    }

    #[test]
    fn test_yaw_toward_cardinal_directions() {
        let east = yaw_toward(WorldPos::ZERO, WorldPos::from_xyz(1.0, 0.0, 0.0));
        assert!(east.is_some_and(|y| (y - std::f32::consts::FRAC_PI_2).abs() < 1e-5));
        assert_eq!(yaw_toward(WorldPos::ZERO, WorldPos::ZERO), None);
    }
}
