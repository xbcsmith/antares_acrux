// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Styling, labels, and Opportunity Attack markers for the movement ribbon.

use acrux_domain::types::DisplayUnit;
use bevy::math::Vec3;

/// Ribbon color for a normal move (green).
pub const WALK_COLOR: [f32; 3] = [0.35, 0.85, 0.45];
/// Ribbon color for a move that needs `Dash` (amber).
pub const DASH_COLOR: [f32; 3] = [0.98, 0.75, 0.20];
/// Color of the truncated tail and of Opportunity Attack markers (red).
pub const DANGER_COLOR: [f32; 3] = [0.92, 0.25, 0.22];

/// How the ribbon is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RibbonStyle {
    /// Line color, `[r, g, b]`.
    pub color: [f32; 3],
    /// Whether the destination is out of reach, so the path stops short.
    pub truncated: bool,
}

/// Picks the ribbon style: green for a normal move, amber when it needs
/// `Dash`, and flagged when the path stops short of the destination.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::ribbon::{DASH_COLOR, WALK_COLOR, ribbon_style};
///
/// assert_eq!(ribbon_style(false, true).color, WALK_COLOR);
/// assert_eq!(ribbon_style(true, true).color, DASH_COLOR);
/// assert!(ribbon_style(true, false).truncated);
/// ```
#[must_use]
pub const fn ribbon_style(needs_dash: bool, reaches_target: bool) -> RibbonStyle {
    RibbonStyle {
        color: if needs_dash { DASH_COLOR } else { WALK_COLOR },
        truncated: !reaches_target,
    }
}

/// The label floated over the ribbon end: exact distance in the player's unit,
/// plus `Dash` and Opportunity Attack warnings.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::ribbon::distance_label;
/// use acrux_domain::types::DisplayUnit;
///
/// assert_eq!(distance_label(DisplayUnit::Meters, 7.5, false, 0), "7.5 m");
/// assert_eq!(
///     distance_label(DisplayUnit::Feet, 12.0, true, 2),
///     "40 ft - Dash - 2 opportunity attacks"
/// );
/// ```
#[must_use]
pub fn distance_label(
    unit: DisplayUnit,
    cost_m: f32,
    needs_dash: bool,
    attackers: usize,
) -> String {
    let mut label = unit.format_distance(cost_m);
    if needs_dash {
        label.push_str(" - Dash");
    }
    match attackers {
        0 => {}
        1 => label.push_str(" - 1 opportunity attack"),
        n => label.push_str(&format!(" - {n} opportunity attacks")),
    }
    label
}

/// Where along `path` a mover leaves `attacker`'s melee reach: the first point
/// outside `reach_m` (on the ground plane) after one inside. `None` when the
/// path never starts or passes inside.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::ribbon::opportunity_marker;
/// use bevy::math::Vec3;
///
/// let path = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0)];
/// let marker = opportunity_marker(&path, Vec3::ZERO, 1.5);
/// assert_eq!(marker, Some(Vec3::new(2.0, 0.0, 0.0)));
/// assert_eq!(opportunity_marker(&path, Vec3::new(0.0, 0.0, 9.0), 1.5), None);
/// ```
#[must_use]
pub fn opportunity_marker(path: &[Vec3], attacker: Vec3, reach_m: f32) -> Option<Vec3> {
    let inside = |p: Vec3| Vec3::new(p.x - attacker.x, 0.0, p.z - attacker.z).length() <= reach_m;
    let mut was_inside = false;
    for &point in path {
        let now_inside = inside(point);
        if was_inside && !now_inside {
            return Some(point);
        }
        was_inside |= now_inside;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ribbon_style_with_move_kinds_picks_color_and_truncation() {
        let cases = [
            (false, true, WALK_COLOR, false),
            (true, true, DASH_COLOR, false),
            (false, false, WALK_COLOR, true),
            (true, false, DASH_COLOR, true),
        ];
        for (dash, reaches, color, truncated) in cases {
            let style = ribbon_style(dash, reaches);
            assert_eq!((style.color, style.truncated), (color, truncated));
        }
    }

    #[test]
    fn test_distance_label_with_units_and_warnings_formats_exactly() {
        let cases = [
            (DisplayUnit::Meters, 9.0, false, 0, "9.0 m"),
            (DisplayUnit::Feet, 9.0, false, 0, "30 ft"),
            (
                DisplayUnit::Meters,
                10.0,
                true,
                1,
                "10.0 m - Dash - 1 opportunity attack",
            ),
        ];
        for (unit, cost, dash, n, expected) in cases {
            assert_eq!(distance_label(unit, cost, dash, n), expected);
        }
    }

    #[test]
    fn test_opportunity_marker_with_paths_finds_leave_point_only() {
        let start_inside = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let stays_inside = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.2, 0.0, 0.0)];
        let approaches = [Vec3::new(5.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)];
        assert_eq!(
            opportunity_marker(&start_inside, Vec3::ZERO, 1.5),
            Some(Vec3::new(3.0, 0.0, 0.0))
        );
        assert_eq!(opportunity_marker(&stays_inside, Vec3::ZERO, 1.5), None);
        assert_eq!(opportunity_marker(&approaches, Vec3::ZERO, 1.5), None);
    }
}
