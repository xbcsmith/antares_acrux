// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Companion formation slots relative to the Lead Character's position and
//! velocity, projected onto walkable ground.

use acrux_domain::types::WorldPos;

pub use acrux_domain::formation::{FormationKind, PartyFollowMode};

/// Largest number of companions a formation holds.
pub const MAX_COMPANIONS: usize = 5;
/// Seconds of lead velocity the formation anchor looks ahead.
pub const VELOCITY_LOOKAHEAD_SECS: f32 = 0.2;
/// Lead speed above which the formation faces the velocity, not the body.
pub const HEADING_SPEED_THRESHOLD_MPS: f32 = 0.3;
/// A slot projected farther than this from its ideal point is unusable.
pub const MAX_SLOT_PROJECTION_M: f32 = 1.5;

/// `(right, back)` offsets in meters of each companion slot.
///
/// # Examples
///
/// ```
/// use acrux_nav::formation::{FormationKind, formation_offsets};
///
/// assert_eq!(formation_offsets(FormationKind::Wedge)[0], (-1.2, 1.2));
/// ```
#[must_use]
pub const fn formation_offsets(kind: FormationKind) -> [(f32, f32); MAX_COMPANIONS] {
    match kind {
        FormationKind::Column2x3 => [(1.3, 0.0), (0.0, 1.4), (1.3, 1.4), (0.0, 2.8), (1.3, 2.8)],
        FormationKind::Wedge => [(-1.2, 1.2), (1.2, 1.2), (-2.4, 2.4), (2.4, 2.4), (0.0, 2.4)],
        FormationKind::Box => [(-1.5, 0.0), (1.5, 0.0), (-1.5, 2.2), (1.5, 2.2), (0.0, 2.2)],
        FormationKind::Spread => [(-3.0, 0.5), (3.0, 0.5), (-1.8, 3.2), (1.8, 3.2), (0.0, 5.0)],
    }
}

/// Ideal world position of companion slot `index` for a lead at `anchor`
/// facing `heading_rad` (`0` faces `+Z`). The height is the anchor's.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::formation::{FormationKind, slot_position};
///
/// let slot = slot_position(FormationKind::Wedge, WorldPos::ZERO, 0.0, 0);
/// // Behind the lead (-Z) and to their left (+X when facing +Z).
/// assert!(slot.z() < 0.0 && slot.x() > 0.0);
/// ```
#[must_use]
pub fn slot_position(
    kind: FormationKind,
    anchor: WorldPos,
    heading_rad: f32,
    index: usize,
) -> WorldPos {
    let (right, back) = formation_offsets(kind)[index % MAX_COMPANIONS];
    let (sin, cos) = heading_rad.sin_cos();
    // Forward is (sin, cos); the character's right is (-cos, sin).
    WorldPos::from_xyz(
        anchor.x() - cos * right - sin * back,
        anchor.y(),
        anchor.z() + sin * right - cos * back,
    )
}

/// Formation anchor and heading for a lead moving at `velocity_xz` (m/s).
///
/// A moving lead is led slightly so companions do not lag; a standing lead
/// keeps its body yaw.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::formation::anchor_from_motion;
///
/// let (anchor, heading) = anchor_from_motion(WorldPos::ZERO, 1.0, [0.0, 0.0]);
/// assert_eq!((anchor, heading), (WorldPos::ZERO, 1.0));
/// ```
#[must_use]
pub fn anchor_from_motion(
    lead: WorldPos,
    lead_yaw_rad: f32,
    velocity_xz: [f32; 2],
) -> (WorldPos, f32) {
    let [vx, vz] = velocity_xz;
    if vx.hypot(vz) <= HEADING_SPEED_THRESHOLD_MPS {
        return (lead, lead_yaw_rad);
    }
    let anchor = WorldPos::from_xyz(
        lead.x() + vx * VELOCITY_LOOKAHEAD_SECS,
        lead.y(),
        lead.z() + vz * VELOCITY_LOOKAHEAD_SECS,
    );
    (anchor, vx.atan2(vz))
}

/// Walkable targets for `count` companions (capped at [`MAX_COMPANIONS`]).
///
/// `project` maps an ideal slot to the nearest walkable point. A slot with no
/// walkable point within [`MAX_SLOT_PROJECTION_M`] collapses onto the anchor,
/// so companions file in behind the lead in tight corridors.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::formation::{FormationKind, companion_targets};
///
/// let targets = companion_targets(
///     FormationKind::Box,
///     WorldPos::ZERO,
///     0.0,
///     5,
///     |p| Some(p),
/// );
/// assert_eq!(targets.len(), 5);
/// ```
#[must_use]
pub fn companion_targets(
    kind: FormationKind,
    anchor: WorldPos,
    heading_rad: f32,
    count: usize,
    project: impl Fn(WorldPos) -> Option<WorldPos>,
) -> Vec<WorldPos> {
    (0..count.min(MAX_COMPANIONS))
        .map(|index| {
            let ideal = slot_position(kind, anchor, heading_rad, index);
            project(ideal)
                .filter(|p| p.distance_xz(ideal) <= MAX_SLOT_PROJECTION_M)
                .or_else(|| project(anchor))
                .unwrap_or(anchor)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_formation_offsets_never_overlap_lead_or_each_other() {
        for kind in [
            FormationKind::Column2x3,
            FormationKind::Wedge,
            FormationKind::Box,
            FormationKind::Spread,
        ] {
            let mut points = formation_offsets(kind).to_vec();
            points.push((0.0, 0.0));
            for (i, a) in points.iter().enumerate() {
                for b in &points[i + 1..] {
                    let gap = (a.0 - b.0).hypot(a.1 - b.1);
                    assert!(gap >= 1.0, "{kind:?}: {a:?} and {b:?} overlap");
                }
            }
        }
    }

    #[test]
    fn test_anchor_from_motion_faces_velocity_when_moving() {
        let (anchor, heading) = anchor_from_motion(WorldPos::ZERO, 0.0, [5.0, 0.0]);
        assert!((anchor.x() - 1.0).abs() < 1e-5);
        assert!((heading - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn test_companion_targets_blocked_slot_collapses_to_anchor() {
        // Only the half-plane x <= 0 is walkable.
        let project = |p: WorldPos| Some(WorldPos::from_xyz(p.x().min(0.0), p.y(), p.z()));
        let targets = companion_targets(FormationKind::Spread, WorldPos::ZERO, 0.0, 9, project);
        assert_eq!(targets.len(), MAX_COMPANIONS);
        // Slot 0 sits at x = +3, three meters from walkable ground.
        assert_eq!(targets[0], WorldPos::ZERO);
        assert!(targets[1].x() < 0.0);
    }
}
