// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Logical-ID audio playback.
//!
//! Clips are looked up by [`ContentId`] in the campaign's [`AudioManifest`];
//! their paths are relative to the campaign directory, which must be the asset
//! root. Every sound is an entity with an [`AudioVoice`], so the mix can be
//! inspected without an audio device. Bevy playback components are attached
//! only when both an [`AssetServer`] and the [`AudioSource`] asset type exist.
//!
//! [`AudioPlugin`] is unrelated to `bevy::audio::AudioPlugin`, which still has
//! to be added (it is part of `DefaultPlugins`) for anything to be heard.

mod logic;
#[cfg(test)]
mod tests;

pub use logic::*;

use crate::area_loader::ActiveCampaign;
use crate::session::{
    AcruxSet, ClientSettings, GameSession, PlayAudioCue, SimEvent, ensure_session,
};
use acrux_domain::audio::{AudioBus, AudioClipDef, AudioManifest};
use acrux_domain::types::{ContentId, EntityUid};
use bevy::asset::AssetPath;
use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, GlobalVolume, PlaybackSettings, Volume,
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum one-shot cues sounding at once; further cues are dropped.
pub const MAX_ONE_SHOTS: usize = 16;
/// Duration of the cross-fade between area loops, in seconds.
pub const LOOP_FADE_SECS: f32 = 1.0;
/// A one-shot that never started playing (no device, missing file) is removed
/// after this many seconds.
pub const UNPLAYED_ONE_SHOT_SECS: f32 = 3.0;

/// Longest frame time applied to a fade, so a loading hitch does not skip it.
const MAX_FADE_STEP_SECS: f32 = 0.1;
/// Lead displacement per frame, in meters, below which no footsteps sound.
const MIN_STEP_DISPLACEMENT_M: f32 = 1e-3;

/// Which area loop a [`LoopVoice`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopChannel {
    /// The area's `music`.
    Music,
    /// The area's `ambience`.
    Ambience,
}

/// One sounding clip and the volume it is mixed at.
#[derive(Component, Debug, Clone)]
pub struct AudioVoice {
    /// Logical clip identifier.
    pub id: ContentId,
    /// Mixer bus.
    pub bus: AudioBus,
    /// Per-clip volume from the manifest.
    pub clip_volume: f32,
    /// Current linear volume, including settings and any fade.
    pub volume: f32,
}

/// A repeating area loop.
#[derive(Component, Debug, Clone, Copy)]
pub struct LoopVoice {
    /// Channel the loop occupies.
    pub channel: LoopChannel,
    /// Cross-fade gain in `[0, 1]`.
    pub gain: f32,
    /// `true` once replaced; the entity despawns when `gain` reaches zero.
    pub stopping: bool,
}

/// A cue that plays once and despawns.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct OneShotVoice {
    /// Seconds since the cue was requested.
    pub age_secs: f32,
}

/// Logical IDs that were requested but are not in the manifest.
///
/// Each is warned about once.
#[derive(Resource, Debug, Default)]
pub struct UnknownAudioIds(pub BTreeSet<ContentId>);

/// Strong handles that keep short clips loaded between plays.
#[derive(Resource, Default)]
struct ClipHandles(BTreeMap<String, Handle<AudioSource>>);

/// Logical-ID audio playback.
///
/// Add after inserting [`ActiveCampaign`] so its volume settings apply.
pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<UnknownAudioIds>()
            .init_resource::<ClipHandles>()
            .add_systems(
                Update,
                (
                    sync_area_loops,
                    queue_event_cues,
                    queue_footsteps,
                    play_cues,
                    update_voices,
                )
                    .chain()
                    .in_set(AcruxSet::Present),
            );
    }
}

fn lookup<'a>(
    manifest: &'a AudioManifest,
    id: &ContentId,
    unknown: &mut UnknownAudioIds,
) -> Option<&'a AudioClipDef> {
    let clip = manifest.get(id);
    if clip.is_none() && unknown.0.insert(id.clone()) {
        warn!("Unknown audio clip id '{id}'");
    }
    clip
}

/// Attaches Bevy playback components when audio assets can be loaded.
struct Loader<'a> {
    server: Option<&'a AssetServer>,
    assets_registered: bool,
    handles: &'a mut ClipHandles,
}

impl Loader<'_> {
    fn attach(
        &mut self,
        entity: &mut EntityCommands,
        clip: &AudioClipDef,
        settings: PlaybackSettings,
        volume: f32,
    ) {
        // Loading an unregistered asset type panics, so check before touching it.
        let Some(server) = self.server.filter(|_| self.assets_registered) else {
            return;
        };
        let handle = if let Some(handle) = self.handles.0.get(&clip.path) {
            handle.clone()
        } else {
            let path = match AssetPath::try_parse(&clip.path) {
                Ok(path) => path.into_owned(),
                Err(err) => {
                    warn!("Audio clip '{}' has an invalid path: {err}", clip.id);
                    return;
                }
            };
            let handle: Handle<AudioSource> = server.load(path);
            self.handles.0.insert(clip.path.clone(), handle.clone());
            handle
        };
        entity.insert((
            AudioPlayer::new(handle),
            settings.with_volume(Volume::Linear(volume)),
        ));
    }
}

/// Starts, keeps, or fades out the looping music and ambience of the loaded area.
#[allow(clippy::too_many_arguments)]
fn sync_area_loops(
    mut commands: Commands,
    campaign: Option<Res<ActiveCampaign>>,
    server: Option<Res<AssetServer>>,
    assets: Option<Res<Assets<AudioSource>>>,
    mut handles: ResMut<ClipHandles>,
    mut unknown: ResMut<UnknownAudioIds>,
    mut loops: Query<(&AudioVoice, &mut LoopVoice)>,
) {
    let area = match &campaign {
        Some(campaign) => {
            // Keep the current loops until an area has actually loaded.
            let Some(area) = campaign
                .loaded_area_id
                .as_ref()
                .and_then(|id| campaign.database.area(id))
            else {
                return;
            };
            Some((&campaign.database.audio, area))
        }
        None => None,
    };
    let mut loader = Loader {
        server: server.as_deref(),
        assets_registered: assets.is_some(),
        handles: &mut handles,
    };

    for channel in [LoopChannel::Music, LoopChannel::Ambience] {
        let wanted = area.and_then(|(manifest, area)| {
            let id = match channel {
                LoopChannel::Music => area.music.as_ref(),
                LoopChannel::Ambience => area.ambience.as_ref(),
            };
            id.and_then(|id| lookup(manifest, id, &mut unknown))
        });

        let mut playing = false;
        for (voice, mut state) in &mut loops {
            if state.channel != channel {
                continue;
            }
            // A loop that was fading out is revived rather than duplicated.
            let keep = !playing && wanted.is_some_and(|clip| clip.id == voice.id);
            playing |= keep;
            if state.stopping == keep {
                state.stopping = !keep;
            }
        }
        if let Some(clip) = wanted.filter(|_| !playing) {
            let mut entity = commands.spawn((
                AudioVoice {
                    id: clip.id.clone(),
                    bus: clip.bus,
                    clip_volume: clip.volume,
                    volume: 0.0,
                },
                LoopVoice {
                    channel,
                    gain: 0.0,
                    stopping: false,
                },
            ));
            loader.attach(&mut entity, clip, PlaybackSettings::LOOP, 0.0);
        }
    }
}

/// Turns simulation events into cue requests.
fn queue_event_cues(mut events: MessageReader<SimEvent>, mut cues: MessageWriter<PlayAudioCue>) {
    for event in events.read() {
        if let Some(Ok(id)) = cue_for_event(&event.0).map(ContentId::new) {
            cues.write(PlayAudioCue(id));
        }
    }
}

/// Requests a footstep at a walking or running cadence while the lead moves.
fn queue_footsteps(
    time: Option<Res<Time>>,
    session: Res<GameSession>,
    mut cadence: Local<FootstepCadence>,
    mut previous: Local<Option<(EntityUid, Vec2)>>,
    mut cues: MessageWriter<PlayAudioCue>,
) {
    let lead = session.0.party().map(|party| {
        let lead = party.lead();
        (lead.uid, Vec2::new(lead.position.x(), lead.position.z()))
    });
    // Compare positions too, so pushing against a wall stays silent.
    let moving = match (lead, *previous) {
        (Some((uid, now)), Some((last_uid, last))) => {
            uid == last_uid
                && session.0.is_moving(uid)
                && now.distance(last) > MIN_STEP_DISPLACEMENT_M
        }
        _ => false,
    };
    *previous = lead;

    let dt = time.map_or(0.0, |t| t.delta_secs());
    if cadence.advance(moving, session.0.is_running(), dt)
        && let Ok(id) = ContentId::new(CUE_FOOTSTEP)
    {
        cues.write(PlayAudioCue(id));
    }
}

/// Spawns a one-shot voice for each distinct cue requested this frame.
#[allow(clippy::too_many_arguments)]
fn play_cues(
    mut commands: Commands,
    mut cues: MessageReader<PlayAudioCue>,
    campaign: Option<Res<ActiveCampaign>>,
    settings: Res<ClientSettings>,
    server: Option<Res<AssetServer>>,
    assets: Option<Res<Assets<AudioSource>>>,
    mut handles: ResMut<ClipHandles>,
    mut unknown: ResMut<UnknownAudioIds>,
    sounding: Query<(), With<OneShotVoice>>,
) {
    let Some(campaign) = campaign else {
        cues.clear();
        return;
    };
    let mut loader = Loader {
        server: server.as_deref(),
        assets_registered: assets.is_some(),
        handles: &mut handles,
    };
    let mut count = sounding.iter().count();
    // Several members can report the same event at once; play it only once.
    let mut requested = BTreeSet::new();
    for PlayAudioCue(id) in cues.read() {
        if !requested.insert(id) {
            continue;
        }
        let Some(clip) = lookup(&campaign.database.audio, id, &mut unknown) else {
            continue;
        };
        if count >= MAX_ONE_SHOTS {
            continue;
        }
        count += 1;
        let volume = effective_volume(&settings.0.audio, clip.bus, clip.volume);
        let mut entity = commands.spawn((
            AudioVoice {
                id: clip.id.clone(),
                bus: clip.bus,
                clip_volume: clip.volume,
                volume,
            },
            OneShotVoice::default(),
        ));
        // Cues never loop, whatever the manifest says: nothing would stop them.
        loader.attach(&mut entity, clip, PlaybackSettings::DESPAWN, volume);
    }
}

/// Advances fades, applies live volume settings, and removes dead voices.
#[allow(clippy::type_complexity)]
fn update_voices(
    mut commands: Commands,
    time: Option<Res<Time>>,
    settings: Res<ClientSettings>,
    global: Option<Res<GlobalVolume>>,
    mut voices: Query<(
        Entity,
        &mut AudioVoice,
        Option<&mut LoopVoice>,
        Option<&mut OneShotVoice>,
        Option<&mut PlaybackSettings>,
        Option<&mut AudioSink>,
    )>,
) {
    let delta = time.as_ref().map(|t| t.delta_secs());
    // Without a clock there is nothing to fade over, so switch immediately.
    let fade_step = delta.map_or(1.0, |dt| dt.min(MAX_FADE_STEP_SECS) / LOOP_FADE_SECS);
    let global = global.map_or(Volume::Linear(1.0), |g| g.volume);

    for (entity, mut voice, looping, one_shot, playback, sink) in &mut voices {
        let mut gain = 1.0;
        if let Some(mut state) = looping {
            let target = if state.stopping { 0.0 } else { 1.0 };
            if state.gain != target {
                state.gain = if state.stopping {
                    (state.gain - fade_step).max(0.0)
                } else {
                    (state.gain + fade_step).min(1.0)
                };
            }
            if state.stopping && state.gain <= 0.0 {
                commands.entity(entity).despawn();
                continue;
            }
            gain = state.gain;
        }
        if let Some(mut one_shot) = one_shot {
            one_shot.age_secs += delta.unwrap_or(0.0);
            // Bevy despawns voices that have a sink once they finish.
            if sink.is_none() && one_shot.age_secs >= UNPLAYED_ONE_SHOT_SECS {
                commands.entity(entity).despawn();
                continue;
            }
        }

        let volume = effective_volume(&settings.0.audio, voice.bus, voice.clip_volume) * gain;
        if voice.volume != volume {
            voice.volume = volume;
        }
        // Playback settings seed a sink that has not been created yet.
        if let Some(mut playback) = playback
            && playback.volume != Volume::Linear(volume)
        {
            playback.volume = Volume::Linear(volume);
        }
        if let Some(mut sink) = sink {
            let target = Volume::Linear(volume) * global;
            if sink.volume() != target {
                sink.set_volume(target);
            }
        }
    }
}
