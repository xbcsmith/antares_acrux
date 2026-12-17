// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Isometric Tactical camera: free focus, pan, zoom, and orbit.

use crate::camera::orbit::{OrbitPose, clamp_range, ground_right, view_direction};
use acrux_domain::config::IsometricCameraConfig;
use bevy::input::mouse::MouseScrollUnit;
use bevy::prelude::*;

/// Pixel-unit scroll distance that counts as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 100.0;

/// Pan direction requested by a cursor near a window edge.
///
/// `cursor` and `size` are logical pixels with the origin at the top left.
/// Returns `x` positive to pan right and `y` positive to pan forward (up), or
/// zero when the cursor is outside the window or away from every edge.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::isometric::edge_pan_direction;
/// use bevy::prelude::Vec2;
///
/// let size = Vec2::new(800.0, 600.0);
/// assert_eq!(edge_pan_direction(Vec2::new(2.0, 300.0), size, 12.0), Vec2::new(-1.0, 0.0));
/// assert_eq!(edge_pan_direction(Vec2::new(400.0, 1.0), size, 12.0), Vec2::new(0.0, 1.0));
/// ```
#[must_use]
pub fn edge_pan_direction(cursor: Vec2, size: Vec2, margin: f32) -> Vec2 {
    if cursor.x < 0.0 || cursor.y < 0.0 || cursor.x > size.x || cursor.y > size.y {
        return Vec2::ZERO;
    }
    let axis = |position: f32, length: f32| {
        if position <= margin {
            -1.0
        } else if position >= length - margin {
            1.0
        } else {
            0.0
        }
    };
    // Screen y grows downward, so the top edge pans forward.
    Vec2::new(axis(cursor.x, size.x), 0.0 - axis(cursor.y, size.y))
}

/// World-space focus movement for a camera-relative pan.
///
/// `input` is `(right, forward)`; diagonals are not faster.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::isometric::pan_offset;
/// use bevy::prelude::{Vec2, Vec3};
///
/// let step = pan_offset(0.0, Vec2::new(0.0, 1.0), 12.0, 0.5);
/// assert!(step.abs_diff_eq(Vec3::new(0.0, 0.0, 6.0), 1e-5));
/// ```
#[must_use]
pub fn pan_offset(yaw: f32, input: Vec2, speed: f32, dt: f32) -> Vec3 {
    let input = input.clamp_length_max(1.0);
    let forward = view_direction(yaw, 0.0);
    (ground_right(yaw) * input.x + forward * input.y) * speed * dt
}

/// Zoom distance after scrolling `notches` (positive zooms in), within bounds.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::isometric::zoom_distance;
///
/// assert_eq!(zoom_distance(18.0, 1.0, 2.0, 6.0, 35.0), 16.0);
/// assert_eq!(zoom_distance(18.0, 100.0, 2.0, 6.0, 35.0), 6.0);
/// assert_eq!(zoom_distance(18.0, -100.0, 2.0, 6.0, 35.0), 35.0);
/// ```
#[must_use]
pub fn zoom_distance(current: f32, notches: f32, step: f32, min: f32, max: f32) -> f32 {
    clamp_range(current - notches * step, min, max)
}

/// Converts a scroll delta in either unit to wheel notches.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::isometric::scroll_notches;
/// use bevy::input::mouse::MouseScrollUnit;
///
/// assert_eq!(scroll_notches(MouseScrollUnit::Pixel, 50.0), 0.5);
/// ```
#[must_use]
pub fn scroll_notches(unit: MouseScrollUnit, delta: f32) -> f32 {
    match unit {
        MouseScrollUnit::Line => delta,
        MouseScrollUnit::Pixel => delta / PIXELS_PER_NOTCH,
    }
}

/// State of the Isometric Tactical camera.
#[derive(Debug, Clone, Copy)]
pub(crate) struct IsometricRig {
    /// Ground point the camera looks at.
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl IsometricRig {
    pub fn new(config: &IsometricCameraConfig) -> Self {
        Self {
            focus: Vec3::ZERO,
            yaw: config.yaw_default_deg.to_radians(),
            pitch: config.pitch_default_deg.to_radians(),
            zoom: config.zoom_default_m,
        }
    }

    pub fn pose(&self) -> OrbitPose {
        OrbitPose {
            pivot: self.focus,
            yaw: self.yaw,
            pitch: self.pitch,
            distance: self.zoom,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(800.0, 600.0);

    #[test]
    fn test_edge_pan_direction_corners_and_center() {
        let bottom_right = edge_pan_direction(Vec2::new(799.0, 599.0), SIZE, 12.0);
        assert_eq!(bottom_right, Vec2::new(1.0, -1.0));
        assert_eq!(edge_pan_direction(SIZE / 2.0, SIZE, 12.0), Vec2::ZERO);
    }

    #[test]
    fn test_edge_pan_direction_outside_window_is_zero() {
        let outside = edge_pan_direction(Vec2::new(-5.0, 300.0), SIZE, 12.0);
        assert_eq!(outside, Vec2::ZERO);
    }

    #[test]
    fn test_pan_offset_is_camera_relative_and_normalized() {
        let yaw = std::f32::consts::FRAC_PI_2;
        let forward = pan_offset(yaw, Vec2::Y, 1.0, 1.0);
        assert!(forward.abs_diff_eq(Vec3::X, 1e-5));
        let diagonal = pan_offset(yaw, Vec2::ONE, 1.0, 1.0);
        assert!((diagonal.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_scroll_notches_line_unit_is_unchanged() {
        assert!((scroll_notches(MouseScrollUnit::Line, -2.0) + 2.0).abs() < 1e-6);
    }
}
