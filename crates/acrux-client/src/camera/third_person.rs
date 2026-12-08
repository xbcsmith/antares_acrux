// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Third-Person follow/orbit camera with a collision-aware spring arm.

use crate::camera::orbit::{OrbitPose, ground_right, smoothing_factor, view_direction};
use crate::session::WorldLayer;
use acrux_domain::config::ThirdPersonCameraConfig;
use avian3d::prelude::{Collider, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

/// Rate at which a shortened or lifted arm relaxes back out.
const ARM_RELEASE_RATE: f32 = 6.0;
/// Steepest pitch used to lift the camera over a wall behind the character.
const MAX_LIFT_PITCH_DEG: f32 = 85.0;
const LIFT_STEP_DEG: f32 = 10.0;

/// Arm length allowed by a collision `hit`, never shorter than `min`.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::third_person::spring_arm_length;
///
/// assert_eq!(spring_arm_length(5.5, None, 0.8), 5.5);
/// assert_eq!(spring_arm_length(5.5, Some(2.0), 0.8), 2.0);
/// assert_eq!(spring_arm_length(5.5, Some(0.1), 0.8), 0.8);
/// ```
#[must_use]
pub fn spring_arm_length(desired: f32, hit: Option<f32>, min: f32) -> f32 {
    hit.map_or(desired, |distance| distance.min(desired))
        .max(min)
}

/// Pulls in to `allowed` instantly and eases back out toward it.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::third_person::ease_arm;
///
/// assert_eq!(ease_arm(5.0, 2.0, 6.0, 0.016), 2.0);
/// let out = ease_arm(2.0, 5.0, 6.0, 0.016);
/// assert!(out > 2.0 && out < 5.0);
/// ```
#[must_use]
pub fn ease_arm(current: f32, allowed: f32, rate: f32, dt: f32) -> f32 {
    if allowed <= current {
        allowed
    } else {
        current + (allowed - current) * smoothing_factor(rate, dt)
    }
}

/// Pitch (radians) at which the arm can stay at least `min` long.
///
/// `hit_at` casts the arm at a given pitch. When the requested pitch is blocked
/// closer than `min` (back against a wall), steeper pitches are tried so the
/// camera rises above the character instead of passing through the wall.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::third_person::clear_pitch;
///
/// // Blocked immediately unless looking down by more than one radian.
/// let pitch = clear_pitch(0.0, 0.8, |p| (p < 1.0).then_some(0.1));
/// assert!(pitch >= 1.0);
/// ```
pub fn clear_pitch(pitch: f32, min: f32, mut hit_at: impl FnMut(f32) -> Option<f32>) -> f32 {
    let clearance = |hit: Option<f32>| hit.unwrap_or(f32::INFINITY);
    let mut best = (pitch, clearance(hit_at(pitch)));
    let mut candidate = pitch;
    let limit = MAX_LIFT_PITCH_DEG.to_radians();
    while best.1 < min && candidate < limit {
        candidate = (candidate + LIFT_STEP_DEG.to_radians()).min(limit);
        let found = clearance(hit_at(candidate));
        if found > best.1 {
            best = (candidate, found);
        }
    }
    best.0
}

/// Distance a sphere travels from `origin` along `delta` before touching the world.
fn sweep(spatial: Option<&SpatialQuery>, origin: Vec3, delta: Vec3, radius: f32) -> Option<f32> {
    let spatial = spatial?;
    let direction = Dir3::new(delta).ok()?;
    let config = ShapeCastConfig {
        max_distance: delta.length(),
        ignore_origin_penetration: true,
        ..default()
    };
    spatial
        .cast_shape(
            &Collider::sphere(radius),
            origin,
            Quat::IDENTITY,
            direction,
            &config,
            &SpatialQueryFilter::from_mask(WorldLayer::World),
        )
        .map(|hit| hit.distance)
}

/// State of the Third-Person camera.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThirdPersonRig {
    pub yaw: f32,
    pub pitch: f32,
    /// Smoothed eye position; `None` snaps on the next update.
    eye: Option<Vec3>,
    arm: f32,
    /// Extra downward pitch currently applied to clear a wall.
    lift: f32,
}

impl ThirdPersonRig {
    pub fn new(config: &ThirdPersonCameraConfig) -> Self {
        let pitch = config.pitch_default_deg.to_radians();
        Self {
            yaw: 0.0,
            pitch,
            eye: None,
            arm: config.follow_distance_m,
            lift: 0.0,
        }
    }

    /// Forgets smoothing so the next update jumps straight to the character.
    pub fn snap(&mut self, config: &ThirdPersonCameraConfig, yaw: f32) {
        self.yaw = yaw;
        self.eye = None;
        self.arm = config.follow_distance_m;
        self.lift = 0.0;
    }

    /// Follows a character standing at `feet` and returns the collided pose.
    pub fn update(
        &mut self,
        config: &ThirdPersonCameraConfig,
        feet: Vec3,
        spatial: Option<&SpatialQuery>,
        dt: f32,
    ) -> OrbitPose {
        let radius = config.collision_radius_m;
        let target = feet + Vec3::Y * config.eye_height_m;
        let eye = match self.eye {
            Some(eye) => eye.lerp(target, smoothing_factor(config.follow_smoothing, dt)),
            None => target,
        };
        self.eye = Some(eye);

        // Sweeping from the real eye keeps both the shoulder offset and the
        // smoothing lag from putting the pivot on the far side of a wall.
        let wanted = eye + ground_right(self.yaw) * config.shoulder_offset_m;
        let offset = wanted - target;
        let pivot = match sweep(spatial, target, offset, radius) {
            Some(distance) => target + offset.normalize_or_zero() * distance,
            None => wanted,
        };

        let desired = config.follow_distance_m;
        let yaw = self.yaw;
        let hit_at = |pitch: f32| {
            sweep(
                spatial,
                pivot,
                -view_direction(yaw, pitch) * desired,
                radius,
            )
        };
        let needed = clear_pitch(self.pitch, config.min_distance_m, hit_at);
        // Lift instantly and settle back gradually. Only the extra lift is
        // smoothed, so mouse look itself stays immediate.
        let lift = needed - self.pitch;
        self.lift = if lift >= self.lift {
            lift
        } else {
            self.lift + (lift - self.lift) * smoothing_factor(ARM_RELEASE_RATE, dt)
        };
        let pitch = (self.pitch + self.lift).min(MAX_LIFT_PITCH_DEG.to_radians());
        let allowed = spring_arm_length(desired, hit_at(pitch), config.min_distance_m);
        self.arm = ease_arm(self.arm, allowed, ARM_RELEASE_RATE, dt);

        OrbitPose {
            pivot,
            yaw,
            pitch,
            distance: self.arm,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spring_arm_length_ignores_hits_past_desired() {
        assert!((spring_arm_length(5.5, Some(9.0), 0.8) - 5.5).abs() < 1e-6);
    }

    #[test]
    fn test_clear_pitch_keeps_unobstructed_pitch() {
        assert!((clear_pitch(0.2, 0.8, |_| None) - 0.2).abs() < 1e-6);
        assert!((clear_pitch(0.2, 0.8, |_| Some(3.0)) - 0.2).abs() < 1e-6);
    }

    #[test]
    fn test_clear_pitch_picks_best_when_everything_is_blocked() {
        let pitch = clear_pitch(0.0, 0.8, |p| Some(p * 0.1));
        assert!((pitch - MAX_LIFT_PITCH_DEG.to_radians()).abs() < 1e-5);
    }

    #[test]
    fn test_rig_without_physics_uses_follow_distance_and_shoulder() {
        let config = ThirdPersonCameraConfig::default();
        let mut rig = ThirdPersonRig::new(&config);
        let pose = rig.update(&config, Vec3::ZERO, None, 0.016);
        assert!((pose.distance - config.follow_distance_m).abs() < 1e-5);
        let expected = Vec3::new(-config.shoulder_offset_m, config.eye_height_m, 0.0);
        assert!(pose.pivot.abs_diff_eq(expected, 1e-5));
    }

    #[test]
    fn test_rig_smooths_movement_until_snapped() {
        let config = ThirdPersonCameraConfig::default();
        let mut rig = ThirdPersonRig::new(&config);
        rig.update(&config, Vec3::ZERO, None, 0.016);
        let lagging = rig.update(&config, Vec3::X * 10.0, None, 0.016);
        assert!(lagging.pivot.x < 5.0);
        rig.snap(&config, 0.0);
        let snapped = rig.update(&config, Vec3::X * 10.0, None, 0.016);
        assert!((snapped.pivot.x - (10.0 - config.shoulder_offset_m)).abs() < 1e-5);
    }

    #[test]
    fn test_rig_applies_mouse_pitch_immediately() {
        let config = ThirdPersonCameraConfig::default();
        let mut rig = ThirdPersonRig::new(&config);
        rig.update(&config, Vec3::ZERO, None, 0.016);
        rig.pitch = -0.4;
        let pose = rig.update(&config, Vec3::ZERO, None, 0.016);
        assert!((pose.pitch + 0.4).abs() < 1e-5);
    }
}
