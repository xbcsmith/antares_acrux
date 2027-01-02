// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure audio decisions: volume mixing, event-to-cue mapping, and footstep cadence.

use acrux_domain::audio::AudioBus;
use acrux_domain::config::AudioConfig;
use acrux_domain::interaction::InteractableKind;
use acrux_protocol::GameEvent;

/// Cue played when the Lead Character changes.
pub const CUE_LEAD_SWITCH: &str = "lead_switch";
/// Cue played when the party is ordered to move.
pub const CUE_MOVE_ORDER: &str = "move_order";
/// Cue played when movement is blocked or a command is rejected.
pub const CUE_BLOCKED: &str = "blocked";
/// Cue played when talking to an NPC.
pub const CUE_INTERACT_NPC: &str = "interact_npc";
/// Cue played when engaging a monster.
pub const CUE_INTERACT_MONSTER: &str = "interact_monster";
/// Cue played when using a door.
pub const CUE_INTERACT_DOOR: &str = "interact_door";
/// Cue played when opening a container.
pub const CUE_INTERACT_CONTAINER: &str = "interact_container";
/// Cue played when picking at a ground item.
pub const CUE_INTERACT_ITEM: &str = "interact_item";
/// Cue played repeatedly while the Lead Character walks or runs.
pub const CUE_FOOTSTEP: &str = "footstep";

/// Seconds between footsteps while walking.
pub const WALK_STEP_SECS: f32 = 0.5;
/// Seconds between footsteps while running.
pub const RUN_STEP_SECS: f32 = 0.32;

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Configured volume of one mixer bus, without the master volume.
///
/// # Examples
///
/// ```
/// use acrux_client::audio::bus_volume;
/// use acrux_domain::audio::AudioBus;
/// use acrux_domain::config::AudioConfig;
///
/// let config = AudioConfig::default();
/// assert_eq!(bus_volume(&config, AudioBus::Music), config.music_volume);
/// ```
#[must_use]
pub const fn bus_volume(config: &AudioConfig, bus: AudioBus) -> f32 {
    match bus {
        AudioBus::Music => config.music_volume,
        AudioBus::Ambient => config.ambient_volume,
        AudioBus::Sfx => config.sfx_volume,
        AudioBus::Ui => config.ui_volume,
    }
}

/// Linear playback volume: `master * bus * clip`, each clamped to `[0, 1]`.
///
/// Non-finite factors silence the clip.
///
/// # Examples
///
/// ```
/// use acrux_client::audio::effective_volume;
/// use acrux_domain::audio::AudioBus;
/// use acrux_domain::config::AudioConfig;
///
/// let config = AudioConfig {
///     master_volume: 0.5,
///     sfx_volume: 0.5,
///     ..AudioConfig::default()
/// };
/// assert_eq!(effective_volume(&config, AudioBus::Sfx, 0.5), 0.125);
/// ```
#[must_use]
pub fn effective_volume(config: &AudioConfig, bus: AudioBus, clip_volume: f32) -> f32 {
    unit(config.master_volume) * unit(bus_volume(config, bus)) * unit(clip_volume)
}

/// Logical cue ID announcing `event`, if it makes a sound.
///
/// # Examples
///
/// ```
/// use acrux_client::audio::{CUE_BLOCKED, cue_for_event};
/// use acrux_protocol::GameEvent;
///
/// let event = GameEvent::CommandRejected { reason: "no party".into() };
/// assert_eq!(cue_for_event(&event), Some(CUE_BLOCKED));
/// ```
#[must_use]
pub const fn cue_for_event(event: &GameEvent) -> Option<&'static str> {
    match event {
        GameEvent::LeadChanged { .. } => Some(CUE_LEAD_SWITCH),
        GameEvent::MoveOrdered { .. } => Some(CUE_MOVE_ORDER),
        GameEvent::MovementBlocked { .. }
        | GameEvent::DoorLocked { .. }
        | GameEvent::CommandRejected { .. } => Some(CUE_BLOCKED),
        GameEvent::Interacted { kind, .. } => Some(match kind {
            InteractableKind::Npc => CUE_INTERACT_NPC,
            InteractableKind::Monster => CUE_INTERACT_MONSTER,
            InteractableKind::Door => CUE_INTERACT_DOOR,
            InteractableKind::Container | InteractableKind::Body => CUE_INTERACT_CONTAINER,
            InteractableKind::GroundItem => CUE_INTERACT_ITEM,
        }),
        GameEvent::AreaLoaded { .. }
        | GameEvent::EntityMoved { .. }
        | GameEvent::InteractionQueued { .. }
        | GameEvent::InteractionCancelled { .. }
        | GameEvent::FormationChanged { .. }
        | GameEvent::FollowModeChanged { .. }
        | GameEvent::MemberHoldChanged { .. }
        | GameEvent::DoorStateChanged { .. }
        | GameEvent::AlertChanged { .. }
        | GameEvent::TriggerEntered { .. }
        | GameEvent::CompanionCaughtUp { .. }
        | GameEvent::Combat(_)
        | GameEvent::Economy(_)
        | GameEvent::Save(_)
        | GameEvent::Companion(_)
        | GameEvent::Quest(_)
        | GameEvent::Dialogue(_)
        | GameEvent::Build(_)
        | GameEvent::Stronghold(_)
        | GameEvent::Journal(_)
        | GameEvent::Automap(_)
        | GameEvent::Script(_) => None,
    }
}

/// Timer deciding when the next footstep sounds.
#[derive(Debug, Clone, Copy, Default)]
pub struct FootstepCadence {
    elapsed: f32,
}

impl FootstepCadence {
    /// Advances by `dt` seconds and returns `true` when a step should sound.
    ///
    /// The first step sounds half an interval after movement starts; stopping
    /// resets the timer.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::audio::{FootstepCadence, WALK_STEP_SECS};
    ///
    /// let mut cadence = FootstepCadence::default();
    /// assert!(!cadence.advance(true, false, 0.01));
    /// assert!(cadence.advance(true, false, WALK_STEP_SECS / 2.0));
    /// ```
    pub fn advance(&mut self, moving: bool, running: bool, dt: f32) -> bool {
        if !moving {
            self.elapsed = 0.0;
            return false;
        }
        let interval = if running {
            RUN_STEP_SECS
        } else {
            WALK_STEP_SECS
        };
        if self.elapsed == 0.0 {
            self.elapsed = interval / 2.0;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed < interval {
            return false;
        }
        // Keep the remainder, but never queue up a burst after a long frame.
        self.elapsed = (self.elapsed - interval).clamp(f32::EPSILON, interval / 2.0);
        true
    }
}
