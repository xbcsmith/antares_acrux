// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Bevy systems that open, close, and feed the management screens.
//!
//! None of these needs a window or `egui`, so they run under `MinimalPlugins`.

use super::feedback::describe_event;
use super::routing::{EscapeAction, Hotkey, Screen, escape_action, npc_roles, press_hotkey};
use super::saves::SaveDirectory;
use super::state::{ResetKeyMap, ScreenState};
use super::stronghold_feedback::describe_stronghold_event;
use crate::area_loader::{ActiveCampaign, AreaActorEntity, AreaInteractableEntity};
use crate::party::PartySpawnState;
use crate::screens::NpcRole;
use crate::session::{
    ClientSettings, GameLog, GameSession, InteractableEntity, SimCommand, SimEvent, UiPointerState,
    input_key, key_code,
};
use acrux_domain::config::KeyMap;
use acrux_domain::interaction::PropKind;
use acrux_domain::inventory::Inventory;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::dialogue::DialogueCommand;
use acrux_protocol::save::SaveCommand;
use acrux_protocol::script::{ScriptNotice, ServiceKind};
use acrux_protocol::{GameCommand, GameEvent};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Slot written by the quick save key and read by the quick load key.
pub const QUICKSAVE_SLOT: &str = "quicksave";
/// Slot written whenever the party enters an area.
pub const AUTOSAVE_SLOT: &str = "autosave";

/// Marks that the game starts on the title screen. The binary adds it; tests
/// and headless runs start in the world.
#[derive(Resource, Debug, Default)]
pub struct ShowTitle;

/// Opens the title screen when the game starts with [`ShowTitle`].
pub fn open_title(
    show: Option<Res<ShowTitle>>,
    mut state: ResMut<ScreenState>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if show.is_none() {
        return;
    }
    for command in state.open(Screen::Title) {
        commands_out.write(SimCommand(command));
    }
}

/// Saves to the autosave slot once the party stands in an area it just
/// entered. Skipped during combat and conversations, which cannot be saved.
pub fn autosave(
    mut state: ResMut<ScreenState>,
    session: Res<GameSession>,
    spawn: Res<PartySpawnState>,
    campaign: Option<Res<ActiveCampaign>>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if !state.autosave_pending {
        return;
    }
    if session.0.combat_active() || session.0.dialogue_active() {
        state.autosave_pending = false;
        return;
    }
    let arrived = match (&spawn.spawned_area, campaign.as_deref()) {
        (Some(spawned), Some(campaign)) => campaign.loaded_area_id.as_ref() == Some(spawned),
        // Without a campaign (tests) the area is whatever the simulation holds.
        (_, None) => true,
        _ => false,
    };
    if !arrived || state.stack.top() == Some(&Screen::Title) {
        return;
    }
    state.autosave_pending = false;
    commands_out.write(SimCommand(GameCommand::Save(SaveCommand::Save {
        slot: AUTOSAVE_SLOT.to_string(),
    })));
}

/// The game as it stood when the party first arrived, kept so New Game can
/// start over without reloading the campaign.
#[derive(Resource, Debug, Default)]
pub struct NewGameSnapshot(pub Option<acrux_protocol::snapshot::GameSnapshot>);

/// Keeps the opening state of the game once the party has arrived in the first
/// area. The world waits behind the title screen, so nothing has happened yet.
pub fn capture_new_game(
    mut kept: ResMut<NewGameSnapshot>,
    session: Res<GameSession>,
    spawn: Res<PartySpawnState>,
    campaign: Option<Res<ActiveCampaign>>,
) {
    if kept.0.is_some() || session.0.party().is_none() {
        return;
    }
    let arrived = match (&spawn.spawned_area, campaign.as_deref()) {
        (Some(spawned), Some(campaign)) => campaign.loaded_area_id.as_ref() == Some(spawned),
        (_, None) => true,
        _ => false,
    };
    if arrived && !session.0.combat_active() && !session.0.dialogue_active() {
        kept.0 = Some(session.0.snapshot());
    }
}

/// Carries out New Game: the simulation goes back to the opening state and the
/// world is rebuilt around it, as after a load. Refused during combat, which a
/// restore would leave running. With nothing kept yet the game is unplayed, so
/// the title simply closes.
pub fn apply_new_game(
    mut state: ResMut<ScreenState>,
    kept: Res<NewGameSnapshot>,
    mut session: ResMut<GameSession>,
) {
    if !std::mem::take(&mut state.new_game_requested) {
        return;
    }
    if session.0.combat_active() {
        state.notice = Some("Not during combat.".to_string());
        return;
    }
    if let Some(snapshot) = &kept.0 {
        let area = snapshot.area_id.clone();
        if let Err(err) = session.0.restore(snapshot.clone()) {
            state.notice = Some(format!("Could not start a new game: {err}"));
            return;
        }
        state.reload_area = Some(area);
    }
    state.stack.clear();
    state.title_resume = false;
    state.title_load = false;
}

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
    // The title screen owns it too: nothing opens over it and Escape is ignored.
    if session.0.dialogue_active() || state.stack.top() == Some(&Screen::Title) {
        return;
    }
    let controls = &settings.0.controls;
    let in_combat = session.0.combat_active();
    let has_keep = session.0.stronghold_definition().is_some();
    for (key, hotkey) in [
        (controls.keys.open_inventory, Hotkey::Inventory),
        (controls.keys.open_spellbook, Hotkey::SpellBook),
        (controls.keys.open_journal, Hotkey::Journal),
        (controls.keys.open_automap, Hotkey::Automap),
        (controls.keys.rest, Hotkey::Rest),
        (controls.keys.character_creation, Hotkey::Creation),
        (controls.keys.level_up, Hotkey::LevelUp),
        (controls.keys.stronghold, Hotkey::Stronghold),
    ] {
        if hotkey == Hotkey::Stronghold && !has_keep {
            continue;
        }
        if keys.just_pressed(key_code(key)) && press_hotkey(&mut state.stack, hotkey, in_combat) {
            state.notice = None;
        }
    }
    for (key, command) in [
        (
            controls.keys.quick_save,
            SaveCommand::Save {
                slot: QUICKSAVE_SLOT.to_string(),
            },
        ),
        (
            controls.keys.quick_load,
            SaveCommand::Load {
                slot: QUICKSAVE_SLOT.to_string(),
            },
        ),
    ] {
        if keys.just_pressed(key_code(key)) {
            commands_out.write(SimCommand(GameCommand::Save(command)));
        }
    }
    let cancel = key_code(controls.keys.cancel);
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
        if session.0.combat_active() {
            continue;
        }
        // A conversation can ask for a service screen outright.
        if let GameEvent::Script(ScriptNotice::ServiceRequested { npc_id, service }) = event {
            if session.0.dialogue_active() {
                commands_out.write(SimCommand(GameCommand::Dialogue(DialogueCommand::End)));
            }
            let role = match service {
                ServiceKind::Inn => NpcRole::Inn,
                ServiceKind::Merchant => NpcRole::Merchant,
                ServiceKind::Temple => NpcRole::Temple,
                ServiceKind::Training => NpcRole::Training,
            };
            let npc_id = npc_id.clone();
            for command in state.open(Screen::Npc { npc_id, role }) {
                commands_out.write(SimCommand(command));
            }
            continue;
        }
        let GameEvent::Interacted { target_uid, .. } = event else {
            continue;
        };
        let screen = if let Some(npc) = targets
            .npcs
            .get(target_uid)
            .and_then(|id| session.0.rules().npcs.get(id))
        {
            if npc.dialogue_id.is_some() || session.0.dialogue_active() {
                None
            } else {
                npc_roles(&npc.features).first().map(|role| Screen::Npc {
                    npc_id: npc.id.clone(),
                    role: *role,
                })
            }
        } else if targets.containers.contains(target_uid) || session.0.is_body(*target_uid) {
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

/// Name of a party member or a companion quartered at the keep.
fn member_name(session: &GameSession, uid: EntityUid) -> String {
    let party = session.0.party().and_then(|p| p.member(uid));
    let benched = || {
        session
            .0
            .stronghold()
            .and_then(|s| s.bench.iter().find(|c| c.uid == uid))
    };
    party
        .or_else(benched)
        .map_or_else(|| "Someone".to_string(), |m| m.name.clone())
}

/// Name of a companion by character id, wherever they are.
fn companion_name(session: &GameSession, id: &ContentId) -> String {
    let party = session
        .0
        .party()
        .and_then(|p| p.members().iter().find(|m| &m.id == id));
    let benched = || session.0.stronghold().and_then(|s| s.benched(id));
    party
        .or_else(benched)
        .map_or_else(|| id.to_string(), |m| m.name.clone())
}

/// Logs economy, save, and stronghold events and lets the screens note what changed.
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
        let line = match event {
            GameEvent::Stronghold(stronghold) => {
                let companion = |id: &ContentId| companion_name(&session, id);
                let member = |uid: EntityUid| member_name(&session, uid);
                Some(describe_stronghold_event(
                    stronghold,
                    &member,
                    &companion,
                    session.0.rules(),
                ))
            }
            _ => describe_event(event, &name_of, session.0.rules()),
        };
        if let Some(line) = line {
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
            let key = format!("{}/{}", area.id, def.id);
            session.0.register_area_container(entity.uid, key, contents);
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

/// Points the simulation at the save directory once.
pub fn configure_save_dir(dir: Option<Res<SaveDirectory>>, mut session: ResMut<GameSession>) {
    if let Some(dir) = dir {
        session.0.set_save_dir(dir.0.clone());
    }
}

/// After a load, rebuilds the world around the restored party. The area is
/// always loaded afresh, even when the save was made in the current one, so
/// that monsters and doors are as the save left them. Avatars come back from
/// the restored party without spawning a new one.
pub fn apply_loaded_game(
    mut state: ResMut<ScreenState>,
    campaign: Option<ResMut<ActiveCampaign>>,
    mut spawn: ResMut<PartySpawnState>,
) {
    let Some(requested) = state.reload_area.take() else {
        return;
    };
    let Some(mut campaign) = campaign else {
        return;
    };
    if let Some(area_id) = requested {
        campaign.active_area_id = area_id;
    }
    // The area loader replaces every area entity, avatars included.
    campaign.loaded_area_id = None;
    spawn.keep_party = true;
    spawn.spawned_area = None;
}

/// Keeps the key map in effect equal to the player's own keys, or the
/// campaign's when they have none. Loading a save changes the player's keys,
/// so this runs every frame and only writes when something differs.
pub fn sync_key_map(
    mut resets: MessageReader<ResetKeyMap>,
    mut session: ResMut<GameSession>,
    campaign: Option<Res<ActiveCampaign>>,
    mut settings: ResMut<ClientSettings>,
    mut first_seen: Local<Option<KeyMap>>,
) {
    if resets.read().count() > 0 {
        session.0.set_key_overrides(None);
    }
    // Without a campaign (tests), the keys present when this first ran stand in.
    let base = campaign.map_or_else(
        || {
            first_seen
                .get_or_insert_with(|| settings.0.controls.keys.clone())
                .clone()
        },
        |campaign| campaign.database.metadata.key_map.clone(),
    );
    let effective = session.0.key_overrides().cloned().unwrap_or(base);
    if settings.0.controls.keys != effective {
        settings.0.controls.keys = effective;
    }
}

/// While the controls screen waits for a key, binds the next key pressed to
/// the action and consumes the press so it does nothing else. Escape cancels.
pub fn capture_rebind(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut state: ResMut<ScreenState>,
    mut session: ResMut<GameSession>,
    settings: Res<ClientSettings>,
) {
    let Some(action) = state.rebinding else {
        return;
    };
    let Some(pressed) = keys.get_just_pressed().next().copied() else {
        return;
    };
    keys.clear_just_pressed(pressed);
    if pressed == KeyCode::Escape {
        state.rebinding = None;
        return;
    }
    let Some(key) = input_key(pressed) else {
        state.notice = Some("That key cannot be bound.".to_string());
        return;
    };
    let mut map = settings.0.controls.keys.clone();
    if let Some(other) = map.rebind(action, key) {
        state.notice = Some(format!("{} now uses the old key.", other.label()));
    } else {
        state.notice = None;
    }
    session.0.set_key_overrides(Some(map));
    state.rebinding = None;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use acrux_domain::dialogue::DialogueDatabase;
    use acrux_domain::interaction::InteractableKind;
    use acrux_domain::npc::NpcDatabase;
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::rules::RulesContent;
    use acrux_domain::types::WorldPos;
    use acrux_sim::{FlatGround, SimInteractable, Simulation};

    fn id(slug: &str) -> ContentId {
        ContentId::new(slug).expect("valid test slug")
    }

    #[test]
    fn test_open_from_interactions_defers_to_dialogue_when_npc_has_dialogue_id() {
        let rules = RulesContent {
            npcs: NpcDatabase::from_ron(
                r#"[
                (
                    id: "direct_smith",
                    name: "Direct Smith",
                    features: (is_merchant: true),
                ),
                (
                    id: "talk_smith",
                    name: "Talk Smith",
                    features: (is_merchant: true),
                    dialogue_id: Some("smith_talk"),
                ),
            ]"#,
            )
            .expect("npcs parse"),
            dialogues: DialogueDatabase::from_ron_str(
                r#"[(
                id: "smith_talk",
                speaker: "Talk Smith",
                root: 1,
                nodes: {
                    1: (text: "Hello.", choices: [(text: "Farewell.")]),
                },
            )]"#,
            )
            .expect("dialogues parse"),
            ..RulesContent::default()
        };
        let party_def: PartyDefinition = ron::from_str(
            r#"(starting_gold: 10, members: [
                (id: "roland", name: "Roland", model_id: "hero")
            ])"#,
        )
        .expect("party parses");

        let cases = [
            (
                "vendor without dialogue_id opens Screen::Npc directly",
                "direct_smith",
                false,
                false,
                Some(Screen::Npc {
                    npc_id: id("direct_smith"),
                    role: NpcRole::Merchant,
                }),
                false,
            ),
            (
                "vendor with dialogue_id defers to dialogue",
                "talk_smith",
                false,
                false,
                None,
                false,
            ),
            (
                "ServiceRequested opens Screen::Npc and ends active dialogue",
                "talk_smith",
                true,
                true,
                Some(Screen::Npc {
                    npc_id: id("talk_smith"),
                    role: NpcRole::Merchant,
                }),
                true,
            ),
        ];

        for (
            label,
            npc_slug,
            begin_dialogue,
            send_service_requested,
            expected_screen,
            expect_dialogue_end,
        ) in cases
        {
            let mut sim = Simulation::new(1);
            sim.set_rules(rules.clone());
            sim.spawn_party(&party_def, WorldPos::ZERO, 0.0, &FlatGround)
                .expect("party spawns");
            let uid = sim.register_interactable(SimInteractable {
                name: npc_slug.to_string(),
                kind: InteractableKind::Npc,
                position: WorldPos::from_xyz(1.0, 0.0, 0.0),
                radius_m: 2.0,
            });
            if begin_dialogue {
                sim.step(GameCommand::Dialogue(DialogueCommand::Begin {
                    tree_id: id("smith_talk"),
                    npc_uid: Some(uid),
                }));
                assert!(sim.dialogue_active(), "{label}: dialogue should be active");
            }

            let mut app = App::new();
            app.add_plugins(MinimalPlugins);
            app.add_message::<SimEvent>();
            app.add_message::<SimCommand>();
            app.insert_resource(GameSession(sim));
            app.insert_resource(ScreenState::default());
            app.insert_resource(ScreenTargets {
                npcs: BTreeMap::from([(uid, id(npc_slug))]),
                containers: BTreeSet::new(),
            });
            app.add_systems(Update, open_from_interactions);

            let event = if send_service_requested {
                GameEvent::Script(ScriptNotice::ServiceRequested {
                    npc_id: id(npc_slug),
                    service: ServiceKind::Merchant,
                })
            } else {
                GameEvent::Interacted {
                    actor_uid: EntityUid::new(),
                    target_uid: uid,
                    kind: InteractableKind::Npc,
                    name: npc_slug.to_string(),
                }
            };
            app.world_mut().write_message(SimEvent(event));
            app.update();

            let top = app.world().resource::<ScreenState>().stack.top().cloned();
            assert_eq!(top, expected_screen, "{label}");

            let ended_dialogue = app
                .world_mut()
                .resource_mut::<Messages<SimCommand>>()
                .drain()
                .any(|SimCommand(cmd)| matches!(cmd, GameCommand::Dialogue(DialogueCommand::End)));
            assert_eq!(ended_dialogue, expect_dialogue_end, "{label}");
        }
    }
}
