// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Sight, hearing, and the Unaware / Suspicious / Hostile awareness ladder.

use crate::movement::MovementWorld;
use acrux_domain::ai::{AlertState, PerceptionProfile};
use acrux_domain::types::{EntityUid, WorldPos};

/// Eye height used for line-of-sight checks.
pub const EYE_HEIGHT_M: f32 = 1.6;
/// Seconds between perception checks of one actor.
pub const PERCEPTION_INTERVAL_SECS: f32 = 0.5;
/// Seconds a hostile actor keeps engaging a target it can no longer sense.
pub const HOSTILE_MEMORY_SECS: f32 = 4.0;
/// Seconds a suspicious actor investigates before giving up.
pub const SUSPICION_SECS: f32 = 6.0;

/// How a target was noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sense {
    Sight,
    Hearing,
}

/// What `observer`, facing `yaw_rad`, can pick up about a target.
pub(crate) fn sense(
    profile: &PerceptionProfile,
    observer: WorldPos,
    yaw_rad: f32,
    target: WorldPos,
    target_moving: bool,
    world: &dyn MovementWorld,
) -> Option<Sense> {
    let distance = observer.distance(target);
    if distance <= profile.sight_range_m {
        let (dx, dz) = (target.x() - observer.x(), target.z() - observer.z());
        let length = dx.hypot(dz);
        let (sin, cos) = yaw_rad.sin_cos();
        let half_angle = (profile.sight_fov_deg * 0.5).to_radians();
        let in_cone = length <= 1e-4
            || ((dx * sin + dz * cos) / length).clamp(-1.0, 1.0).acos() <= half_angle;
        let eye = |p: WorldPos| WorldPos::from_xyz(p.x(), p.y() + EYE_HEIGHT_M, p.z());
        if in_cone && world.has_line_of_sight(eye(observer), eye(target)) {
            return Some(Sense::Sight);
        }
    }
    (target_moving && distance <= profile.hearing_range_m).then_some(Sense::Hearing)
}

/// An actor's memory of the party.
#[derive(Debug, Clone, Default)]
pub(crate) struct Awareness {
    pub(crate) alert: AlertState,
    pub(crate) target: Option<EntityUid>,
    pub(crate) last_known: WorldPos,
    quiet_secs: f32,
    pub(crate) next_check_secs: f32,
}

impl Awareness {
    /// A successful detection moves one rung up the ladder. Only a sighting by
    /// an actor that `can_engage` reaches [`AlertState::Hostile`].
    pub(crate) fn notice(
        &mut self,
        can_engage: bool,
        target: EntityUid,
        position: WorldPos,
        sense: Sense,
    ) {
        self.alert = match self.alert {
            AlertState::Unaware => AlertState::Suspicious,
            AlertState::Suspicious if can_engage && sense == Sense::Sight => AlertState::Hostile,
            alert => alert,
        };
        self.remember(target, position);
    }

    /// An external alarm, such as a trigger volume: at least Suspicious.
    pub(crate) fn alarm(&mut self, target: EntityUid, position: WorldPos) {
        self.alert = self.alert.max(AlertState::Suspicious);
        if self.alert == AlertState::Suspicious {
            self.remember(target, position);
        }
    }

    /// Refreshes the memory of a target without escalating.
    pub(crate) fn remember(&mut self, target: EntityUid, position: WorldPos) {
        self.target = Some(target);
        self.last_known = position;
        self.quiet_secs = 0.0;
    }

    /// Lets alertness fade while nothing is sensed.
    pub(crate) fn decay(&mut self, dt: f32) {
        if self.alert == AlertState::Unaware {
            return;
        }
        self.quiet_secs += dt;
        if self.alert == AlertState::Hostile && self.quiet_secs >= HOSTILE_MEMORY_SECS {
            self.alert = AlertState::Suspicious;
            self.quiet_secs = 0.0;
        } else if self.alert == AlertState::Suspicious && self.quiet_secs >= SUSPICION_SECS {
            self.alert = AlertState::Unaware;
            self.target = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::FlatGround;

    struct Blind;

    impl MovementWorld for Blind {
        fn resolve_step(&self, _from: WorldPos, _x: f32, _z: f32) -> Option<WorldPos> {
            None
        }
        fn has_line_of_sight(&self, _from: WorldPos, _to: WorldPos) -> bool {
            false
        }
    }

    #[test]
    fn test_sense_applies_cone_range_line_of_sight_and_hearing() {
        let profile = PerceptionProfile {
            sight_range_m: 10.0,
            sight_fov_deg: 90.0,
            hearing_range_m: 5.0,
            perception_modifier: 0,
        };
        let open: &dyn MovementWorld = &FlatGround;
        let walled: &dyn MovementWorld = &Blind;
        let cases = [
            // (target x, target z, moving, world, expected); facing +Z.
            (0.0, 8.0, false, open, Some(Sense::Sight)),
            (4.0, 5.0, false, open, Some(Sense::Sight)),
            (8.0, 5.0, false, open, None),
            (0.0, 11.0, false, open, None),
            (0.0, -3.0, false, open, None),
            (0.0, -3.0, true, open, Some(Sense::Hearing)),
            (0.0, 8.0, false, walled, None),
            (0.0, 4.0, true, walled, Some(Sense::Hearing)),
        ];
        for (x, z, moving, world, expected) in cases {
            let target = WorldPos::from_xyz(x, 0.0, z);
            let got = sense(&profile, WorldPos::ZERO, 0.0, target, moving, world);
            assert_eq!(got, expected, "target ({x}, {z}) moving {moving}");
        }
    }

    #[test]
    fn test_awareness_escalates_by_sight_and_decays() {
        use AlertState::{Hostile, Suspicious, Unaware};
        let cases = [
            (true, Sense::Sight, [Suspicious, Hostile]),
            (true, Sense::Hearing, [Suspicious, Suspicious]),
            (false, Sense::Sight, [Suspicious, Suspicious]),
        ];
        for (can_engage, kind, expected) in cases {
            let mut awareness = Awareness::default();
            let seen = expected.map(|_| {
                awareness.notice(can_engage, EntityUid::new(), WorldPos::ZERO, kind);
                awareness.alert
            });
            assert_eq!(seen, expected, "{can_engage} {kind:?}");
        }

        let mut awareness = Awareness {
            alert: Hostile,
            ..Awareness::default()
        };
        awareness.decay(HOSTILE_MEMORY_SECS);
        assert_eq!(awareness.alert, Suspicious);
        awareness.decay(SUSPICION_SECS);
        assert_eq!(awareness.alert, Unaware);
    }
}
