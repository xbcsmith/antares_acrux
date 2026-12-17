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
