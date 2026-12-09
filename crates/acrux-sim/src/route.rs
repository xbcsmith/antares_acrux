// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Path following shared by party members and ambient actors.

use crate::movement::{MovementWorld, PathOutcome, walk, yaw_toward};
use acrux_domain::types::{EntityUid, WorldPos};
use std::collections::VecDeque;

/// Seconds without progress before a route is re-planned.
pub const STUCK_TIMEOUT_SECS: f32 = 2.0;
/// Re-plans attempted before a blocked route is abandoned.
pub const MAX_REPATHS: u8 = 2;

pub(crate) const ARRIVAL_EPSILON_M: f32 = 0.1;
const WAYPOINT_TOLERANCE_M: f32 = 0.15;
/// Displacement that counts as progress for stuck detection.
const PROGRESS_DISTANCE_M: f32 = 0.3;
/// Crowd steering hands over to the path this close to the destination.
const STEERING_HANDOFF_M: f32 = 0.8;
/// Steered walkers making no progress for this long are in an avoidance
/// deadlock.
const STEERING_PATIENCE_SECS: f32 = 0.5;
/// How long a deadlocked walker follows its path regardless of the crowd.
const STEERING_OVERRIDE_SECS: f32 = 1.5;
/// A destination that moves farther than this is re-planned.
const RETARGET_DISTANCE_M: f32 = 0.5;

/// A planned walk to a destination.
#[derive(Debug, Clone)]
pub(crate) struct Route {
    requested: WorldPos,
    waypoints: VecDeque<WorldPos>,
    anchor: Option<WorldPos>,
    steered: bool,
    override_secs: f32,
    pub(crate) stuck_secs: f32,
    pub(crate) repaths: u8,
}

/// Outcome of one [`Route::follow`] tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteStatus {
    Moving,
    Arrived,
    Stuck,
}

fn waypoints_to(
    world: &dyn MovementWorld,
    from: WorldPos,
    to: WorldPos,
) -> Option<VecDeque<WorldPos>> {
    match world.find_path(from, to) {
        PathOutcome::Path(points) if !points.is_empty() => Some(points.into()),
        PathOutcome::Path(_) | PathOutcome::NoNavigation => Some(VecDeque::from([to])),
        PathOutcome::Unreachable => None,
    }
}

impl Route {
    /// Plans a route, or `None` when the destination is unreachable.
    pub(crate) fn plan(world: &dyn MovementWorld, from: WorldPos, to: WorldPos) -> Option<Self> {
        Some(Self {
            requested: to,
            waypoints: waypoints_to(world, from, to)?,
            anchor: None,
            steered: false,
            override_secs: 0.0,
            stuck_secs: 0.0,
            repaths: 0,
        })
    }

    /// Where the route ends.
    pub(crate) fn destination(&self) -> WorldPos {
        self.waypoints.back().copied().unwrap_or(self.requested)
    }

    fn replan(&mut self, world: &dyn MovementWorld, from: WorldPos) -> bool {
        match waypoints_to(world, from, self.requested) {
            Some(waypoints) => {
                self.waypoints = waypoints;
                true
            }
            None => false,
        }
    }

    /// Follows a moving destination, keeping the stuck counters. Returns
    /// `false` when the new destination is unreachable.
    pub(crate) fn retarget(
        &mut self,
        world: &dyn MovementWorld,
        from: WorldPos,
        to: WorldPos,
    ) -> bool {
        if to.distance_xz(self.requested) <= RETARGET_DISTANCE_M {
            return true;
        }
        self.requested = to;
        self.replan(world, from)
    }

    /// Re-plans a stuck route. Returns `false` once it should be abandoned.
    pub(crate) fn recover(&mut self, world: &dyn MovementWorld, from: WorldPos) -> bool {
        if self.repaths >= MAX_REPATHS || !self.replan(world, from) {
            return false;
        }
        self.repaths += 1;
        self.stuck_secs = 0.0;
        true
    }

    /// Walks for `dt` seconds at up to `speed`, updating `position` and `yaw`.
    pub(crate) fn follow(
        &mut self,
        world: &dyn MovementWorld,
        uid: EntityUid,
        position: &mut WorldPos,
        yaw: &mut f32,
        speed: f32,
        dt: f32,
    ) -> RouteStatus {
        let start = *position;
        if self.override_secs > 0.0 {
            self.override_secs -= dt;
        } else if self.steered && self.stuck_secs >= STEERING_PATIENCE_SECS {
            self.override_secs = STEERING_OVERRIDE_SECS;
        }
        let steering = world.steering_velocity(uid).filter(|_| {
            self.override_secs <= 0.0
                && position.distance_xz(self.destination()) > STEERING_HANDOFF_M
        });
        if let Some([vx, _, vz]) = steering {
            self.steered = true;
            let magnitude = vx.hypot(vz);
            if magnitude > 0.05 {
                let distance = magnitude.min(speed) * dt;
                let goal_x = position.x() + vx / magnitude * distance;
                let goal_z = position.z() + vz / magnitude * distance;
                *yaw = vx.atan2(vz);
                if let Some(next) = walk(world, *position, goal_x, goal_z, distance) {
                    *position = next;
                }
            }
        } else {
            // Avoidance may have left the planned path, so plan from here.
            if self.steered {
                self.steered = false;
                if !self.replan(world, *position) {
                    return RouteStatus::Stuck;
                }
            }
            self.walk_waypoints(world, position, yaw, speed * dt);
        }

        if self.waypoints.len() <= 1
            && position.distance_xz(self.destination()) <= ARRIVAL_EPSILON_M
        {
            return RouteStatus::Arrived;
        }
        let anchor = *self.anchor.get_or_insert(start);
        if position.distance_xz(anchor) >= PROGRESS_DISTANCE_M {
            self.anchor = Some(*position);
            self.stuck_secs = 0.0;
            self.repaths = 0;
        } else {
            self.stuck_secs += dt;
        }
        if self.stuck_secs >= STUCK_TIMEOUT_SECS {
            RouteStatus::Stuck
        } else {
            RouteStatus::Moving
        }
    }

    fn walk_waypoints(
        &mut self,
        world: &dyn MovementWorld,
        position: &mut WorldPos,
        yaw: &mut f32,
        mut budget: f32,
    ) {
        while let Some(&next_point) = self.waypoints.front() {
            let distance = position.distance_xz(next_point);
            if distance <= WAYPOINT_TOLERANCE_M && self.waypoints.len() > 1 {
                self.waypoints.pop_front();
                continue;
            }
            if let Some(heading) = yaw_toward(*position, next_point) {
                *yaw = heading;
            }
            let step = budget.min(distance);
            if step <= 1e-5 {
                break;
            }
            let Some(moved) = walk(world, *position, next_point.x(), next_point.z(), step) else {
                break;
            };
            *position = moved;
            budget -= step;
            if position.distance_xz(next_point) > WAYPOINT_TOLERANCE_M {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Routes around a corner and optionally pushes agents sideways.
    struct Corner(Option<[f32; 3]>);

    impl MovementWorld for Corner {
        fn resolve_step(&self, from: WorldPos, x: f32, z: f32) -> Option<WorldPos> {
            Some(WorldPos::from_xyz(x, from.y(), z))
        }
        fn find_path(&self, _from: WorldPos, to: WorldPos) -> PathOutcome {
            PathOutcome::Path(vec![WorldPos::from_xyz(0.0, 0.0, 4.0), to])
        }
        fn steering_velocity(&self, _uid: EntityUid) -> Option<[f32; 3]> {
            self.0
        }
    }

    #[test]
    fn test_follow_visits_waypoints_or_obeys_steering() {
        let end = WorldPos::from_xyz(4.0, 0.0, 4.0);
        // The last case is a crowd deadlock: the path wins after a short wait.
        let cases = [
            (None, 20, [0.0, 2.0]),
            (Some([2.0, 0.0, 0.0]), 20, [2.0, 0.0]),
            (Some([0.0, 0.0, 0.0]), 30, [0.0, 2.0]),
        ];
        for (steering, ticks, [x, z]) in cases {
            let world = Corner(steering);
            let Some(mut route) = Route::plan(&world, WorldPos::ZERO, end) else {
                panic!("route exists");
            };
            let (mut position, mut yaw) = (WorldPos::ZERO, 0.0);
            for _ in 0..ticks {
                route.follow(&world, EntityUid::new(), &mut position, &mut yaw, 2.0, 0.05);
            }
            assert!(
                position.distance_xz(WorldPos::from_xyz(x, 0.0, z)) < 0.15,
                "steering {steering:?}: {position:?}"
            );
        }
    }
}
