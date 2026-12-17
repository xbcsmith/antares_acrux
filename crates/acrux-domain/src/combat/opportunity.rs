// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Detects which hostiles get an opportunity attack as a combatant moves.

use super::movement::lerp;
use crate::types::{EntityUid, WorldPos};

/// Height difference beyond which a combatant is out of melee reach.
pub const MELEE_VERTICAL_LIMIT_M: f32 = 2.0;

/// Slack so that standing exactly at reach counts as within it.
const EPSILON_M: f32 = 1e-3;

/// A hostile that might strike a mover leaving its reach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threatener {
    /// Hostile combatant.
    pub uid: EntityUid,
    /// Its feet position.
    pub position: WorldPos,
    /// Melee reach, measured center to center on the ground plane.
    pub reach_m: f32,
    /// Whether its Reaction is unused and it is able to act.
    pub can_react: bool,
}

impl Threatener {
    /// Whether `point` is inside this hostile's melee reach.
    #[must_use]
    pub fn threatens(&self, point: WorldPos) -> bool {
        self.position.distance_xz(point) <= self.reach_m + EPSILON_M
            && (self.position.y() - point.y()).abs() <= MELEE_VERTICAL_LIMIT_M
    }
}

/// An opportunity attack provoked part way along a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpportunityTrigger {
    /// Who strikes.
    pub attacker: EntityUid,
    /// Last point of the path still within reach.
    pub at: WorldPos,
    /// Path length walked before that point, in meters.
    pub distance_along_m: f32,
}

/// Fraction of the segment at which it exits the reach circle, if it does.
fn exit_fraction(from: WorldPos, to: WorldPos, center: WorldPos, radius: f32) -> Option<f32> {
    let (dx, dz) = (to.x() - from.x(), to.z() - from.z());
    let (fx, fz) = (from.x() - center.x(), from.z() - center.z());
    let a = dx * dx + dz * dz;
    if a <= f32::EPSILON {
        return None;
    }
    let b = 2.0 * (fx * dx + fz * dz);
    let c = fx * fx + fz * fz - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant <= 0.0 {
        return None;
    }
    // The larger root is where the line leaves the circle.
    let exit = (-b + discriminant.sqrt()) / (2.0 * a);
    (0.0..1.0).contains(&exit).then_some(exit)
}

/// Lists the opportunity attacks provoked by walking `path`, in path order.
///
/// Each hostile strikes at most once. A disengaged mover provokes nothing, and
/// hostiles that cannot react are skipped. Passing through a reach counts.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::opportunity::{Threatener, opportunity_triggers};
/// use acrux_domain::types::{EntityUid, WorldPos};
///
/// let guard = Threatener {
///     uid: EntityUid::new(),
///     position: WorldPos::ZERO,
///     reach_m: 1.5,
///     can_react: true,
/// };
/// let path = [WorldPos::from_xyz(1.0, 0.0, 0.0), WorldPos::from_xyz(6.0, 0.0, 0.0)];
/// assert_eq!(opportunity_triggers(&path, &[guard], false).len(), 1);
/// assert!(opportunity_triggers(&path, &[guard], true).is_empty());
/// ```
#[must_use]
pub fn opportunity_triggers(
    path: &[WorldPos],
    threateners: &[Threatener],
    disengaged: bool,
) -> Vec<OpportunityTrigger> {
    if disengaged {
        return Vec::new();
    }
    let mut triggers: Vec<OpportunityTrigger> = threateners
        .iter()
        .filter(|threat| threat.can_react)
        .filter_map(|threat| first_exit(path, threat))
        .collect();
    triggers.sort_by(|a, b| {
        a.distance_along_m
            .total_cmp(&b.distance_along_m)
            .then(a.attacker.cmp(&b.attacker))
    });
    triggers
}

fn first_exit(path: &[WorldPos], threat: &Threatener) -> Option<OpportunityTrigger> {
    let mut walked = 0.0;
    for pair in path.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let length = from.distance(to);
        let radius = threat.reach_m + EPSILON_M;
        if !threat.threatens(to) {
            // Leaves from inside, or clips through the circle from outside.
            let exit = exit_fraction(from, to, threat.position, radius).or_else(|| {
                // Already on the boundary, or leaving by height alone.
                threat.threatens(from).then_some(0.0)
            });
            if let Some(t) = exit {
                let point = lerp(from, to, t);
                // The exit point sits on the reach circle, so only height is checked.
                if (threat.position.y() - point.y()).abs() <= MELEE_VERTICAL_LIMIT_M {
                    return Some(OpportunityTrigger {
                        attacker: threat.uid,
                        at: point,
                        distance_along_m: walked + length * t,
                    });
                }
            }
        }
        walked += length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opportunity_triggers_by_path_and_state() {
        let p = |x: f32, z: f32| WorldPos::from_xyz(x, 0.0, z);
        let cases: [(&str, Vec<WorldPos>, bool, bool, usize); 6] = [
            (
                "leaves reach",
                vec![p(1.0, 0.0), p(5.0, 0.0)],
                true,
                false,
                1,
            ),
            (
                "circles inside",
                vec![p(1.0, 0.0), p(0.0, 1.0)],
                true,
                false,
                0,
            ),
            (
                "passes through",
                vec![p(-5.0, 1.0), p(5.0, 1.0)],
                true,
                false,
                1,
            ),
            (
                "never near",
                vec![p(-5.0, 3.0), p(5.0, 3.0)],
                true,
                false,
                0,
            ),
            ("disengaged", vec![p(1.0, 0.0), p(5.0, 0.0)], true, true, 0),
            (
                "reaction spent",
                vec![p(1.0, 0.0), p(5.0, 0.0)],
                false,
                false,
                0,
            ),
        ];
        for (name, path, can_react, disengaged, expected) in cases {
            let threat = Threatener {
                uid: EntityUid::new(),
                position: WorldPos::ZERO,
                reach_m: 1.5,
                can_react,
            };
            let found = opportunity_triggers(&path, &[threat], disengaged);
            assert_eq!(found.len(), expected, "{name}");
        }
    }
}
