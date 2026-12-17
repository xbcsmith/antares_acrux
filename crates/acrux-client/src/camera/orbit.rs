// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Orbit-camera math shared by both camera modes.
//!
//! Yaw is the heading on the ground plane, with forward `(sin(yaw), cos(yaw))`
//! in `(x, z)`. Pitch is positive when looking down.

use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// A camera described as an arm of `distance` meters behind a pivot point.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::OrbitPose;
/// use bevy::prelude::Vec3;
///
/// let pose = OrbitPose { pivot: Vec3::ZERO, yaw: 0.0, pitch: 0.0, distance: 4.0 };
/// assert!(pose.position().abs_diff_eq(Vec3::new(0.0, 0.0, -4.0), 1e-5));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitPose {
    /// Point the camera looks at.
    pub pivot: Vec3,
    /// Heading in radians.
    pub yaw: f32,
    /// Downward pitch in radians.
    pub pitch: f32,
    /// Distance from the pivot to the camera in meters.
    pub distance: f32,
}

impl OrbitPose {
    /// Unit view direction.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::camera::orbit::OrbitPose;
    /// use bevy::prelude::Vec3;
    /// use std::f32::consts::FRAC_PI_2;
    ///
    /// let pose = OrbitPose { pivot: Vec3::ZERO, yaw: FRAC_PI_2, pitch: 0.0, distance: 4.0 };
    /// assert!(pose.forward().abs_diff_eq(Vec3::X, 1e-5));
    /// ```
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        view_direction(self.yaw, self.pitch)
    }

    /// World position of the camera.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::camera::orbit::OrbitPose;
    /// use bevy::prelude::Vec3;
    /// use std::f32::consts::FRAC_PI_2;
    ///
    /// // Looking straight down puts the camera directly above the pivot.
    /// let pivot = Vec3::new(1.0, 0.0, 2.0);
    /// let pose = OrbitPose { pivot, yaw: 0.0, pitch: FRAC_PI_2, distance: 4.0 };
    /// assert!(pose.position().abs_diff_eq(Vec3::new(1.0, 4.0, 2.0), 1e-5));
    /// ```
    #[must_use]
    pub fn position(&self) -> Vec3 {
        self.pivot - self.forward() * self.distance
    }
}

/// Unit view direction for a heading and downward pitch.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::view_direction;
///
/// assert!(view_direction(0.0, 0.5).y < 0.0);
/// ```
#[must_use]
pub fn view_direction(yaw: f32, pitch: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    Vec3::new(sin_yaw * cos_pitch, -sin_pitch, cos_yaw * cos_pitch)
}

/// Horizontal unit vector to the right of a camera with this heading.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::ground_right;
/// use bevy::prelude::Vec3;
///
/// assert!(ground_right(0.0).abs_diff_eq(Vec3::NEG_X, 1e-5));
/// ```
#[must_use]
pub fn ground_right(yaw: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    Vec3::new(-cos_yaw, 0.0, sin_yaw)
}

/// Wraps an angle into `[-PI, PI)`.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::wrap_angle;
/// use std::f32::consts::{FRAC_PI_2, TAU};
///
/// assert!((wrap_angle(TAU + FRAC_PI_2) - FRAC_PI_2).abs() < 1e-5);
/// ```
#[must_use]
pub fn wrap_angle(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Clamps `value` to `[min, max]` without panicking on inverted bounds.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::clamp_range;
///
/// assert_eq!(clamp_range(80.0, 35.0, 70.0), 70.0);
/// assert_eq!(clamp_range(10.0, 35.0, 70.0), 35.0);
/// ```
#[must_use]
pub fn clamp_range(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

/// Applies a mouse drag to a yaw and pitch (radians).
///
/// `sensitivity_deg` is degrees per pixel and `limits_deg` the pitch range.
/// Dragging right turns right and dragging down looks down.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::drag_orbit;
/// use bevy::prelude::Vec2;
///
/// let (yaw, pitch) = drag_orbit((0.0, 0.0), Vec2::new(10.0, 1000.0), 1.0, (-35.0, 65.0));
/// assert!(yaw < 0.0);
/// assert!((pitch - 65.0_f32.to_radians()).abs() < 1e-5);
/// ```
#[must_use]
pub fn drag_orbit(
    (yaw, pitch): (f32, f32),
    delta_px: Vec2,
    sensitivity_deg: f32,
    limits_deg: (f32, f32),
) -> (f32, f32) {
    let rate = sensitivity_deg.to_radians();
    (
        wrap_angle(yaw - delta_px.x * rate),
        clamp_range(
            pitch + delta_px.y * rate,
            limits_deg.0.to_radians(),
            limits_deg.1.to_radians(),
        ),
    )
}

/// Turns `yaw` for one frame of the rotate keys. Left turns the view
/// counterclockwise (the same direction as dragging the mouse left); holding
/// both cancels out.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::key_rotate;
///
/// let left = key_rotate(0.0, (true, false), 90.0, 1.0);
/// let right = key_rotate(0.0, (false, true), 90.0, 1.0);
/// assert!((left - 90.0_f32.to_radians()).abs() < 1e-5);
/// assert!((right + 90.0_f32.to_radians()).abs() < 1e-5);
/// assert!((key_rotate(0.3, (true, true), 90.0, 1.0) - 0.3).abs() < 1e-5);
/// ```
#[must_use]
pub fn key_rotate(yaw: f32, (left, right): (bool, bool), deg_per_sec: f32, dt: f32) -> f32 {
    let turn = f32::from(u8::from(left)) - f32::from(u8::from(right));
    wrap_angle(yaw + turn * deg_per_sec.to_radians() * dt)
}

/// Frame-rate independent blend weight for exponential smoothing.
///
/// A non-positive `rate` disables smoothing.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::smoothing_factor;
///
/// assert_eq!(smoothing_factor(0.0, 0.016), 1.0);
/// assert!(smoothing_factor(14.0, 0.016) < 1.0);
/// ```
#[must_use]
pub fn smoothing_factor(rate: f32, dt: f32) -> f32 {
    if rate > 0.0 {
        1.0 - (-rate * dt).exp()
    } else {
        1.0
    }
}

/// Raises `position` so it stays at least `margin` above the ground height.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::clamp_above_ground;
/// use bevy::prelude::Vec3;
///
/// assert_eq!(clamp_above_ground(Vec3::ZERO, Some(2.0), 0.5).y, 2.5);
/// assert_eq!(clamp_above_ground(Vec3::ZERO, None, 0.5), Vec3::ZERO);
/// ```
#[must_use]
pub fn clamp_above_ground(mut position: Vec3, ground: Option<f32>, margin: f32) -> Vec3 {
    if let Some(ground) = ground {
        position.y = position.y.max(ground + margin);
    }
    position
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_drag_orbit_yaw_is_unlimited_and_wraps() {
        let mut angles = (0.0, 0.5);
        for _ in 0..100 {
            angles = drag_orbit(angles, Vec2::new(-10.0, 0.0), 1.0, (35.0, 70.0));
            assert!((-PI..PI).contains(&angles.0));
        }
        // 1000 degrees is 280 degrees past two full turns.
        assert!((angles.0 - wrap_angle(1000.0_f32.to_radians())).abs() < 1e-3);
    }

    #[test]
    fn test_drag_orbit_clamps_pitch_to_both_limits() {
        let up = drag_orbit((0.0, 1.0), Vec2::new(0.0, -1e4), 0.35, (35.0, 70.0));
        let down = drag_orbit((0.0, 1.0), Vec2::new(0.0, 1e4), 0.35, (35.0, 70.0));
        assert!((up.1 - 35.0_f32.to_radians()).abs() < 1e-5);
        assert!((down.1 - 70.0_f32.to_radians()).abs() < 1e-5);
    }

    #[test]
    fn test_orbit_pose_forward_matches_ground_convention() {
        let yaw = 0.7;
        let forward = view_direction(yaw, 0.0);
        assert!((forward.x - yaw.sin()).abs() < 1e-5);
        assert!((forward.z - yaw.cos()).abs() < 1e-5);
        assert!(ground_right(yaw).abs_diff_eq(forward.cross(Vec3::Y), 1e-5));
    }
}
