// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Drives the management screens' commands against the test campaign without
//! a window: buy, equip, rest, save, then load.

#![allow(clippy::expect_used)] // Integration test over checked-in fixtures.

use acrux_client::screens::{
    MerchantTab, ResetKeyMap, Screen, ScreenAction, ScreenState, ScreenTargets, ScreensLogicPlugin,
};
use acrux_client::session::{ClientSettings, GameSession, SimEvent};
use acrux_domain::config::{InputKey, KeyAction};
use acrux_domain::inventory::EquipSlot;
use acrux_domain::npc::ServiceEffect;
use acrux_domain::party::PartyDefinition;
use acrux_domain::resources::RestDuration;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, WorldPos};
use acrux_protocol::economy::EconomyEvent;
use acrux_protocol::save::SaveEvent;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::{FlatGround, Simulation};
use bevy::input::ButtonInput;
use bevy::prelude::*;
use std::path::PathBuf;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("valid slug")
}

/// A simulation with the test campaign's rules and party.
fn new_sim(save_dir: &std::path::Path) -> Simulation {
    let rules = RulesContent::load_from_dir(&data_dir()).expect("rules load");
    let definition =
        PartyDefinition::load_from_file(&data_dir().join("characters.ron")).expect("party loads");
    let mut sim = Simulation::new(7);
    sim.set_rules(rules);
    sim.set_save_dir(save_dir);
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    sim.step(GameCommand::LoadArea {
        area_id: id("outdoor_meadow"),
    });
    sim
}

/// Applies a screen action the way the plugin does and returns the events.
fn act(sim: &mut Simulation, state: &mut ScreenState, action: ScreenAction) -> Vec<GameEvent> {
    let party = sim.party().expect("party").clone();
    let outcome = state.apply(action, &party, sim.combat_active());
    let mut events = Vec::new();
    for command in outcome.commands {
        events.extend(sim.step(command));
    }
    for event in &events {
        state.observe(event);
    }
    events
}

#[test]
fn test_screens_flow_buy_equip_rest_save_and_load() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut sim = new_sim(dir.path());
    let mut state = ScreenState::default();
    let lead = sim.party().expect("party").lead_member_uid();
    let smith = id("smith_oren");

    // Opening the merchant restocks it; the screen then offers goods.
    for command in state.open(Screen::Npc {
        npc_id: smith.clone(),
        role: acrux_client::screens::NpcRole::Merchant,
    }) {
        sim.step(command);
    }
    state.merchant_tab = MerchantTab::Buy;
    let gold_before = sim.party().expect("party").gold;
    let events = act(
        &mut sim,
        &mut state,
        ScreenAction::Buy {
            npc_id: smith.clone(),
            item_id: id("healing_potion"),
        },
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::Economy(EconomyEvent::ItemBought { .. }))),
        "{events:?}"
    );
    assert!(sim.party().expect("party").gold < gold_before);

    // Equip the knight's halberd from the backpack.
    let index = sim
        .party()
        .and_then(|p| p.member(lead))
        .and_then(|m| m.sheet.as_ref())
        .and_then(|s| s.inventory.position(&id("halberd")))
        .expect("halberd in backpack");
    let events = act(&mut sim, &mut state, ScreenAction::Equip { index });
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::Economy(EconomyEvent::InventoryChanged { .. }))),
        "{events:?}"
    );
    let equipped = sim
        .party()
        .and_then(|p| p.member(lead))
        .and_then(|m| m.sheet.as_ref())
        .is_some_and(|s| s.equipment.get(EquipSlot::Weapon).is_some());
    assert!(equipped, "weapon slot filled");

    // Camping eats one ration per member, so stock up first.
    for _ in 0..3 {
        act(
            &mut sim,
            &mut state,
            ScreenAction::Buy {
                npc_id: smith.clone(),
                item_id: id("ration"),
            },
        );
    }
    // Rest advances the clock and reports the hours.
    let hour_before = sim.time;
    let events = act(&mut sim, &mut state, ScreenAction::Rest(RestDuration::Long));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::Economy(EconomyEvent::Rested { hours: 8, .. }))),
        "{events:?}"
    );
    assert_ne!(sim.time, hour_before);

    // Save, spend gold, then load and find the saved gold again.
    let saved_gold = sim.party().expect("party").gold;
    let events = act(&mut sim, &mut state, ScreenAction::Save("slot_a".into()));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::Save(SaveEvent::Saved { .. }))),
        "{events:?}"
    );
    act(
        &mut sim,
        &mut state,
        ScreenAction::Buy {
            npc_id: smith,
            item_id: id("ration"),
        },
    );
    assert!(sim.party().expect("party").gold <= saved_gold);
    let events = act(&mut sim, &mut state, ScreenAction::Load("slot_a".into()));
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Save(SaveEvent::Loaded { area_id: Some(area), .. }) if area.as_str() == "outdoor_meadow"
    )));
    assert_eq!(sim.party().expect("party").gold, saved_gold);
    assert_eq!(state.reload_area, Some(Some(id("outdoor_meadow"))));
}

#[test]
fn test_screens_inn_service_refused_without_gold_reports_notice() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut sim = new_sim(dir.path());
    let mut state = ScreenState::default();
    let lead = sim.party().expect("party").lead_member_uid();
    let rules = sim.rules().clone();
    let priest = rules.npcs.get(&id("priest_halden")).expect("priest");
    assert!(
        priest
            .service_catalog
            .services
            .iter()
            .any(|s| matches!(s.effect, ServiceEffect::Resurrect))
    );
    // The test party can afford a heal but not a resurrection (250 gold).
    let events = act(
        &mut sim,
        &mut state,
        ScreenAction::Service {
            npc_id: priest.id.clone(),
            service_id: id("resurrect"),
            target: lead,
        },
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::CommandRejected { .. }))
    );
    assert!(state.notice.is_some());
}

/// A headless app with the screen logic and a spawned party.
fn logic_app() -> App {
    let dir = std::env::temp_dir();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, ScreensLogicPlugin));
    let definition =
        PartyDefinition::load_from_file(&data_dir().join("characters.ron")).expect("party loads");
    let rules = RulesContent::load_from_dir(&data_dir()).expect("rules load");
    {
        let mut session = app.world_mut().resource_mut::<GameSession>();
        session.0.set_rules(rules);
        session.0.set_save_dir(dir);
        session
            .0
            .spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
            .expect("party spawns");
    }
    app
}

fn press(app: &mut App, key: KeyCode) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
    keys.press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(key);
}

#[test]
fn test_screens_hotkeys_and_escape_follow_precedence() {
    let mut app = logic_app();
    let open = |app: &App| {
        app.world()
            .resource::<ScreenState>()
            .stack
            .screens()
            .to_vec()
    };

    press(&mut app, KeyCode::KeyI);
    assert_eq!(open(&app), [Screen::Inventory]);
    press(&mut app, KeyCode::KeyB);
    assert_eq!(open(&app), [Screen::Inventory, Screen::SpellBook]);
    // Escape closes the top screen first.
    press(&mut app, KeyCode::Escape);
    assert_eq!(open(&app), [Screen::Inventory]);
    press(&mut app, KeyCode::KeyI);
    assert!(open(&app).is_empty(), "the hotkey toggles the screen off");
    // With nothing open and no orders, Escape opens the pause menu.
    press(&mut app, KeyCode::Escape);
    assert_eq!(open(&app), [Screen::Pause]);
    press(&mut app, KeyCode::Escape);
    assert!(open(&app).is_empty());
}

#[test]
fn test_screens_interaction_with_npc_opens_first_service_screen() {
    let mut app = logic_app();
    let uid = acrux_domain::types::EntityUid::new();
    app.world_mut()
        .resource_mut::<ScreenTargets>()
        .npcs
        .insert(uid, id("priest_halden"));
    let actor = app
        .world()
        .resource::<GameSession>()
        .0
        .party()
        .expect("party")
        .lead_member_uid();
    // `priest_halden` has a dialogue, so interacting defers to conversation first.
    app.world_mut()
        .write_message(SimEvent(GameEvent::Interacted {
            actor_uid: actor,
            target_uid: uid,
            kind: acrux_domain::interaction::InteractableKind::Npc,
            name: "Brother Halden".to_string(),
        }));
    app.update();
    assert_eq!(app.world().resource::<ScreenState>().stack.top(), None);

    // Selecting the temple service choice emits `ServiceRequested` and opens the screen.
    app.world_mut().write_message(SimEvent(GameEvent::Script(
        acrux_protocol::script::ScriptNotice::ServiceRequested {
            npc_id: id("priest_halden"),
            service: acrux_protocol::script::ServiceKind::Temple,
        },
    )));
    app.update();
    let state = app.world().resource::<ScreenState>();
    assert_eq!(
        state.stack.top(),
        Some(&Screen::Npc {
            npc_id: id("priest_halden"),
            role: acrux_client::screens::NpcRole::Temple
        })
    );
}

/// A load always reloads the saved area, even the current one, and keeps the
/// restored party.
#[test]
fn test_apply_loaded_game_reloads_the_saved_area_and_keeps_party() {
    use acrux_client::area_loader::ActiveCampaign;
    use acrux_client::party::PartySpawnState;
    use acrux_sdk::ContentDatabase;

    let root = data_dir().join("..");
    let db = ContentDatabase::load_campaign(&root).expect("campaign loads");
    // The area loaded when the save is read back in "outdoor_meadow".
    for loaded in ["outdoor_meadow", "dungeon_crypt"] {
        let mut campaign =
            ActiveCampaign::new(db.clone(), Some(id(loaded)), None).expect("area exists");
        campaign.loaded_area_id = Some(id(loaded));
        let mut app = logic_app();
        app.insert_resource(campaign);
        app.world_mut().resource_mut::<ScreenState>().reload_area =
            Some(Some(id("outdoor_meadow")));
        app.update();

        let campaign = app.world().resource::<ActiveCampaign>();
        assert_eq!(campaign.active_area_id, id("outdoor_meadow"), "{loaded}");
        assert_eq!(campaign.loaded_area_id, None, "{loaded}");
        assert!(app.world().resource::<PartySpawnState>().keep_party);
        assert!(app.world().resource::<ScreenState>().reload_area.is_none());
    }
}

#[test]
fn test_controls_rebind_swaps_saves_and_resets() {
    let mut app = logic_app();
    let rest = |app: &App| {
        app.world()
            .resource::<ClientSettings>()
            .0
            .controls
            .keys
            .rest
    };
    let rebind = |app: &mut App, action| {
        app.world_mut().resource_mut::<ScreenState>().rebinding = Some(action);
    };
    assert_eq!(rest(&app), InputKey::R);

    // A free key binds, and the keypress does not also act as a hotkey.
    rebind(&mut app, KeyAction::Rest);
    press(&mut app, KeyCode::KeyJ);
    assert_eq!(rest(&app), InputKey::J);
    assert!(app.world().resource::<ScreenState>().rebinding.is_none());

    // A key in use swaps with its owner.
    rebind(&mut app, KeyAction::RotateLeft);
    press(&mut app, KeyCode::KeyE);
    let keys = app
        .world()
        .resource::<ClientSettings>()
        .0
        .controls
        .keys
        .clone();
    assert_eq!(keys.rotate_left, InputKey::E);
    assert_eq!(keys.rotate_right, InputKey::Q);

    // Escape cancels without binding.
    rebind(&mut app, KeyAction::Rest);
    press(&mut app, KeyCode::Escape);
    assert_eq!(rest(&app), InputKey::J);

    // The player's keys travel with the save and come back on load.
    let snapshot = app.world().resource::<GameSession>().0.snapshot();
    app.world_mut().write_message(ResetKeyMap);
    app.update();
    assert_eq!(rest(&app), InputKey::R);
    app.world_mut()
        .resource_mut::<GameSession>()
        .0
        .restore(snapshot)
        .expect("same version");
    app.update();
    assert_eq!(rest(&app), InputKey::J);
}

#[test]
fn test_quick_save_autosave_and_title_screen_follow_their_rules() {
    use acrux_client::session::SimCommand;
    use acrux_protocol::save::SaveCommand;
    let mut app = logic_app();
    // The save commands the screens sent since the last call.
    let sent = |app: &mut App| -> Vec<SaveCommand> {
        app.world_mut()
            .resource_mut::<Messages<SimCommand>>()
            .drain()
            .filter_map(|c| match c.0 {
                GameCommand::Save(save) => Some(save),
                _ => None,
            })
            .collect()
    };
    let save = |slot: &str| SaveCommand::Save { slot: slot.into() };
    let load = |slot: &str| SaveCommand::Load { slot: slot.into() };

    press(&mut app, KeyCode::F7);
    assert_eq!(sent(&mut app), [save("quicksave")]);
    press(&mut app, KeyCode::F8);
    assert_eq!(sent(&mut app), [load("quicksave")]);

    // An entered area is autosaved once the party is there, and only once.
    // (There is no input plugin to clear the last key press.)
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<ScreenState>()
        .autosave_pending = true;
    app.update();
    app.update();
    let autosaves = sent(&mut app)
        .into_iter()
        .filter(|c| *c == save("autosave"))
        .count();
    assert_eq!(autosaves, 1);

    // Nothing opens over the title screen and Escape does not close it.
    let opened = app
        .world_mut()
        .resource_mut::<ScreenState>()
        .open(Screen::Title);
    assert_eq!(opened.len(), 1, "opening the title lists the saved games");
    press(&mut app, KeyCode::KeyI);
    press(&mut app, KeyCode::Escape);
    let open = app
        .world()
        .resource::<ScreenState>()
        .stack
        .screens()
        .to_vec();
    assert_eq!(open, [Screen::Title]);
    // Entering an area behind the title screen does not autosave.
    app.world_mut()
        .resource_mut::<ScreenState>()
        .observe(&GameEvent::AreaLoaded {
            area_id: id("outdoor_meadow"),
        });
    app.update();
    assert!(sent(&mut app).is_empty());
}

#[test]
fn test_new_game_restores_the_opening_state_and_closes_the_title() {
    use acrux_client::screens::ScreenAction;
    let mut app = logic_app();
    app.update();
    let opening_day = app.world().resource::<GameSession>().0.time.day;
    app.world_mut().resource_mut::<GameSession>().0.time.day += 5;
    let party = app
        .world()
        .resource::<GameSession>()
        .0
        .party()
        .expect("party")
        .clone();
    {
        let mut state = app.world_mut().resource_mut::<ScreenState>();
        state.apply(ScreenAction::MainMenu, &party, false);
        assert_eq!(state.stack.screens(), [Screen::Title]);
        assert!(state.title_resume);
        state.apply(ScreenAction::NewGame, &party, false);
    }
    app.update();
    let state = app.world().resource::<ScreenState>();
    assert!(state.stack.is_empty());
    assert!(!state.title_resume);
    assert_eq!(
        app.world().resource::<GameSession>().0.time.day,
        opening_day
    );
}
