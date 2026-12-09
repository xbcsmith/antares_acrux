// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Catmull-Rom smoothing for the movement path ribbon.

use bevy::math::Vec3;

/// Smooths `points` with a uniform Catmull-Rom spline that passes through
/// every control point, taking `samples_per_segment` samples per segment.
///
/// Fewer than two points, or no samples, return the input unchanged.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::spline::catmull_rom;
/// use bevy::math::Vec3;
///
/// let corner = [Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 4.0)];
/// let smooth = catmull_rom(&corner, 8);
/// assert_eq!(smooth.len(), 2 * 8 + 1);
/// assert_eq!(smooth.first(), corner.first());
/// assert_eq!(smooth.last(), corner.last());
/// ```
#[must_use]
pub fn catmull_rom(points: &[Vec3], samples_per_segment: usize) -> Vec<Vec3> {
    if points.len() < 2 || samples_per_segment == 0 {
        return points.to_vec();
    }
    let last = points.len() - 1;
    let mut out = Vec::with_capacity(last * samples_per_segment + 1);
    for i in 0..last {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(last)];
        for s in 0..samples_per_segment {
            let t = s as f32 / samples_per_segment as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                0.5 * ((2.0 * p1)
                    + (p2 - p0) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3),
            );
        }
    }
    out.push(points[last]);
    out
}

/// Total length of a polyline in meters.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::spline::polyline_length;
/// use bevy::math::Vec3;
///
/// let l_shape = [Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 4.0)];
/// assert!((polyline_length(&l_shape) - 7.0).abs() < 1e-5);
/// ```
#[must_use]
pub fn polyline_length(points: &[Vec3]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_catmull_rom_with_various_paths_keeps_endpoints_and_stays_near_length() {
        let cases: [(&[Vec3], usize); 3] = [
            (&[Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0)], 4),
            (
                &[
                    Vec3::ZERO,
                    Vec3::new(4.0, 0.0, 0.0),
                    Vec3::new(4.0, 0.0, 4.0),
                ],
                8,
            ),
            (&[Vec3::ZERO], 8),
        ];
        for (points, samples) in cases {
            let smooth = catmull_rom(points, samples);
            assert_eq!(smooth.first(), points.first());
            assert_eq!(smooth.last(), points.last());
            // Smoothing cuts corners but never lengthens the path by much.
            let (before, after) = (polyline_length(points), polyline_length(&smooth));
            assert!(after <= before * 1.1 + 1e-3, "{after} vs {before}");
            assert!(after >= before * 0.85 - 1e-3, "{after} vs {before}");
        }
    }

    #[test]
    fn test_catmull_rom_with_zero_samples_returns_input() {
        let points = [Vec3::ZERO, Vec3::X];
        assert_eq!(catmull_rom(&points, 0), points);
    }
}
