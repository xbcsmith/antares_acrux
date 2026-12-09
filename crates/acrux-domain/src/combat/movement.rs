// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Movement cost along a 3D path, including difficult slopes.

use crate::types::WorldPos;
use serde::{Deserialize, Serialize};

/// How steepness multiplies movement cost, uphill or downhill.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SlopeRules {
    /// Slopes steeper than this are difficult.
    pub difficult_deg: f32,
    /// Cost multiplier for difficult slopes.
    pub difficult_multiplier: f32,
    /// Slopes steeper than this are severe.
    pub severe_deg: f32,
    /// Cost multiplier for severe slopes.
    pub severe_multiplier: f32,
}

impl Default for SlopeRules {
    fn default() -> Self {
        Self {
            difficult_deg: 20.0,
            difficult_multiplier: 1.5,
            severe_deg: 32.0,
            severe_multiplier: 2.0,
        }
    }
}

impl SlopeRules {
    /// Cost multiplier for one straight segment.
    #[must_use]
    pub fn multiplier(&self, from: WorldPos, to: WorldPos) -> f32 {
        let run = from.distance_xz(to);
        let rise = (to.y() - from.y()).abs();
        let angle = rise.atan2(run).to_degrees();
        if angle > self.severe_deg {
            self.severe_multiplier
        } else if angle > self.difficult_deg {
            self.difficult_multiplier
        } else {
            1.0
        }
    }

    /// Movement spent walking one straight segment.
    #[must_use]
    pub fn segment_cost_m(&self, from: WorldPos, to: WorldPos) -> f32 {
        from.distance(to) * self.multiplier(from, to)
    }
}

/// Total movement cost of a polyline path.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::movement::{SlopeRules, path_cost_m};
/// use acrux_domain::types::WorldPos;
///
/// let path = [WorldPos::ZERO, WorldPos::from_xyz(3.0, 0.0, 4.0)];
/// assert!((path_cost_m(&path, &SlopeRules::default()) - 5.0).abs() < 1e-4);
/// ```
#[must_use]
pub fn path_cost_m(path: &[WorldPos], rules: &SlopeRules) -> f32 {
    path.windows(2)
        .map(|pair| rules.segment_cost_m(pair[0], pair[1]))
        .sum()
}

/// A path cut off where the budget runs out.
#[derive(Debug, Clone, PartialEq)]
pub struct TruncatedPath {
    /// Points that can be walked, starting at the path's first point.
    pub points: Vec<WorldPos>,
    /// Movement the walkable part costs.
    pub cost_m: f32,
    /// Whether the whole path fit.
    pub reached_end: bool,
}

/// Point at fraction `t` of the way from `from` to `to`.
#[must_use]
pub fn lerp(from: WorldPos, to: WorldPos, t: f32) -> WorldPos {
    let a = from.to_array();
    let b = to.to_array();
    WorldPos([
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ])
}

/// Cuts `path` so that walking it costs at most `budget_m`.
#[must_use]
pub fn truncate_path(path: &[WorldPos], budget_m: f32, rules: &SlopeRules) -> TruncatedPath {
    let mut points: Vec<WorldPos> = path.first().copied().into_iter().collect();
    let mut cost_m = 0.0;
    for pair in path.windows(2) {
        let segment = rules.segment_cost_m(pair[0], pair[1]);
        let left = budget_m - cost_m;
        if segment > left + 1e-3 {
            if left > 1e-3 {
                points.push(lerp(pair[0], pair[1], left / segment));
                cost_m = budget_m;
            }
            return TruncatedPath {
                points,
                cost_m,
                reached_end: false,
            };
        }
        points.push(pair[1]);
        cost_m += segment;
    }
    TruncatedPath {
        points,
        cost_m,
        reached_end: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_segment_cost_slopes_apply_multipliers() {
        let rules = SlopeRules::default();
        for (rise, expected) in [(0.0, 1.0), (2.0, 1.0), (5.0, 1.5), (-5.0, 1.5), (10.0, 2.0)] {
            let to = WorldPos::from_xyz(10.0, rise, 0.0);
            assert_eq!(
                rules.multiplier(WorldPos::ZERO, to),
                expected,
                "rise {rise}"
            );
        }
    }

    #[test]
    fn test_truncate_path_stops_at_budget() {
        let path = [
            WorldPos::ZERO,
            WorldPos::from_xyz(4.0, 0.0, 0.0),
            WorldPos::from_xyz(4.0, 0.0, 10.0),
        ];
        let cut = truncate_path(&path, 9.0, &SlopeRules::default());
        assert!(!cut.reached_end);
        assert_eq!(cut.cost_m, 9.0);
        assert_eq!(cut.points[2], WorldPos::from_xyz(4.0, 0.0, 5.0));
        assert!(truncate_path(&path, 20.0, &SlopeRules::default()).reached_end);
    }
}
