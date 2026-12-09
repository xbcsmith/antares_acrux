// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Choosing walk/run animations and playback speed from actual velocity.

/// Speed below which an actor is considered standing.
pub const IDLE_SPEED_THRESHOLD_MPS: f32 = 0.15;
/// Slowest locomotion clip playback rate.
pub const MIN_PLAYBACK_RATE: f32 = 0.5;
/// Fastest locomotion clip playback rate.
pub const MAX_PLAYBACK_RATE: f32 = 1.5;

/// Locomotion clip family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gait {
    /// Standing.
    #[default]
    Idle,
    /// Walking clip.
    Walk,
    /// Running clip.
    Run,
}

/// Which clip to play and how fast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotionBlend {
    /// Clip family.
    pub gait: Gait,
    /// Playback speed multiplier so feet match the ground.
    pub playback_rate: f32,
}

/// Blends animation to an actor's actual speed.
///
/// `walk_speed` and `run_speed` are the speeds the clips were authored for. The
/// gait switches to running halfway between them.
///
/// # Examples
///
/// ```
/// use acrux_nav::{Gait, locomotion_blend};
///
/// let blend = locomotion_blend(4.5, 2.0, 4.5);
/// assert_eq!((blend.gait, blend.playback_rate), (Gait::Run, 1.0));
/// ```
#[must_use]
pub fn locomotion_blend(speed: f32, walk_speed: f32, run_speed: f32) -> LocomotionBlend {
    if !speed.is_finite() || speed < IDLE_SPEED_THRESHOLD_MPS {
        return LocomotionBlend {
            gait: Gait::Idle,
            playback_rate: 1.0,
        };
    }
    let (gait, nominal) = if speed > (walk_speed + run_speed) * 0.5 {
        (Gait::Run, run_speed)
    } else {
        (Gait::Walk, walk_speed)
    };
    LocomotionBlend {
        gait,
        playback_rate: (speed / nominal.max(IDLE_SPEED_THRESHOLD_MPS))
            .clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_locomotion_blend_selects_gait_and_clamps_rate() {
        let cases = [
            (0.0, Gait::Idle, 1.0),
            (f32::NAN, Gait::Idle, 1.0),
            (0.4, Gait::Walk, 0.5),
            (2.0, Gait::Walk, 1.0),
            (3.0, Gait::Walk, 1.5),
            (3.5, Gait::Run, 3.5 / 4.5),
            (20.0, Gait::Run, 1.5),
        ];
        for (speed, gait, rate) in cases {
            let blend = locomotion_blend(speed, 2.0, 4.5);
            assert_eq!(blend.gait, gait, "speed {speed}");
            assert!((blend.playback_rate - rate).abs() < 1e-5, "speed {speed}");
        }
    }
}
