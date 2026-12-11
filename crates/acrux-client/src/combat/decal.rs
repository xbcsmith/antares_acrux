// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ground-projected outlines for threat rings and spell area templates.

use acrux_domain::tactics::AoeShape;
use bevy::math::Vec3;
use std::f32::consts::TAU;

/// Height above the ground that outlines are lifted to avoid z-fighting.
pub const DECAL_LIFT_M: f32 = 0.06;

/// Longest straight piece before an outline is split to follow the terrain.
pub const MAX_SEGMENT_M: f32 = 0.75;

/// A closed circle of `segments` points around `center` on the ground plane.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::decal::ring_points;
/// use bevy::math::Vec3;
///
/// let ring = ring_points(Vec3::new(2.0, 0.0, 2.0), 1.5, 16);
/// assert_eq!(ring.len(), 17);
/// assert!(ring.iter().all(|p| (Vec3::new(p.x - 2.0, 0.0, p.z - 2.0).length() - 1.5).abs() < 1e-4));
/// ```
#[must_use]
pub fn ring_points(center: Vec3, radius_m: f32, segments: usize) -> Vec<Vec3> {
    let segments = segments.max(3);
    (0..=segments)
        .map(|i| {
            let angle = TAU * i as f32 / segments as f32;
            center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius_m
        })
        .collect()
}

/// Outline polylines of a spell template, on the ground plane (`y` copied from
/// `origin` and `aim`).
///
/// `origin` is the caster; `aim` is where the template is pointed. Spheres and
/// cylinders are circles around the aim point, cones are an apex with two edges
/// and an arc, and lines are a rectangle from the caster toward the aim.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::decal::aoe_outline;
/// use acrux_domain::tactics::AoeShape;
/// use bevy::math::Vec3;
///
/// let lines = aoe_outline(
///     AoeShape::Line { length_m: 10.0, width_m: 2.0 },
///     Vec3::ZERO,
///     Vec3::new(5.0, 0.0, 0.0),
/// );
/// assert_eq!(lines.len(), 1);
/// assert_eq!(lines[0].len(), 5); // closed rectangle
/// ```
#[must_use]
pub fn aoe_outline(shape: AoeShape, origin: Vec3, aim: Vec3) -> Vec<Vec<Vec3>> {
    let flat = Vec3::new(aim.x - origin.x, 0.0, aim.z - origin.z);
    let forward = flat.try_normalize().unwrap_or(Vec3::Z);
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    match shape {
        AoeShape::Sphere { radius_m } | AoeShape::Cylinder { radius_m, .. } => {
            vec![ring_points(aim, radius_m, 48)]
        }
        AoeShape::Cone {
            length_m,
            angle_deg,
        } => {
            let half = (angle_deg * 0.5).to_radians();
            let edge = |side: f32| {
                let angle = half * side;
                let direction = forward * angle.cos() + right * angle.sin();
                origin + direction * length_m
            };
            let steps = 16;
            let mut outline = vec![origin];
            outline.extend((0..=steps).map(|i| edge(-1.0 + 2.0 * i as f32 / steps as f32)));
            outline.push(origin);
            vec![outline]
        }
        AoeShape::Line { length_m, width_m } => {
            let half = right * (width_m * 0.5);
            let far = origin + forward * length_m;
            vec![vec![
                origin - half,
                far - half,
                far + half,
                origin + half,
                origin - half,
            ]]
        }
    }
}

/// Splits long segments so a straight outline can follow uneven terrain.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::decal::subdivide;
/// use bevy::math::Vec3;
///
/// let split = subdivide(&[Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0)], 1.0);
/// assert_eq!(split.len(), 4);
/// ```
#[must_use]
pub fn subdivide(points: &[Vec3], max_segment_m: f32) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let pieces = (pair[0].distance(pair[1]) / max_segment_m.max(0.05))
            .ceil()
            .max(1.0) as usize;
        for i in 0..pieces {
            out.push(pair[0].lerp(pair[1], i as f32 / pieces as f32));
        }
    }
    if let Some(last) = points.last() {
        out.push(*last);
    }
    out
}

/// Drapes an outline over terrain: every point takes `ground(x, z)` plus
/// [`DECAL_LIFT_M`] as its height.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::decal::project_onto_ground;
/// use bevy::math::Vec3;
///
/// let draped = project_onto_ground(&[Vec3::new(2.0, 9.0, 0.0)], |x, _| x * 0.5);
/// assert!((draped[0].y - 1.06).abs() < 1e-5);
/// ```
#[must_use]
pub fn project_onto_ground(points: &[Vec3], ground: impl Fn(f32, f32) -> f32) -> Vec<Vec3> {
    subdivide(points, MAX_SEGMENT_M)
        .into_iter()
        .map(|p| Vec3::new(p.x, ground(p.x, p.z) + DECAL_LIFT_M, p.z))
        .collect()
}

/// Triangles of a flat band `width_m` wide that follows `points` over the
/// ground, two vertices per point.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::decal::band_vertices;
/// use bevy::math::Vec3;
///
/// let (positions, indices) = band_vertices(&[Vec3::ZERO, Vec3::X], 0.2);
/// assert_eq!((positions.len(), indices.len()), (4, 6));
/// ```
#[must_use]
pub fn band_vertices(points: &[Vec3], width_m: f32) -> (Vec<[f32; 3]>, Vec<u32>) {
    let mut positions = Vec::with_capacity(points.len() * 2);
    for (i, point) in points.iter().enumerate() {
        let before = points[i.saturating_sub(1)];
        let after = points[(i + 1).min(points.len() - 1)];
        let along = Vec3::new(after.x - before.x, 0.0, after.z - before.z).normalize_or_zero();
        let side = Vec3::new(-along.z, 0.0, along.x) * (width_m * 0.5);
        positions.push((*point + side).to_array());
        positions.push((*point - side).to_array());
    }
    let segments = u32::try_from(points.len().saturating_sub(1)).unwrap_or(0);
    let indices = (0..segments)
        .flat_map(|s| {
            let base = s * 2;
            [base, base + 1, base + 2, base + 2, base + 1, base + 3]
        })
        .collect();
    (positions, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(lines: &[Vec<Vec3>]) -> (f32, f32, f32, f32) {
        let pts = lines.iter().flatten();
        let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in pts {
            x0 = x0.min(p.x);
            x1 = x1.max(p.x);
            z0 = z0.min(p.z);
            z1 = z1.max(p.z);
        }
        (x0, x1, z0, z1)
    }

    #[test]
    fn test_band_vertices_with_straight_path_is_as_wide_as_asked() {
        let (positions, indices) = band_vertices(&[Vec3::ZERO, Vec3::X, Vec3::X * 2.0], 0.5);
        assert_eq!((positions.len(), indices.len()), (6, 12));
        for pair in positions.chunks(2) {
            assert!((pair[0][2] - pair[1][2]).abs() - 0.5 < 1e-5, "{pair:?}");
            assert!((pair[0][2] - pair[1][2]).abs() > 0.49, "{pair:?}");
        }
    }

    #[test]
    fn test_aoe_outline_with_each_shape_covers_expected_extent() {
        let origin = Vec3::ZERO;
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let cases = [
            (AoeShape::Sphere { radius_m: 4.0 }, (6.0, 14.0, -4.0, 4.0)),
            (
                AoeShape::Cylinder {
                    radius_m: 2.0,
                    height_m: 5.0,
                },
                (8.0, 12.0, -2.0, 2.0),
            ),
            (
                AoeShape::Line {
                    length_m: 8.0,
                    width_m: 2.0,
                },
                (0.0, 8.0, -1.0, 1.0),
            ),
            (
                AoeShape::Cone {
                    length_m: 6.0,
                    angle_deg: 90.0,
                },
                (0.0, 6.0, -6.0 * 0.5_f32.sqrt(), 6.0 * 0.5_f32.sqrt()),
            ),
        ];
        for (shape, (x0, x1, z0, z1)) in cases {
            let (ax0, ax1, az0, az1) = extent(&aoe_outline(shape, origin, aim));
            for (got, want) in [(ax0, x0), (ax1, x1), (az0, z0), (az1, z1)] {
                assert!((got - want).abs() < 0.05, "{shape:?}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn test_project_onto_ground_with_slope_lifts_every_subdivided_point() {
        let draped = project_onto_ground(&[Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)], |x, _| x);
        assert!(draped.len() > 2);
        for p in draped {
            assert!((p.y - (p.x + DECAL_LIFT_M)).abs() < 1e-5);
        }
    }
}
