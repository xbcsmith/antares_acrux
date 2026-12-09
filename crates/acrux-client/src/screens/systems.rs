// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Bevy systems that open, close, and feed the management screens.
//!
//! None of these needs a window or `egui`, so they run under `MinimalPlugins`.

use super::feedback::describe_event;
use super::routing::{EscapeAction, Hotkey, Screen, escape_action, npc_roles, press_hotkey};
use super::saves::SaveDirectory;
use super::state::ScreenState;
use crate::area_loader::{ActiveCampaign, AreaActorEntity, AreaInteractableEntity};
use crate::party::PartySpawnState;
use crate::session::{
    ClientSettings, GameLog, GameSession, InteractableEntity, PartyAvatar, SimCommand, SimEvent,
    UiPointerState, key_code,
};
use acrux_domain::interaction::PropKind;
use acrux_domain::inventory::Inventory;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::{GameCommand, GameEvent};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// NPCs and containers that screens can open, by interactable identifier.
#[derive(Resource, Debug, Default)]
pub struct ScreenTargets {
    /// Interactable to the NPC definition it represents.
    pub npcs: BTreeMap<EntityUid, ContentId>,
    /// Interactables that are containers.
    pub containers: BTreeSet<EntityUid>,
}

/// Opens screens from hotkeys and handles Escape.
///
/// A screen always closes first; with none open, Escape is left to the
/// exploration input while orders are active and otherwise opens the pause
/// menu. The key press is consumed when this system acts on it.
pub fn handle_hotkeys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    session: Res<GameSession>,
    mut state: ResMut<ScreenState>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    let Some(party) = session.0.party() else {
        return;
    };
    // A conversation owns the keyboard: Escape leaves it instead of pausing.
    if session.0.dialogue_active() {
        return;
    }
    let controls = &settings.0.controls;
    let in_combat = session.0.combat_active();
    for (key, hotkey) in [
        (controls.open_inventory, Hotkey::Inventory),
        (controls.open_spellbook, Hotkey::SpellBook),
        (controls.rest, Hotkey::Rest),
        (controls.character_creation, Hotkey::Creation),
        (controls.level_up, Hotkey::LevelUp),
    ] {
        if keys.just_pressed(key_code(key)) && press_hotkey(&mut state.stack, hotkey, in_combat) {
            state.notice = None;
        }
    }
    let cancel = key_code(controls.cancel);
    if !keys.just_pressed(cancel) {
        return;
    }
    let orders = party.members().iter().any(|m| session.0.is_moving(m.uid));
    match escape_action(!state.stack.is_empty(), orders) {
        EscapeAction::CloseTop => {
            state.stack.close_top();
            keys.clear_just_pressed(cancel);
        }
        EscapeAction::OpenPause => {
            for command in state.open(Screen::Pause) {
                commands_out.write(SimCommand(command));
            }
            keys.clear_just_pressed(cancel);
        }
        EscapeAction::PassThrough => {}
    }
}

/// Opens a merchant, inn, temple, trainer, or container screen when the
/// party interacts with one.
pub fn open_from_interactions(
    mut events: MessageReader<SimEvent>,
    targets: Res<ScreenTargets>,
    session: Res<GameSession>,
    mut state: ResMut<ScreenState>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    for SimEvent(event) in events.read() {
        let GameEvent::Interacted { target_uid, .. } = event else {
            continue;
        };
        if session.0.combat_active() {
            continue;
        }
        let screen = if let Some(npc) = targets
            .npcs
            .get(target_uid)
            .and_then(|id| session.0.rules().npcs.get(id))
        {
            npc_roles(&npc.features).first().map(|role| Screen::Npc {
                npc_id: npc.id.clone(),
                role: *role,
            })
        } else if targets.containers.contains(target_uid) {
            Some(Screen::Container { uid: *target_uid })
        } else {
            None
        };
        if let Some(screen) = screen {
            for command in state.open(screen) {
                commands_out.write(SimCommand(command));
            }
        }
    }
}

/// Logs economy and save events and lets the screens note what changed.
pub fn observe_events(
    mut events: MessageReader<SimEvent>,
    session: Res<GameSession>,
    mut state: ResMut<ScreenState>,
    mut log: ResMut<GameLog>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    for SimEvent(event) in events.read() {
        state.observe(event);
        for command in state.observe_build(event) {
            commands_out.write(SimCommand(command));
        }
        let name_of = |uid: EntityUid| {
            session
                .0
                .party()
                .and_then(|p| p.member(uid))
                .map_or_else(|| "Someone".to_string(), |m| m.name.clone())
        };
        if let Some(line) = describe_event(event, &name_of, session.0.rules()) {
            log.push(line);
        }
    }
}

/// Registers NPC and container interactables with the screens (and the
/// simulation, for containers) as the area spawns them.
#[allow(clippy::type_complexity)]
pub fn register_targets(
    campaign: Option<Res<ActiveCampaign>>,
    added: Query<
        (
            &InteractableEntity,
            Option<&AreaActorEntity>,
            Option<&AreaInteractableEntity>,
        ),
        Added<InteractableEntity>,
    >,
    mut targets: ResMut<ScreenTargets>,
    mut session: ResMut<GameSession>,
) {
    let Some(area) = campaign
        .as_deref()
        .and_then(|c| c.loaded_area_id.as_ref().and_then(|id| c.database.area(id)))
    else {
        return;
    };
    for (entity, actor, prop) in &added {
        if let Some(actor) = actor
            && let Some(definition) = area
                .actors
                .iter()
                .find(|a| a.id == actor.actor_id)
                .and_then(|a| a.definition_id.clone())
        {
            targets.npcs.insert(entity.uid, definition);
        }
        if let Some(prop) = prop
            && let Some(def) = area.interactables.iter().find(|d| d.id == prop.def_id)
            && def.kind == PropKind::Container
        {
            let mut contents = Inventory::default();
            for item in &def.contents {
                if contents.add(item.clone(), 0).is_err() {
                    break;
                }
            }
            session.0.register_container(entity.uid, contents);
            targets.containers.insert(entity.uid);
        }
    }
}

/// Closes screens that cannot be used in tactical combat.
pub fn enforce_combat_gating(session: Res<GameSession>, mut state: ResMut<ScreenState>) {
    if session.0.combat_active() && !state.stack.is_empty() {
        state.stack.retain_combat_allowed();
    }
}

/// Keeps the world from reacting to the pointer while a screen is open.
pub fn block_world_pointer(state: Res<ScreenState>, mut pointer: ResMut<UiPointerState>) {
    if !state.stack.is_empty() && !pointer.over_ui {
        pointer.over_ui = true;
    }
}

/// Tells the simulation which area the party is in, so saves record it.
pub fn announce_area(
    spawned: Res<PartySpawnState>,
    mut last: Local<Option<ContentId>>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if spawned.spawned_area != *last {
        last.clone_from(&spawned.spawned_area);
        if let Some(area_id) = spawned.spawned_area.clone() {
            commands_out.write(SimCommand(GameCommand::LoadArea { area_id }));
        }
    }
}

/// Points the simulation at the save directory once.
pub fn configure_save_dir(dir: Option<Res<SaveDirectory>>, mut session: ResMut<GameSession>) {
    if let Some(dir) = dir {
        session.0.set_save_dir(dir.0.clone());
    }
}

/// After a load, rebuilds the world around the restored party: switches area
/// when the save was made elsewhere, then respawns the avatars from the
/// restored party without spawning a new one.
pub fn apply_loaded_game(
    mut commands: Commands,
    mut state: ResMut<ScreenState>,
    mut campaign: Option<ResMut<ActiveCampaign>>,
    mut spawn: ResMut<PartySpawnState>,
    avatars: Query<Entity, With<PartyAvatar>>,
) {
    let Some(requested) = state.reload_area.clone() else {
        return;
    };
    let Some(campaign) = campaign.as_deref_mut() else {
        state.reload_area = None;
        return;
    };
    let target = requested.unwrap_or_else(|| campaign.active_area_id.clone());
    if campaign.active_area_id != target {
        campaign.active_area_id = target.clone();
    }
    // Wait until the area itself is in place; the avatars follow.
    if campaign.loaded_area_id.as_ref() != Some(&target) {
        return;
    }
    for entity in &avatars {
        commands.entity(entity).despawn();
    }
    spawn.keep_party = true;
    spawn.spawned_area = None;
    state.reload_area = None;
}
