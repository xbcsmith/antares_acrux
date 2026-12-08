// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Interpolation between the Third-Person and Isometric camera poses.
//!
//! Progress runs from `0.0` (Third-Person) to `1.0` (Isometric). The poses are
//! blended in orbit space (pivot, yaw, pitch, arm length), so the camera swings
//! around the pivot instead of cutting a straight line through the character.

use crate::camera::orbit::{OrbitPose, wrap_angle};
use acrux_domain::config::CameraMode;

/// Progress value at which `mode` is fully active.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::transition::target_progress;
/// use acrux_domain::config::CameraMode;
///
/// assert_eq!(target_progress(CameraMode::Isometric), 1.0);
/// ```
#[must_use]
pub const fn target_progress(mode: CameraMode) -> f32 {
    match mode {
        CameraMode::ThirdPerson => 0.0,
        CameraMode::Isometric => 1.0,
    }
}

/// Advances `progress` toward `mode` over a transition lasting `duration_secs`.
///
/// Reversing mid-transition continues from the current value.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::transition::step_progress;
/// use acrux_domain::config::CameraMode;
///
/// let halfway = step_progress(0.0, CameraMode::Isometric, 0.5, 0.25);
/// assert_eq!(halfway, 0.5);
/// assert_eq!(step_progress(halfway, CameraMode::ThirdPerson, 0.5, 1.0), 0.0);
/// ```
#[must_use]
pub fn step_progress(progress: f32, mode: CameraMode, duration_secs: f32, dt: f32) -> f32 {
    let target = target_progress(mode);
    if duration_secs <= 0.0 {
        return target;
    }
    let step = dt / duration_secs;
    if progress < target {
        (progress + step).min(target)
    } else {
        (progress - step).max(target)
    }
}

/// Smoothstep easing of a linear progress value.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::transition::ease;
///
/// assert_eq!(ease(0.5), 0.5);
/// assert_eq!(ease(2.0), 1.0);
/// ```
#[must_use]
pub fn ease(progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Blends two orbit poses; `weight` `0.0` yields `from` and `1.0` yields `to`.
///
/// Yaw takes the shortest way around.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::orbit::OrbitPose;
/// use acrux_client::camera::transition::blend_pose;
/// use bevy::prelude::Vec3;
///
/// let near = OrbitPose { pivot: Vec3::ZERO, yaw: 0.0, pitch: 0.2, distance: 4.0 };
/// let far = OrbitPose { distance: 20.0, ..near };
/// assert_eq!(blend_pose(near, far, 0.5).distance, 12.0);
/// ```
#[must_use]
pub fn blend_pose(from: OrbitPose, to: OrbitPose, weight: f32) -> OrbitPose {
    let w = weight.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * w;
    OrbitPose {
        pivot: from.pivot.lerp(to.pivot, w),
        yaw: wrap_angle(from.yaw + wrap_angle(to.yaw - from.yaw) * w),
        pitch: mix(from.pitch, to.pitch),
        distance: mix(from.distance, to.distance),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Vec3;

    fn third_person() -> OrbitPose {
        OrbitPose {
            pivot: Vec3::new(0.0, 1.6, 0.0),
            yaw: 3.0,
            pitch: -0.6,
            distance: 0.8,
        }
    }

    fn isometric() -> OrbitPose {
        OrbitPose {
            pivot: Vec3::ZERO,
            yaw: -3.0,
            pitch: 0.9,
            distance: 18.0,
        }
    }

    #[test]
    fn test_blend_pose_endpoints_match_inputs() {
        let start = blend_pose(third_person(), isometric(), 0.0);
        let end = blend_pose(third_person(), isometric(), 1.0);
        assert!(
            start
                .position()
                .abs_diff_eq(third_person().position(), 1e-4)
        );
        assert!(end.position().abs_diff_eq(isometric().position(), 1e-4));
    }

    #[test]
    fn test_blend_pose_takes_shortest_yaw_arc() {
        let mid = blend_pose(third_person(), isometric(), 0.5);
        assert!(mid.yaw.abs() > 3.0, "went the long way: {}", mid.yaw);
    }

    #[test]
    fn test_transition_never_passes_through_the_head() {
        let head = third_person().pivot;
        for step in 0..=100_u8 {
            let w = ease(f32::from(step) / 100.0);
            let pose = blend_pose(third_person(), isometric(), w);
            assert!(pose.distance >= 0.8 - 1e-5);
            assert!(pose.position().distance(head) > 0.5);
        }
    }

    #[test]
    fn test_reversing_mid_transition_does_not_jump() {
        let mut progress = 0.0;
        let mut previous = progress;
        let modes = [CameraMode::Isometric; 4]
            .into_iter()
            .chain([CameraMode::ThirdPerson; 3])
            .chain([CameraMode::Isometric; 12]);
        for mode in modes {
            progress = step_progress(progress, mode, 1.0, 0.1);
            assert!((progress - previous).abs() <= 0.1 + 1e-5);
            previous = progress;
        }
        assert!((progress - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_zero_duration_switches_immediately() {
        assert!((step_progress(0.0, CameraMode::Isometric, 0.0, 0.0) - 1.0).abs() < 1e-6);
    }
}
