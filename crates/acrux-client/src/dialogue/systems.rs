// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! ECS systems for the dialogue UI: event ingestion, keyboard input, the
//! overlay clock, and the camera driver.

use super::camera::{CameraPose, DialogueCamera};
use super::roll_overlay::{RollInfo, RollOverlay};
use super::view::{DialogueView, MemberInfo, number_for_key};
use crate::session::{CameraState, ClientSettings, GameSession, MainCamera, SimCommand, SimEvent};
use acrux_domain::config::CameraMode;
use acrux_domain::party::Party;
use acrux_domain::types::EntityUid;
use acrux_protocol::companion::CompanionEvent;
use acrux_protocol::dialogue::{DialogueCommand, DialogueEvent};
use acrux_protocol::{GameCommand, GameEvent};
use bevy::prelude::*;

/// How far in front of the lead the NPC is assumed to stand when the
/// conversation has no NPC entity, meters.
const NO_NPC_DISTANCE_M: f32 = 3.0;

/// The party as the speaker strip sees it.
pub(crate) fn members_info(party: &Party) -> Vec<MemberInfo> {
    party
        .members()
        .iter()
        .map(|m| MemberInfo {
            uid: m.uid,
            name: m.name.clone(),
            position: Vec3::from_array(m.position.to_array()),
            alive: m.sheet.as_ref().map_or(m.hp > 0, |s| s.is_alive()),
        })
        .collect()
}

/// Where the NPC stands: its entity, else a point in front of the lead.
pub(crate) fn npc_anchor(session: &GameSession, npc: Option<EntityUid>) -> Option<Vec3> {
    if let Some(i) = npc.and_then(|uid| session.0.interactable(uid)) {
        return Some(Vec3::from_array(i.position.to_array()));
    }
    let lead = session.0.party()?.lead();
    let feet = Vec3::from_array(lead.position.to_array());
    let forward = Vec3::new(lead.yaw_rad.sin(), 0.0, lead.yaw_rad.cos());
    Some(feet + forward * NO_NPC_DISTANCE_M)
}

/// Folds dialogue and camp scene events into the view, overlay, and camera.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ingest_events(
    mut events: MessageReader<SimEvent>,
    session: Res<GameSession>,
    mut view: ResMut<DialogueView>,
    mut overlay: ResMut<RollOverlay>,
    mut shots: ResMut<DialogueCamera>,
    mut camera: ResMut<CameraState>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    let party = session.0.party();
    let name = |uid: EntityUid| {
        party
            .and_then(|p| p.member(uid))
            .map_or_else(|| "Someone".to_string(), |m| m.name.clone())
    };
    for SimEvent(event) in events.read() {
        match event {
            GameEvent::Dialogue(dialogue) => {
                view.apply(dialogue, &name);
                match dialogue {
                    DialogueEvent::Started { .. } => {
                        // Frame the talk from the Third-Person camera and
                        // remember where to return to.
                        if shots.saved_mode.is_none() {
                            shots.saved_mode = Some(camera.mode);
                        }
                        camera.mode = CameraMode::ThirdPerson;
                        shots.active = true;
                        shots.director.reset();
                    }
                    DialogueEvent::NodeShown { speaker, .. } => {
                        let is_party =
                            party.is_some_and(|p| p.members().iter().any(|m| &m.name == speaker));
                        shots.director.node_shown(is_party);
                    }
                    DialogueEvent::CheckRolled { .. } => {
                        shots.director.check_rolled();
                        if let Some(info) = RollInfo::from_event(dialogue) {
                            overlay.start(info);
                        }
                    }
                    DialogueEvent::SpeakerChanged { .. } => {
                        shots.director.speaker_changed();
                    }
                    DialogueEvent::Ended { .. } => {
                        shots.active = false;
                        if let Some(mode) = shots.saved_mode.take() {
                            camera.mode = mode;
                        }
                    }
                }
            }
            GameEvent::Companion(CompanionEvent::CampScene {
                dialogue_id: Some(tree_id),
                ..
            }) if !session.0.dialogue_active() && !view.active => {
                commands_out.write(SimCommand(GameCommand::Dialogue(DialogueCommand::Begin {
                    tree_id: tree_id.clone(),
                    npc_uid: None,
                })));
            }
            _ => {}
        }
    }
}

/// Keeps the shot positions on the speaker and NPC.
pub(crate) fn update_shot_positions(
    session: Res<GameSession>,
    view: Res<DialogueView>,
    mut shots: ResMut<DialogueCamera>,
) {
    if !view.active {
        return;
    }
    let speaker = view
        .active_member
        .and_then(|uid| session.0.party().and_then(|p| p.member(uid)))
        .map(|m| Vec3::from_array(m.position.to_array()));
    shots.speaker_pos = speaker;
    shots.npc_pos = npc_anchor(&session, view.npc_uid);
}

/// Number keys pick a reply; the cancel key leaves the conversation.
pub(crate) fn dialogue_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    view: Res<DialogueView>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if !view.active {
        return;
    }
    let cancel = crate::session::key_code(settings.0.controls.keys.cancel);
    if keys.just_pressed(cancel) {
        keys.clear_just_pressed(cancel);
        commands_out.write(SimCommand(GameCommand::Dialogue(DialogueCommand::End)));
        return;
    }
    let number = keys.get_just_pressed().find_map(|k| number_for_key(*k));
    if let Some(index) = number.and_then(|n| view.choice_for_number(n)) {
        commands_out.write(SimCommand(GameCommand::Dialogue(DialogueCommand::Choose {
            index,
        })));
    }
}

/// Advances the roll overlay on real frame time, so it plays while the
/// simulation clock is frozen.
pub(crate) fn tick_overlay(time: Res<Time>, mut overlay: ResMut<RollOverlay>) {
    overlay.advance(time.delta_secs());
}

/// Overrides the camera transform with the shot, after the regular camera
/// systems wrote theirs.
pub(crate) fn drive_dialogue_camera(
    time: Res<Time>,
    state: Res<CameraState>,
    mut shots: ResMut<DialogueCamera>,
    mut cameras: Query<&mut Transform, With<MainCamera>>,
) {
    for mut transform in &mut cameras {
        let base = CameraPose {
            position: transform.translation,
            look_at: state.focus,
        };
        if let Some(pose) = shots.step(base, time.delta_secs()) {
            *transform =
                Transform::from_translation(pose.position).looking_at(pose.look_at, Vec3::Y);
        }
    }
}
