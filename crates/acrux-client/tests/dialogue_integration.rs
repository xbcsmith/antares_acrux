// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dialogue UI end to end without a window: a checked choice reaches the view,
//! a number key sends `Choose`, the roll overlay starts, and the camera mode
//! switches to Third-Person and is restored afterwards.

#![allow(clippy::expect_used)] // Integration test over checked-in fixtures.

use acrux_client::dialogue::{DialogueCamera, DialogueLogicPlugin, DialogueView, RollOverlay};
use acrux_client::session::{CameraState, GameSession, SimCommand, SimEvent};
use acrux_domain::config::CameraMode;
use acrux_domain::dialogue::DialogueDatabase;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::PartyDefinition;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::dialogue::DialogueCommand;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::{FlatGround, SimInteractable, Simulation};
use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use std::path::PathBuf;
use std::time::Duration;

const TREE: &str = r#"[(
    id: "elder", speaker: "Elder", root: 0,
    nodes: {
        0: (text: "Greetings", choices: [
            (text: "Persuade", check: Some((
                kind: Stat(attribute: Personality), dc: 10, scope: ActiveLeader,
                on_success: Some(1), on_failure: Some(1),
            ))),
            (text: "Leave"),
        ]),
        1: (text: "Very well"),
    },
)]"#;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("valid slug")
}

fn app_with_dialogue() -> (App, EntityUid) {
    let mut rules = RulesContent::load_from_dir(&data_dir()).expect("rules load");
    rules.dialogues = DialogueDatabase::from_ron_str(TREE).expect("tree parses");
    let definition =
        PartyDefinition::load_from_file(&data_dir().join("characters.ron")).expect("party loads");
    let mut sim = Simulation::new(3);
    sim.set_rules(rules);
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    let npc = sim.register_interactable(SimInteractable {
        name: "Elder".to_string(),
        kind: InteractableKind::Npc,
        position: WorldPos::from_xyz(0.0, 0.0, 3.0),
        radius_m: 2.0,
    });

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, DialogueLogicPlugin));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        16,
    )));
    app.world_mut().insert_resource(GameSession(sim));
    app.update();
    (app, npc)
}

/// Steps the simulation with `command`, broadcasts its events, and updates.
fn pump(app: &mut App, command: GameCommand) -> Vec<GameEvent> {
    let events = app
        .world_mut()
        .resource_mut::<GameSession>()
        .0
        .step(command);
    for event in &events {
        app.world_mut().write_message(SimEvent(event.clone()));
    }
    app.update();
    events
}

#[test]
fn test_dialogue_flow_with_checked_choice_updates_view_sends_choose_and_restores_camera() {
    let (mut app, npc) = app_with_dialogue();
    app.world_mut().resource_mut::<CameraState>().mode = CameraMode::Isometric;

    pump(
        &mut app,
        GameCommand::Dialogue(DialogueCommand::Begin {
            tree_id: id("elder"),
            npc_uid: Some(npc),
        }),
    );
    {
        let view = app.world().resource::<DialogueView>();
        assert!(view.active);
        assert_eq!(view.text, "Greetings");
        assert_eq!(view.choices.len(), 2);
        assert_eq!(view.choices[0].tags, ["[Personality DC 10]"]);
        assert!(
            view.choices[0].preview.is_some(),
            "checked choice shows a DC preview"
        );
        assert!(view.choices[1].preview.is_none());
        assert_eq!(
            app.world().resource::<CameraState>().mode,
            CameraMode::ThirdPerson
        );
        assert!(app.world().resource::<DialogueCamera>().active);
    }

    // Pressing `1` picks the first displayed reply.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit1);
    app.update();
    let sent: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<SimCommand>>()
        .drain()
        .collect();
    assert!(
        sent.iter().any(|c| matches!(
            c.0,
            GameCommand::Dialogue(DialogueCommand::Choose { index: 0 })
        )),
        "{sent:?}"
    );

    // Applying it rolls the check, shows the overlay, and the node ends the talk.
    let events = pump(
        &mut app,
        GameCommand::Dialogue(DialogueCommand::Choose { index: 0 }),
    );
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Dialogue(acrux_protocol::dialogue::DialogueEvent::CheckRolled { .. })
    )));
    assert!(app.world().resource::<RollOverlay>().is_active());
    assert!(!app.world().resource::<DialogueView>().active);
    assert_eq!(
        app.world().resource::<CameraState>().mode,
        CameraMode::Isometric,
        "the previous camera mode is restored"
    );
}

#[test]
fn test_area_reload_suppresses_npc_when_trigger_or_suppress_flag_set() {
    use acrux_client::area_loader::{ActiveCampaign, AreaActorEntity};
    use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
    use acrux_domain::areas::AreaActorSpawn;
    use acrux_domain::interaction::ActorKind;
    use acrux_domain::models::AnimationAction;
    use acrux_domain::npc::{CombatEventType, NpcCombatSwitch, NpcDatabase, NpcDefinition};
    use acrux_sdk::ContentDatabase;
    use std::collections::BTreeMap;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let mut database = ContentDatabase::load_campaign(&root).expect("test_campaign loads");

    let suppressed_npc_id = id("suppressed_test_npc");
    let kept_npc_id = id("kept_test_npc");
    let mut npcs: Vec<NpcDefinition> = database.rules.npcs.iter().cloned().collect();
    npcs.push(NpcDefinition {
        id: suppressed_npc_id.clone(),
        name: "Suppressed NPC".to_string(),
        description: String::new(),
        model_id: Some(id("humanoid_villager")),
        dialogue_id: None,
        quest_ids: Vec::new(),
        faction: None,
        features: Default::default(),
        stock_template: None,
        service_catalog: Default::default(),
        economy: Default::default(),
        training_fee_base: 0,
        scripts: Default::default(),
        combat_switch: Some(NpcCombatSwitch {
            trigger_flag: "test_npc_triggered".to_string(),
            monster_id: id("goblin"),
            support_monsters: Vec::new(),
            defeat_flag: Some("test_npc_defeated".to_string()),
            combat_type: CombatEventType::Boss,
        }),
        suppress_flag: Some("test_npc_pacified".to_string()),
    });
    npcs.push(NpcDefinition {
        id: kept_npc_id.clone(),
        name: "Kept NPC".to_string(),
        description: String::new(),
        model_id: Some(id("humanoid_villager")),
        dialogue_id: None,
        quest_ids: Vec::new(),
        faction: None,
        features: Default::default(),
        stock_template: None,
        service_catalog: Default::default(),
        economy: Default::default(),
        training_fee_base: 0,
        scripts: Default::default(),
        combat_switch: None,
        suppress_flag: None,
    });
    database.rules.npcs =
        NpcDatabase::from_ron(&ron::to_string(&npcs).expect("serialize npcs")).expect("parse npcs");

    let area_id = id("outdoor_meadow");
    let area = database.areas.get_mut(&area_id).expect("outdoor_meadow");
    area.actors.push(AreaActorSpawn {
        id: id("spawn_suppressed_npc"),
        name: "Suppressed NPC".to_string(),
        kind: ActorKind::Npc,
        model_id: id("humanoid_villager"),
        position: WorldPos::from_xyz(4.0, 0.0, 4.0),
        yaw_deg: 0.0,
        snap_to_terrain: false,
        initial_animation: AnimationAction::Idle,
        equipment: BTreeMap::new(),
        ai_profile: Default::default(),
        waypoints: Vec::new(),
        triggers: Vec::new(),
        definition_id: Some(suppressed_npc_id),
    });
    area.actors.push(AreaActorSpawn {
        id: id("spawn_kept_npc"),
        name: "Kept NPC".to_string(),
        kind: ActorKind::Npc,
        model_id: id("humanoid_villager"),
        position: WorldPos::from_xyz(-4.0, 0.0, 4.0),
        yaw_deg: 0.0,
        snap_to_terrain: false,
        initial_animation: AnimationAction::Idle,
        equipment: BTreeMap::new(),
        ai_profile: Default::default(),
        waypoints: Vec::new(),
        triggers: Vec::new(),
        definition_id: Some(kept_npc_id),
    });

    let campaign = ActiveCampaign::new(database, Some(area_id), Some(1)).expect("campaign");
    let mut app = headless_app(campaign);
    app.world_mut()
        .resource_mut::<GameSession>()
        .0
        .flags_mut()
        .set("test_npc_pacified", true);
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "NavMesh never settled"
    );
    app.update();

    let actor_ids: Vec<ContentId> = app
        .world_mut()
        .query::<&AreaActorEntity>()
        .iter(app.world())
        .map(|a| a.actor_id.clone())
        .collect();
    assert!(
        !actor_ids.contains(&id("spawn_suppressed_npc")),
        "suppressed NPC should be buried on area spawn"
    );
    assert!(
        actor_ids.contains(&id("spawn_kept_npc")),
        "unaffected NPC should remain alive"
    );
}
