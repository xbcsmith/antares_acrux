// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Continuous intersection tests between area-of-effect volumes and creatures.
//!
//! A creature is an upright cylinder. `origin` is where the effect leaves the
//! caster (use chest height for cones and lines); `aim` is the targeted point.
//!
//! * Sphere: centered on `aim`.
//! * Cylinder: standing on `aim`.
//! * Line: footprint `length` by `width` from `origin` toward `aim`, `width`
//!   thick vertically, following the pitch of the aim.
//! * Cone: a true 3D cone with a flat cap, apex at `origin`.

use crate::tactics::AoeShape;
use crate::types::WorldPos;

/// Distances below this count as touching.
const TOLERANCE_M: f32 = 1e-3;

/// The volume a creature occupies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// Feet position.
    pub feet: WorldPos,
    /// Horizontal radius.
    pub radius_m: f32,
    /// Height above the feet.
    pub height_m: f32,
}

impl Body {
    /// A dimensionless point.
    #[must_use]
    pub const fn point(at: WorldPos) -> Self {
        Self {
            feet: at,
            radius_m: 0.0,
            height_m: 0.0,
        }
    }

    fn closest(&self, p: [f32; 3]) -> [f32; 3] {
        let feet = self.feet.to_array();
        let (dx, dz) = (p[0] - feet[0], p[2] - feet[2]);
        let distance = dx.hypot(dz);
        let scale = if distance > self.radius_m {
            self.radius_m / distance
        } else {
            1.0
        };
        [
            feet[0] + dx * scale,
            p[1].clamp(feet[1], feet[1] + self.height_m),
            feet[2] + dz * scale,
        ]
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add_scaled(a: [f32; 3], b: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// Whether any part of `body` lies inside the area.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::aoe::{Body, intersects};
/// use acrux_domain::tactics::AoeShape;
/// use acrux_domain::types::WorldPos;
///
/// let blast = AoeShape::Sphere { radius_m: 3.0 };
/// let body = Body { feet: WorldPos::from_xyz(3.3, 0.0, 0.0), radius_m: 0.4, height_m: 1.8 };
/// assert!(intersects(blast, WorldPos::ZERO, WorldPos::ZERO, body));
/// ```
#[must_use]
pub fn intersects(shape: AoeShape, origin: WorldPos, aim: WorldPos, body: Body) -> bool {
    match shape {
        AoeShape::Sphere { radius_m } => {
            let center = aim.to_array();
            let gap = sub(body.closest(center), center);
            dot(gap, gap).sqrt() <= radius_m + TOLERANCE_M
        }
        AoeShape::Cylinder { radius_m, height_m } => {
            aim.distance_xz(body.feet) <= radius_m + body.radius_m + TOLERANCE_M
                && body.feet.y() <= aim.y() + height_m + TOLERANCE_M
                && body.feet.y() + body.height_m >= aim.y() - TOLERANCE_M
        }
        AoeShape::Line { length_m, width_m } => line(origin, aim, length_m, width_m, body),
        AoeShape::Cone {
            length_m,
            angle_deg,
        } => cone(origin, aim, length_m, angle_deg, body),
    }
}

/// Whether `point` lies inside the area.
#[must_use]
pub fn contains_point(shape: AoeShape, origin: WorldPos, aim: WorldPos, point: WorldPos) -> bool {
    intersects(shape, origin, aim, Body::point(point))
}

fn line(origin: WorldPos, aim: WorldPos, length: f32, width: f32, body: Body) -> bool {
    let (dx, dz) = (aim.x() - origin.x(), aim.z() - origin.z());
    let run = dx.hypot(dz);
    if run <= f32::EPSILON {
        return false;
    }
    let (ux, uz) = (dx / run, dz / run);
    let pitch = (aim.y() - origin.y()) / run;
    let half = width / 2.0;
    // `length` is measured along the pitched axis.
    let horizontal = length / pitch.hypot(1.0);

    // Narrow the along-axis range to where the vertical band meets the body.
    let low = body.feet.y() - half - origin.y();
    let high = body.feet.y() + body.height_m + half - origin.y();
    let (mut start, mut end) = (0.0_f32, horizontal);
    if pitch.abs() <= f32::EPSILON {
        if low > TOLERANCE_M || high < -TOLERANCE_M {
            return false;
        }
    } else {
        let (a, b) = (low / pitch, high / pitch);
        start = start.max(a.min(b));
        end = end.min(a.max(b));
        if start > end + TOLERANCE_M {
            return false;
        }
    }

    let (rx, rz) = (body.feet.x() - origin.x(), body.feet.z() - origin.z());
    let along = rx * ux + rz * uz;
    let across = (rx * -uz + rz * ux).abs();
    let gap_along = (start - along).max(along - end).max(0.0);
    let gap_across = (across - half).max(0.0);
    gap_along.hypot(gap_across) <= body.radius_m + TOLERANCE_M
}

/// Closest point of a finite cone to `p`.
fn closest_in_cone(p: [f32; 3], apex: [f32; 3], axis: [f32; 3], length: f32, tan: f32) -> [f32; 3] {
    let d = sub(p, apex);
    let along = dot(d, axis);
    let radial = add_scaled(d, axis, -along);
    let off = dot(radial, radial).sqrt();
    if (0.0..=length).contains(&along) && off <= along * tan {
        return p;
    }
    // Work in (along, off-axis): nearest of the slant edge and the end cap.
    let rim = length * tan;
    let t = ((along * length + off * rim) / (length * length + rim * rim)).clamp(0.0, 1.0);
    let slant = (length * t, rim * t);
    let cap = (length, off.clamp(0.0, rim));
    let gap = |q: (f32, f32)| (q.0 - along).hypot(q.1 - off);
    let best = if gap(slant) <= gap(cap) { slant } else { cap };
    let on_axis = add_scaled(apex, axis, best.0);
    if off > f32::EPSILON {
        add_scaled(on_axis, radial, best.1 / off)
    } else {
        on_axis
    }
}

fn cone(origin: WorldPos, aim: WorldPos, length: f32, angle_deg: f32, body: Body) -> bool {
    let apex = origin.to_array();
    let d = sub(aim.to_array(), apex);
    let norm = dot(d, d).sqrt();
    if norm <= f32::EPSILON || length <= 0.0 {
        return false;
    }
    let axis = [d[0] / norm, d[1] / norm, d[2] / norm];
    let tan = (angle_deg.clamp(0.0, 178.0) / 2.0).to_radians().tan();
    // Both volumes are convex, so alternating projection finds their gap.
    let mut point = body.closest(apex);
    let mut previous = f32::MAX;
    for _ in 0..256 {
        let in_cone = closest_in_cone(point, apex, axis, length, tan);
        point = body.closest(in_cone);
        let gap = sub(point, in_cone);
        let distance = dot(gap, gap).sqrt();
        if distance <= TOLERANCE_M {
            return true;
        }
        if previous - distance < 1e-6 {
            return false;
        }
        previous = distance;
    }
    previous <= TOLERANCE_M * 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intersects_shapes_include_and_exclude_bodies() {
        let sphere = AoeShape::Sphere { radius_m: 3.0 };
        let cylinder = AoeShape::Cylinder {
            radius_m: 2.0,
            height_m: 4.0,
        };
        let line = AoeShape::Line {
            length_m: 10.0,
            width_m: 1.0,
        };
        let cone = AoeShape::Cone {
            length_m: 6.0,
            angle_deg: 60.0,
        };
        let chest = WorldPos::from_xyz(0.0, 1.0, 0.0);
        let ahead = WorldPos::from_xyz(5.0, 1.0, 0.0);
        let cases = [
            (sphere, [3.3, 0.0, 0.0], true),
            (sphere, [3.5, 0.0, 0.0], false),
            (sphere, [0.0, 2.9, 0.0], true),
            (sphere, [0.0, 4.5, 0.0], false),
            (cylinder, [7.3, 0.0, 0.0], true),
            (cylinder, [7.5, 0.0, 0.0], false),
            (cylinder, [5.0, 5.5, 0.0], false),
            (line, [9.0, 0.0, 0.8], true),
            (line, [9.0, 0.0, 1.0], false),
            (line, [-1.0, 0.0, 0.0], false),
            (line, [5.0, 3.0, 0.0], false),
            (cone, [4.0, 0.0, 0.0], true),
            (cone, [4.0, 0.0, 2.6], true),
            (cone, [4.0, 0.0, 3.5], false),
            (cone, [6.3, 0.0, 0.0], true),
            (cone, [6.6, 0.0, 0.0], false),
            (cone, [-1.0, 0.0, 0.0], false),
            (cone, [3.0, 6.0, 0.0], false),
        ];
        for (shape, feet, expected) in cases {
            let body = Body {
                feet: WorldPos(feet),
                radius_m: 0.4,
                height_m: 1.8,
            };
            let aim = match shape {
                AoeShape::Cylinder { .. } => WorldPos::from_xyz(5.0, 0.0, 0.0),
                AoeShape::Sphere { .. } => WorldPos::ZERO,
                _ => ahead,
            };
            assert_eq!(
                intersects(shape, chest, aim, body),
                expected,
                "{shape:?} at {feet:?}"
            );
        }
    }
}
