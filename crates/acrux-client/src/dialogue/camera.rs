// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shot / reverse-shot camera framing for dialogue.
//!
//! The pure parts ([`shot_for`], [`ShotDirector`], [`approach`]) decide where
//! the camera should be. [`DialogueCamera`] holds the smoothed pose and a
//! blend weight, and `drive_dialogue_camera` overrides the Third-Person camera
//! transform after the regular camera systems have run.

use bevy::prelude::*;

/// Eye height of the camera above the speaker's feet, meters.
pub const EYE_HEIGHT_M: f32 = 1.7;
/// Height the camera looks at on the framed face, meters.
pub const FACE_HEIGHT_M: f32 = 1.55;
/// Distance behind the shoulder, meters.
pub const BEHIND_M: f32 = 2.0;
/// Sideways offset past the shoulder, meters.
pub const SIDE_M: f32 = 0.6;
/// Rate of the exponential approach to the target shot, per second.
pub const SHOT_RATE: f32 = 5.0;
/// Seconds to blend into and out of the dialogue camera.
pub const BLEND_SECS: f32 = 0.5;

/// Which of the two alternating shots to frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShotKind {
    /// Behind the speaker's shoulder, looking at the listener.
    #[default]
    OverShoulder,
    /// Behind the listener's shoulder, looking back at the speaker.
    Reverse,
}

impl ShotKind {
    /// The other shot.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::OverShoulder => Self::Reverse,
            Self::Reverse => Self::OverShoulder,
        }
    }
}

/// Where the camera sits and what it looks at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    /// Eye position.
    pub position: Vec3,
    /// Point looked at.
    pub look_at: Vec3,
}

/// Camera behind `from`'s shoulder looking at `to`.
fn over_shoulder(from: Vec3, to: Vec3) -> CameraPose {
    let flat = Vec3::new(to.x - from.x, 0.0, to.z - from.z);
    // Coincident positions have no direction; fall back to facing +Z.
    let dir = flat.try_normalize().unwrap_or(Vec3::Z);
    let right = dir.cross(Vec3::Y);
    CameraPose {
        position: from - dir * BEHIND_M + right * SIDE_M + Vec3::Y * EYE_HEIGHT_M,
        look_at: Vec3::new(to.x, to.y + FACE_HEIGHT_M, to.z),
    }
}

/// The camera pose for a shot. Positions are feet positions.
///
/// `OverShoulder` sits behind `speaker_pos` looking at `listener_pos`;
/// `Reverse` sits behind `listener_pos` looking at `speaker_pos`.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::camera::{ShotKind, shot_for};
/// use bevy::prelude::Vec3;
///
/// let pose = shot_for(Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0), ShotKind::OverShoulder);
/// assert!(pose.position.z < 0.0);
/// assert!(pose.position.y > 1.0);
/// ```
#[must_use]
pub fn shot_for(speaker_pos: Vec3, listener_pos: Vec3, kind: ShotKind) -> CameraPose {
    match kind {
        ShotKind::OverShoulder => over_shoulder(speaker_pos, listener_pos),
        ShotKind::Reverse => over_shoulder(listener_pos, speaker_pos),
    }
}

/// Chooses the shot as the conversation proceeds.
///
/// An NPC line is framed over the party member's shoulder; a party member's
/// line, speaker switch, or check result is framed from behind the NPC. Each
/// change of speaker therefore flips the shot.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::camera::{ShotDirector, ShotKind};
///
/// let mut director = ShotDirector::default();
/// assert_eq!(director.node_shown(false), ShotKind::OverShoulder);
/// assert_eq!(director.check_rolled(), ShotKind::Reverse);
/// assert_eq!(director.node_shown(false), ShotKind::OverShoulder);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShotDirector {
    kind: ShotKind,
}

impl ShotDirector {
    /// Current shot.
    #[must_use]
    pub const fn kind(&self) -> ShotKind {
        self.kind
    }

    /// A node was shown; `speaker_is_party` when a party member speaks it.
    pub fn node_shown(&mut self, speaker_is_party: bool) -> ShotKind {
        self.kind = if speaker_is_party {
            ShotKind::Reverse
        } else {
            ShotKind::OverShoulder
        };
        self.kind
    }

    /// A check was rolled by the party.
    pub fn check_rolled(&mut self) -> ShotKind {
        self.kind = ShotKind::Reverse;
        self.kind
    }

    /// Another member now speaks for the party.
    pub fn speaker_changed(&mut self) -> ShotKind {
        self.check_rolled()
    }

    /// The conversation began; frame the NPC first.
    pub fn reset(&mut self) {
        self.kind = ShotKind::OverShoulder;
    }
}

/// Moves `current` toward `target` by an exponential approach over `dt`.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::camera::{CameraPose, approach};
/// use bevy::prelude::Vec3;
///
/// let a = CameraPose { position: Vec3::ZERO, look_at: Vec3::Z };
/// let b = CameraPose { position: Vec3::X * 10.0, look_at: Vec3::Z };
/// let step = approach(a, b, 0.1);
/// assert!(step.position.x > 0.0 && step.position.x < 10.0);
/// ```
#[must_use]
pub fn approach(current: CameraPose, target: CameraPose, dt: f32) -> CameraPose {
    let t = 1.0 - (-SHOT_RATE * dt.max(0.0)).exp();
    CameraPose {
        position: current.position.lerp(target.position, t),
        look_at: current.look_at.lerp(target.look_at, t),
    }
}

/// Linear blend of two poses.
#[must_use]
pub fn blend(from: CameraPose, to: CameraPose, weight: f32) -> CameraPose {
    CameraPose {
        position: from.position.lerp(to.position, weight),
        look_at: from.look_at.lerp(to.look_at, weight),
    }
}

/// Dialogue camera state shared between the event system and the driver.
#[derive(Resource, Debug, Clone, Default)]
pub struct DialogueCamera {
    /// Whether a conversation wants the dialogue shots.
    pub active: bool,
    /// Shot selection.
    pub director: ShotDirector,
    /// Feet position of the speaking party member.
    pub speaker_pos: Option<Vec3>,
    /// Feet position of the NPC (or a point in front of the lead).
    pub npc_pos: Option<Vec3>,
    /// Smoothed pose, once a shot has been framed.
    pub current: Option<CameraPose>,
    /// Camera mode to restore when the conversation ends.
    pub saved_mode: Option<acrux_domain::config::CameraMode>,
    /// Blend between the regular camera (`0`) and the dialogue shot (`1`).
    pub weight: f32,
}

impl DialogueCamera {
    /// The pose the current shot calls for.
    #[must_use]
    pub fn target(&self) -> Option<CameraPose> {
        Some(shot_for(
            self.speaker_pos?,
            self.npc_pos?,
            self.director.kind(),
        ))
    }

    /// Advances smoothing and the blend weight; returns the pose to apply on
    /// top of `base`, if the dialogue camera is in effect.
    pub fn step(&mut self, base: CameraPose, dt: f32) -> Option<CameraPose> {
        let goal = if self.active { 1.0 } else { 0.0 };
        let delta = dt / BLEND_SECS;
        self.weight = if self.weight < goal {
            (self.weight + delta).min(goal)
        } else {
            (self.weight - delta).max(goal)
        };
        if !self.active && self.weight <= 0.0 {
            self.current = None;
            return None;
        }
        if self.active
            && let Some(target) = self.target()
        {
            self.current = Some(match self.current {
                Some(current) => approach(current, target, dt),
                None => base,
            });
        }
        let current = self.current?;
        let eased = self.weight * self.weight * (3.0 - 2.0 * self.weight);
        Some(blend(base, current, eased))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shot_for_with_positions_offsets_behind_and_aside() {
        let speaker = Vec3::new(1.0, 2.0, 0.0);
        let listener = Vec3::new(1.0, 2.0, 5.0);
        let over = shot_for(speaker, listener, ShotKind::OverShoulder);
        // Behind the speaker (away from the listener), to one side, at eye height.
        assert!((over.position.z - (speaker.z - BEHIND_M)).abs() < 1e-4);
        assert!((over.position.x - speaker.x).abs() - SIDE_M < 1e-4);
        assert!((over.position.x - speaker.x).abs() > 0.1);
        assert!((over.position.y - (speaker.y + EYE_HEIGHT_M)).abs() < 1e-4);
        assert_eq!(over.look_at, Vec3::new(1.0, 2.0 + FACE_HEIGHT_M, 5.0));
        // The reverse shot is the same shot with the roles swapped.
        let reverse = shot_for(speaker, listener, ShotKind::Reverse);
        assert!(reverse.position.z > listener.z);
        assert_eq!(reverse.look_at.z, speaker.z);
    }

    #[test]
    fn test_shot_for_with_coincident_positions_is_finite() {
        for kind in [ShotKind::OverShoulder, ShotKind::Reverse] {
            let pose = shot_for(Vec3::ONE, Vec3::ONE, kind);
            assert!(pose.position.is_finite() && pose.look_at.is_finite());
            assert!(pose.position.distance(pose.look_at) > 0.5);
        }
    }

    #[test]
    fn test_shot_director_with_speaker_changes_alternates() {
        let mut director = ShotDirector::default();
        let kinds = [
            director.node_shown(false),
            director.check_rolled(),
            director.node_shown(false),
            director.node_shown(true),
            director.speaker_changed(),
        ];
        use ShotKind::{OverShoulder as O, Reverse as R};
        assert_eq!(kinds, [O, R, O, R, R]);
        director.reset();
        assert_eq!(director.kind(), O);
    }

    #[test]
    fn test_step_with_start_and_end_blends_in_and_releases() {
        let base = CameraPose {
            position: Vec3::new(0.0, 5.0, -5.0),
            look_at: Vec3::ZERO,
        };
        let mut cam = DialogueCamera {
            active: true,
            speaker_pos: Some(Vec3::ZERO),
            npc_pos: Some(Vec3::new(0.0, 0.0, 4.0)),
            ..Default::default()
        };
        let first = cam.step(base, 0.1);
        assert!(first.is_some());
        for _ in 0..40 {
            cam.step(base, 0.05);
        }
        let settled = cam.step(base, 0.05);
        let (got, want) = (settled.map(|p| p.look_at), cam.target().map(|p| p.look_at));
        assert!(
            got.zip(want).is_some_and(|(a, b)| a.distance(b) < 0.01),
            "{got:?} vs {want:?}"
        );
        cam.active = false;
        for _ in 0..20 {
            cam.step(base, 0.05);
        }
        assert!(cam.step(base, 0.05).is_none());
        assert!(cam.current.is_none());
    }
}
