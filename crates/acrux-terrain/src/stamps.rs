// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Non-destructive authorial terrain stamps: flattening pads, road splines,
//! water planes, and scatter exclusion queries.

use acrux_domain::areas::TerrainStamp;

/// Horizontal oriented footprint of a placed building site for splat blending,
/// scatter clearing, and foundation grass control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildingSiteFootprint {
    /// Horizontal world center `[x, z]` in meters.
    pub center: [f32; 2],
    /// Local half-extents `[hx, hz]` in meters prior to yaw rotation.
    pub half_extents: [f32; 2],
    /// Orientation around `+Y` in degrees.
    pub yaw_deg: f32,
}

/// Computes the combined building foundation pad blend mask in `[0.0, 1.0]` at
/// world `(x, z)`, falling off smoothly over `falloff` meters outside each site.
#[must_use]
pub fn site_pad_mask(x: f32, z: f32, sites: &[BuildingSiteFootprint], falloff: f32) -> f32 {
    let mut mask = 0.0_f32;
    let clamped_falloff = falloff.max(0.0);
    for site in sites {
        let dist = rect_outside_distance(x, z, site.center, site.half_extents, site.yaw_deg);
        mask = mask.max(falloff_weight(dist, 0.0, clamped_falloff));
    }
    mask.clamp(0.0, 1.0)
}

/// Returns `true` if a scatter candidate at `(x, z)` lies within any building
/// site's expanded clearing margin or its `+Z` doorway approach band.
///
/// The doorway approach band extends `2.2 m` past `+hz` in local space with
/// width `max(1.6, min(hx, 1.6) * 2.0)`.
#[must_use]
pub fn site_excludes_scatter(
    x: f32,
    z: f32,
    sites: &[BuildingSiteFootprint],
    clearing_margin_m: f32,
) -> bool {
    let margin = clearing_margin_m.max(0.0);
    for site in sites {
        let hx = site.half_extents[0].max(0.0);
        let hz = site.half_extents[1].max(0.0);
        let (lx, lz) = to_rect_local(x, z, site.center, site.yaw_deg);

        if lx.abs() <= hx + margin && lz.abs() <= hz + margin {
            return true;
        }

        let door_half_w = 1.6_f32.max(hx.min(1.6) * 2.0) * 0.5;
        if lx.abs() <= door_half_w && lz > hz && lz <= hz + 2.2 {
            return true;
        }
    }
    false
}

/// Returns the grass blade scale multiplier around building foundations, or
/// `None` when grass is suppressed inside a footprint or doorway threshold.
///
/// Suppresses grass when outside distance `dist <= 0.15 m` or inside the `+Z`
/// doorway threshold (`|lx| <= 1.1 && hz < lz <= hz + 1.8`). In the apron
/// `0.15 < dist <= 1.35`, boosts scale by up to `0.35 * foundation_overgrowth`.
#[must_use]
pub fn site_grass_scale_multiplier(
    x: f32,
    z: f32,
    sites: &[BuildingSiteFootprint],
    foundation_overgrowth: f32,
) -> Option<f32> {
    let overgrowth = foundation_overgrowth.max(0.0);
    let mut best_scale = 1.0_f32;

    for site in sites {
        let hx = site.half_extents[0].max(0.0);
        let hz = site.half_extents[1].max(0.0);
        let (lx, lz) = to_rect_local(x, z, site.center, site.yaw_deg);
        let dist = (lx.abs() - hx).max(0.0).hypot((lz.abs() - hz).max(0.0));

        if dist <= 0.15 || (lx.abs() <= 1.1 && lz > hz && lz <= hz + 1.8) {
            return None;
        }
        if dist <= 1.35 {
            let boost = 1.0 + 0.35 * overgrowth * (1.0 - (dist - 0.15) / 1.20);
            best_scale = best_scale.max(boost);
        }
    }

    Some(best_scale)
}

/// Number of Catmull-Rom curve subdivisions per control segment for 3+ point roads.
const ROAD_SPLINE_SUBSTEPS: usize = 8;

/// Hermite smoothstep interpolation returning `0.0` at or below `edge0`, `1.0`
/// at or above `edge1`, and a smooth `C^1` ramp in between.
///
/// If `edge0` and `edge1` are equal (within `f32::EPSILON`), returns `0.0` when
/// `x < edge0` and `1.0` otherwise.
///
/// # Examples
///
/// ```
/// use acrux_terrain::stamps::smoothstep;
///
/// assert_eq!(smoothstep(0.0, 1.0, -0.5), 0.0);
/// assert!((smoothstep(0.0, 1.0, 0.5) - 0.5).abs() < 1e-6);
/// assert_eq!(smoothstep(0.0, 1.0, 1.5), 1.0);
/// ```
#[must_use]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let span = edge1 - edge0;
    if span.abs() <= f32::EPSILON {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Applies an ordered list of [`TerrainStamp`] modifiers onto a procedural
/// `raw_height` at horizontal world coordinate `(x, z)`.
///
/// Stamps are evaluated sequentially so later stamps override earlier ones.
/// - [`TerrainStamp::FlattenCircle`] flattens inside `radius` to `target_elevation`
///   and smoothly blends across `falloff`.
/// - [`TerrainStamp::FlattenRect`] flattens an oriented rectangle (rotated around
///   `+Y` by `yaw_deg`) to `target_elevation` with smooth outer `falloff`.
/// - [`TerrainStamp::RoadSpline`] blends elevation toward the spline `y` across
///   `width * 0.5` and `shoulder_width` when `conform_terrain` is `false`, or
///   preserves underlying terrain elevation when `conform_terrain` is `true`.
/// - [`TerrainStamp::WaterLevel`] does not modify terrain elevation.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::TerrainStamp;
/// use acrux_terrain::stamps::apply_stamps;
///
/// let stamps = vec![TerrainStamp::FlattenCircle {
///     center: [0.0, 0.0],
///     radius: 5.0,
///     falloff: 3.0,
///     target_elevation: 4.0,
/// }];
/// assert!((apply_stamps(12.0, 2.0, 1.0, &stamps) - 4.0).abs() < 1e-5);
/// assert!((apply_stamps(12.0, 20.0, 0.0, &stamps) - 12.0).abs() < 1e-5);
/// ```
#[must_use]
pub fn apply_stamps(raw_height: f32, x: f32, z: f32, stamps: &[TerrainStamp]) -> f32 {
    let mut height = raw_height;

    for stamp in stamps {
        match stamp {
            TerrainStamp::FlattenCircle {
                center,
                radius,
                falloff,
                target_elevation,
            } => {
                let dist = (x - center[0]).hypot(z - center[1]);
                let blend = falloff_weight(dist, radius.max(0.0), falloff.max(0.0));
                if blend > 0.0 {
                    height = lerp(height, *target_elevation, blend);
                }
            }
            TerrainStamp::FlattenRect {
                center,
                half_extents,
                yaw_deg,
                falloff,
                target_elevation,
            } => {
                let dist = rect_outside_distance(x, z, *center, *half_extents, *yaw_deg);
                let blend = falloff_weight(dist, 0.0, falloff.max(0.0));
                if blend > 0.0 {
                    height = lerp(height, *target_elevation, blend);
                }
            }
            TerrainStamp::RoadSpline {
                control_points,
                width,
                shoulder_width,
                conform_terrain,
            } => {
                if !*conform_terrain
                    && let Some((dist, spline_y)) = closest_point_on_road(x, z, control_points)
                {
                    let half_w = (width * 0.5).max(0.0);
                    let shoulder = shoulder_width.max(0.0);
                    let blend = falloff_weight(dist, half_w, shoulder);
                    if blend > 0.0 {
                        height = lerp(height, spline_y, blend);
                    }
                }
            }
            TerrainStamp::WaterLevel { .. } => {}
        }
    }

    height
}

/// Computes the road surface blend mask in `[0.0, 1.0]` at world position `(x, z)`.
///
/// Returns `1.0` inside any [`TerrainStamp::RoadSpline`] drivable half-width,
/// smoothly falling off to `0.0` across `shoulder_width`, taking the maximum
/// contribution across all road stamps.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::TerrainStamp;
/// use acrux_terrain::stamps::road_mask;
///
/// let stamps = vec![TerrainStamp::RoadSpline {
///     control_points: vec![[0.0, 0.0, -10.0], [0.0, 0.0, 10.0]],
///     width: 4.0,
///     shoulder_width: 2.0,
///     conform_terrain: false,
/// }];
/// assert!((road_mask(0.0, 0.0, &stamps) - 1.0).abs() < 1e-6);
/// assert!((road_mask(3.0, 0.0, &stamps) - 0.5).abs() < 1e-5);
/// assert_eq!(road_mask(10.0, 0.0, &stamps), 0.0);
/// ```
#[must_use]
pub fn road_mask(x: f32, z: f32, stamps: &[TerrainStamp]) -> f32 {
    let mut mask = 0.0_f32;
    for stamp in stamps {
        if let TerrainStamp::RoadSpline {
            control_points,
            width,
            shoulder_width,
            ..
        } = stamp
            && let Some((dist, _)) = closest_point_on_road(x, z, control_points)
        {
            let half_w = (width * 0.5).max(0.0);
            let shoulder = shoulder_width.max(0.0);
            mask = mask.max(falloff_weight(dist, half_w, shoulder));
        }
    }
    mask.clamp(0.0, 1.0)
}

/// Returns the highest active water surface elevation at world `(x, z)`, if any
/// [`TerrainStamp::WaterLevel`] covers that coordinate.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::TerrainStamp;
/// use acrux_terrain::stamps::water_elevation_at;
///
/// let stamps = vec![TerrainStamp::WaterLevel {
///     elevation: 1.5,
///     bounds: Some([-10.0, -10.0, 10.0, 10.0]),
/// }];
/// assert_eq!(water_elevation_at(0.0, 0.0, &stamps), Some(1.5));
/// assert_eq!(water_elevation_at(25.0, 0.0, &stamps), None);
/// ```
#[must_use]
pub fn water_elevation_at(x: f32, z: f32, stamps: &[TerrainStamp]) -> Option<f32> {
    let mut highest: Option<f32> = None;
    for stamp in stamps {
        if let TerrainStamp::WaterLevel { elevation, bounds } = stamp
            && within_optional_bounds(x, z, *bounds)
        {
            highest = Some(match highest {
                Some(current) => current.max(*elevation),
                None => *elevation,
            });
        }
    }
    highest
}

/// Returns `true` if a biome scatter candidate at `(x, z)` with terrain height
/// `elevation` falls inside any stamp exclusion zone.
///
/// Excluded regions are:
/// - Inside any [`TerrainStamp::FlattenCircle`] (`dist <= radius`).
/// - Inside any [`TerrainStamp::FlattenRect`] (`|lx| <= hx && |lz| <= hz`).
/// - Inside any [`TerrainStamp::RoadSpline`] (`dist <= width * 0.5 + shoulder_width`).
/// - Submerged beneath any covering [`TerrainStamp::WaterLevel`] (`elevation <= water_y`).
#[must_use]
pub fn is_excluded_from_scatter(x: f32, z: f32, elevation: f32, stamps: &[TerrainStamp]) -> bool {
    for stamp in stamps {
        match stamp {
            TerrainStamp::FlattenCircle { center, radius, .. } => {
                if (x - center[0]).hypot(z - center[1]) <= radius.max(0.0) {
                    return true;
                }
            }
            TerrainStamp::FlattenRect {
                center,
                half_extents,
                yaw_deg,
                ..
            } => {
                let (lx, lz) = to_rect_local(x, z, *center, *yaw_deg);
                if lx.abs() <= half_extents[0].max(0.0) && lz.abs() <= half_extents[1].max(0.0) {
                    return true;
                }
            }
            TerrainStamp::RoadSpline {
                control_points,
                width,
                shoulder_width,
                ..
            } => {
                if let Some((dist, _)) = closest_point_on_road(x, z, control_points) {
                    let excluded_half = (width * 0.5).max(0.0) + shoulder_width.max(0.0);
                    if dist <= excluded_half {
                        return true;
                    }
                }
            }
            TerrainStamp::WaterLevel {
                elevation: water_y,
                bounds,
            } => {
                if within_optional_bounds(x, z, *bounds) && elevation <= *water_y {
                    return true;
                }
            }
        }
    }
    false
}

/// Linear interpolation between `a` and `b` by factor `t`.
#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Computes a smooth blend weight in `[0.0, 1.0]` that is `1.0` inside
/// `inner_extent` and smoothly drops to `0.0` across `falloff`.
#[inline]
fn falloff_weight(dist: f32, inner_extent: f32, falloff: f32) -> f32 {
    if dist <= inner_extent {
        1.0
    } else if falloff > 0.0 && dist < inner_extent + falloff {
        1.0 - smoothstep(inner_extent, inner_extent + falloff, dist)
    } else {
        0.0
    }
}

/// Transforms world `(x, z)` into the local coordinate frame of an oriented
/// rectangle centered at `center` with `+Y` yaw `yaw_deg`.
#[inline]
fn to_rect_local(x: f32, z: f32, center: [f32; 2], yaw_deg: f32) -> (f32, f32) {
    let dx = x - center[0];
    let dz = z - center[1];
    let (sin_y, cos_y) = yaw_deg.to_radians().sin_cos();
    let lx = dx * cos_y - dz * sin_y;
    let lz = dx * sin_y + dz * cos_y;
    (lx, lz)
}

/// Computes the Euclidean distance from `(x, z)` to the boundary of an oriented
/// rectangle (`0.0` when inside the rectangle).
#[inline]
fn rect_outside_distance(
    x: f32,
    z: f32,
    center: [f32; 2],
    half_extents: [f32; 2],
    yaw_deg: f32,
) -> f32 {
    let (lx, lz) = to_rect_local(x, z, center, yaw_deg);
    let ox = (lx.abs() - half_extents[0].max(0.0)).max(0.0);
    let oz = (lz.abs() - half_extents[1].max(0.0)).max(0.0);
    ox.hypot(oz)
}

/// Checks whether `(x, z)` lies inside an optional `[min_x, min_z, max_x, max_z]` box.
#[inline]
fn within_optional_bounds(x: f32, z: f32, bounds: Option<[f32; 4]>) -> bool {
    match bounds {
        None => true,
        Some([min_x, min_z, max_x, max_z]) => x >= min_x && x <= max_x && z >= min_z && z <= max_z,
    }
}

/// Finds the closest horizontal distance and corresponding interpolated `y`
/// along a road spline defined by `control_points`.
fn closest_point_on_road(x: f32, z: f32, control_points: &[[f32; 3]]) -> Option<(f32, f32)> {
    match control_points {
        [] => None,
        [p] => Some(((x - p[0]).hypot(z - p[2]), p[1])),
        [a, b] => {
            let (dist_sq, y) = closest_on_segment_xz(x, z, *a, *b);
            Some((dist_sq.sqrt(), y))
        }
        pts => {
            let n = pts.len();
            let mut best_dist_sq = f32::INFINITY;
            let mut best_y = pts[0][1];

            for i in 0..(n - 1) {
                let p0 = pts[i.saturating_sub(1)];
                let p1 = pts[i];
                let p2 = pts[i + 1];
                let p3 = pts[(i + 2).min(n - 1)];

                let mut prev = p1;
                for step in 1..=ROAD_SPLINE_SUBSTEPS {
                    let t = step as f32 / ROAD_SPLINE_SUBSTEPS as f32;
                    let curr = catmull_rom(p0, p1, p2, p3, t);
                    let (dist_sq, y) = closest_on_segment_xz(x, z, prev, curr);
                    if dist_sq < best_dist_sq {
                        best_dist_sq = dist_sq;
                        best_y = y;
                    }
                    prev = curr;
                }
            }

            Some((best_dist_sq.sqrt(), best_y))
        }
    }
}

/// Evaluates a uniform Catmull-Rom 3D spline segment between `p1` and `p2`.
#[inline]
fn catmull_rom(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], t: f32) -> [f32; 3] {
    let t2 = t * t;
    let t3 = t2 * t;
    let eval = |a: f32, b: f32, c: f32, d: f32| {
        0.5 * ((2.0 * b)
            + (-a + c) * t
            + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
            + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    [
        eval(p0[0], p1[0], p2[0], p3[0]),
        eval(p0[1], p1[1], p2[1], p3[1]),
        eval(p0[2], p1[2], p2[2], p3[2]),
    ]
}

/// Computes squared XZ distance from `(x, z)` to segment `a..b` and linearly
/// interpolated elevation `y` at the closest point.
#[inline]
fn closest_on_segment_xz(x: f32, z: f32, a: [f32; 3], b: [f32; 3]) -> (f32, f32) {
    let vx = b[0] - a[0];
    let vz = b[2] - a[2];
    let len_sq = vx * vx + vz * vz;
    let t = if len_sq <= f32::EPSILON {
        0.0
    } else {
        (((x - a[0]) * vx + (z - a[2]) * vz) / len_sq).clamp(0.0, 1.0)
    };
    let cx = a[0] + vx * t;
    let cz = a[2] + vz * t;
    let dx = x - cx;
    let dz = z - cz;
    (dx * dx + dz * dz, lerp(a[1], b[1], t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smoothstep_boundaries_and_midpoint() {
        assert_eq!(smoothstep(2.0, 6.0, 0.0), 0.0);
        assert_eq!(smoothstep(2.0, 6.0, 2.0), 0.0);
        assert!((smoothstep(2.0, 6.0, 4.0) - 0.5).abs() < 1e-6);
        assert_eq!(smoothstep(2.0, 6.0, 6.0), 1.0);
        assert_eq!(smoothstep(2.0, 6.0, 10.0), 1.0);
        assert_eq!(smoothstep(3.0, 3.0, 2.5), 0.0);
        assert_eq!(smoothstep(3.0, 3.0, 3.0), 1.0);
    }

    #[test]
    fn test_flatten_circle_exact_and_falloff() {
        let stamps = vec![TerrainStamp::FlattenCircle {
            center: [10.0, -4.0],
            radius: 5.0,
            falloff: 4.0,
            target_elevation: 3.5,
        }];
        assert!((apply_stamps(15.0, 10.0, -4.0, &stamps) - 3.5).abs() < 1e-6);
        assert!((apply_stamps(15.0, 15.0, -4.0, &stamps) - 3.5).abs() < 1e-6);
        // Midpoint of falloff (dist = 7.0) => blend = 0.5
        let mid = apply_stamps(15.5, 17.0, -4.0, &stamps);
        assert!((mid - 9.5).abs() < 1e-5);
        // Outside radius + falloff => untouched
        assert!((apply_stamps(15.0, 20.0, -4.0, &stamps) - 15.0).abs() < 1e-6);
    }

    #[test]
    fn test_flatten_rect_with_yaw_rotation() {
        let stamps = vec![TerrainStamp::FlattenRect {
            center: [0.0, 0.0],
            half_extents: [6.0, 2.0],
            yaw_deg: 90.0,
            falloff: 2.0,
            target_elevation: 1.25,
        }];
        // Rotated 90 deg: long axis (6 m) now aligns with world Z, short axis (2 m) with world X.
        assert!((apply_stamps(9.0, 0.0, 5.5, &stamps) - 1.25).abs() < 1e-5);
        assert!((apply_stamps(9.0, 5.5, 0.0, &stamps) - 9.0).abs() < 1e-5);
        assert!(is_excluded_from_scatter(0.0, 5.5, 1.25, &stamps));
        assert!(!is_excluded_from_scatter(5.5, 0.0, 9.0, &stamps));
    }

    #[test]
    fn test_road_spline_elevation_mask_and_exclusion() {
        let stamps = vec![TerrainStamp::RoadSpline {
            control_points: vec![[0.0, 2.0, -10.0], [0.0, 4.0, 0.0], [10.0, 6.0, 10.0]],
            width: 4.0,
            shoulder_width: 2.0,
            conform_terrain: false,
        }];
        // At control point (0, 4, 0), road height must be 4.0 and mask 1.0.
        assert!((apply_stamps(20.0, 0.0, 0.0, &stamps) - 4.0).abs() < 1e-4);
        assert!((road_mask(0.0, 0.0, &stamps) - 1.0).abs() < 1e-5);
        assert!(is_excluded_from_scatter(0.0, 0.0, 4.0, &stamps));
        // Inside shoulder at x = 3.5 along straight-ish segment near z = -8.
        let m = road_mask(3.5, -8.0, &stamps);
        assert!(m > 0.0 && m < 1.0);
        assert!(is_excluded_from_scatter(3.5, -8.0, 10.0, &stamps));
        // Far away => not affected.
        assert!((apply_stamps(20.0, -25.0, 0.0, &stamps) - 20.0).abs() < 1e-5);
        assert_eq!(road_mask(-25.0, 0.0, &stamps), 0.0);
        assert!(!is_excluded_from_scatter(-25.0, 0.0, 20.0, &stamps));
    }

    #[test]
    fn test_road_spline_conform_terrain_preserves_height() {
        let stamps = vec![TerrainStamp::RoadSpline {
            control_points: vec![[0.0, 0.0, -10.0], [0.0, 0.0, 10.0]],
            width: 4.0,
            shoulder_width: 2.0,
            conform_terrain: true,
        }];
        assert!((apply_stamps(14.0, 0.0, 0.0, &stamps) - 14.0).abs() < 1e-6);
        assert!((road_mask(0.0, 0.0, &stamps) - 1.0).abs() < 1e-6);
        assert!(is_excluded_from_scatter(0.0, 0.0, 14.0, &stamps));
    }

    #[test]
    fn test_water_level_bounds_and_scatter_exclusion() {
        let stamps = vec![TerrainStamp::WaterLevel {
            elevation: 2.0,
            bounds: Some([-5.0, -5.0, 5.0, 5.0]),
        }];
        assert_eq!(water_elevation_at(0.0, 0.0, &stamps), Some(2.0));
        assert_eq!(water_elevation_at(10.0, 0.0, &stamps), None);
        assert!(is_excluded_from_scatter(0.0, 0.0, 1.5, &stamps));
        assert!(is_excluded_from_scatter(0.0, 0.0, 2.0, &stamps));
        assert!(!is_excluded_from_scatter(0.0, 0.0, 2.5, &stamps));
        assert!(!is_excluded_from_scatter(10.0, 0.0, 0.0, &stamps));
    }

    #[test]
    fn test_building_site_footprint_excludes_interior_and_boosts_edge_overgrowth() {
        let sites = [BuildingSiteFootprint {
            center: [0.0, 0.0],
            half_extents: [2.0, 1.5],
            yaw_deg: 0.0,
        }];
        let grass_cases = [
            // Interior and foundation lip excluded.
            (0.0, 0.0, 1.0_f32, None),
            (2.14, 0.0, 1.0_f32, None),
            // +Z doorway threshold excluded; -Z rear perimeter boosted instead.
            (0.5, 2.5, 1.0_f32, None),
            (0.0, -2.25, 1.0_f32, Some(1.175_f32)),
            // 0.15..=1.35 m perimeter grass boost scaled by foundation_overgrowth.
            (2.75, 0.0, 0.0_f32, Some(1.0_f32)),
            (2.75, 0.0, 1.0_f32, Some(1.175_f32)),
            (2.75, 0.0, 2.0_f32, Some(1.35_f32)),
            (3.35, 0.0, 2.0_f32, Some(1.0_f32)),
            (5.0, 0.0, 2.0_f32, Some(1.0_f32)),
        ];
        for (x, z, overgrowth, expected) in grass_cases {
            let actual = site_grass_scale_multiplier(x, z, &sites, overgrowth);
            match (actual, expected) {
                (None, None) => {}
                (Some(a), Some(e)) => {
                    assert!(
                        (a - e).abs() < 1e-5,
                        "at ({x}, {z}) overgrowth={overgrowth}: {a} != {e}"
                    );
                }
                _ => {
                    panic!(
                        "at ({x}, {z}) overgrowth={overgrowth}: got {actual:?}, expected {expected:?}"
                    );
                }
            }
        }
        assert!((site_pad_mask(0.0, 0.0, &sites, 1.0) - 1.0).abs() < 1e-6);
        assert!((site_pad_mask(2.5, 0.0, &sites, 1.0) - 0.5).abs() < 1e-5);
        assert_eq!(site_pad_mask(5.0, 0.0, &sites, 1.0), 0.0);
        // Interior + +Z doorway exclusion vs -Z clear.
        assert!(site_excludes_scatter(0.0, 0.0, &sites, 0.0));
        assert!(site_excludes_scatter(0.0, 3.6, &sites, 0.5));
        assert!(!site_excludes_scatter(0.0, 3.8, &sites, 0.5));
        assert!(!site_excludes_scatter(0.0, -3.6, &sites, 0.5));
    }
}
