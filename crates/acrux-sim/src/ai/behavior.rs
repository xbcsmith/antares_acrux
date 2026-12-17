// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Decision helpers for the Wander, Patrol, and Schedule behaviors.

use crate::movement::{MovementWorld, PathOutcome};
use acrux_domain::ai::{RouteMode, ScheduleEntry};
use acrux_domain::types::{TimeOfDay, WorldPos};
use rand::RngExt;
use rand_chacha::ChaCha8Rng;

const WANDER_ATTEMPTS: u32 = 8;
const MIN_WANDER_STEP_M: f32 = 0.5;

/// A random reachable point within `radius_m` of `home`, if one is found.
pub(crate) fn wander_destination(
    world: &dyn MovementWorld,
    rng: &mut ChaCha8Rng,
    from: WorldPos,
    home: WorldPos,
    radius_m: f32,
) -> Option<WorldPos> {
    (0..WANDER_ATTEMPTS).find_map(|_| {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        // The square root spreads points evenly over the disc.
        let distance = radius_m * rng.random_range(0.0_f32..1.0).sqrt();
        let candidate = WorldPos::from_xyz(
            home.x() + angle.sin() * distance,
            home.y(),
            home.z() + angle.cos() * distance,
        );
        let point = world.project_to_nav(candidate)?;
        let usable = point.distance_xz(home) <= radius_m
            && point.distance_xz(from) >= MIN_WANDER_STEP_M
            && world.find_path(from, point) != PathOutcome::Unreachable;
        usable.then_some(point)
    })
}

/// Position along a patrol route.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PatrolCursor {
    pub(crate) index: usize,
    backward: bool,
    pub(crate) finished: bool,
}

impl PatrolCursor {
    /// Moves on to the next of `len` waypoints.
    pub(crate) fn advance(&mut self, len: usize, mode: RouteMode) {
        if len == 0 {
            return;
        }
        match mode {
            RouteMode::Loop => self.index = (self.index + 1) % len,
            RouteMode::Once => {
                if self.index + 1 < len {
                    self.index += 1;
                } else {
                    self.finished = true;
                }
            }
            RouteMode::PingPong => {
                if len == 1 {
                    return;
                }
                if self.index + 1 >= len {
                    self.backward = true;
                } else if self.index == 0 {
                    self.backward = false;
                }
                self.index = if self.backward {
                    self.index - 1
                } else {
                    self.index + 1
                };
            }
        }
    }
}

const DAY: [TimeOfDay; 6] = [
    TimeOfDay::Dawn,
    TimeOfDay::Morning,
    TimeOfDay::Afternoon,
    TimeOfDay::Dusk,
    TimeOfDay::Evening,
    TimeOfDay::Night,
];

/// The entry in force at `now`: its own, or the most recent earlier one,
/// wrapping around midnight.
pub(crate) fn schedule_entry(entries: &[ScheduleEntry], now: TimeOfDay) -> Option<&ScheduleEntry> {
    let current = DAY.iter().position(|period| *period == now)?;
    (0..DAY.len()).find_map(|back| {
        let period = DAY[(current + DAY.len() - back) % DAY.len()];
        entries.iter().find(|entry| entry.time == period)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::FlatGround;
    use acrux_domain::models::AnimationAction;
    use acrux_domain::types::ContentId;
    use rand::SeedableRng;

    #[test]
    fn test_wander_destination_stays_within_radius() {
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let home = WorldPos::from_xyz(10.0, 1.0, -4.0);
        for _ in 0..200 {
            let point = wander_destination(&FlatGround, &mut rng, home, home, 5.0);
            assert!(point.is_none_or(|p| p.distance_xz(home) <= 5.0));
        }
    }

    #[test]
    fn test_patrol_cursor_progression_per_route_mode() {
        let cases = [
            (RouteMode::Loop, [1, 2, 0, 1, 2, 0], false),
            (RouteMode::PingPong, [1, 2, 1, 0, 1, 2], false),
            (RouteMode::Once, [1, 2, 2, 2, 2, 2], true),
        ];
        for (mode, expected, finished) in cases {
            let mut cursor = PatrolCursor::default();
            let visited = expected.map(|_| {
                cursor.advance(3, mode);
                cursor.index
            });
            assert_eq!(visited, expected, "{mode:?}");
            assert_eq!(cursor.finished, finished, "{mode:?}");
        }
    }

    #[test]
    fn test_schedule_entry_keeps_previous_period_across_midnight() {
        let entry = |time, name: &str| {
            let Ok(waypoint_id) = ContentId::new(name) else {
                panic!("valid id");
            };
            ScheduleEntry {
                time,
                waypoint_id,
                animation: AnimationAction::Idle,
            }
        };
        let entries = [
            entry(TimeOfDay::Morning, "stall"),
            entry(TimeOfDay::Dusk, "tavern"),
        ];
        let cases = [
            (TimeOfDay::Morning, "stall"),
            (TimeOfDay::Afternoon, "stall"),
            (TimeOfDay::Dusk, "tavern"),
            (TimeOfDay::Night, "tavern"),
            (TimeOfDay::Dawn, "tavern"),
        ];
        for (now, expected) in cases {
            let got = schedule_entry(&entries, now).map(|e| e.waypoint_id.as_str());
            assert_eq!(got, Some(expected), "{now:?}");
        }
    }
}
