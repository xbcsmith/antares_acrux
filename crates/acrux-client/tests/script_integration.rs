// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Phase 5 end to end: a headless client over the test campaign registers each
//! area's script bindings, and gameplay (using a lever, stepping on a trap
//! plate) runs the bound script, which flips a story flag.

use acrux_client::area_loader::ActiveCampaign;
use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
use acrux_client::session::{GameSession, InteractableEntity, SimCommand};
use acrux_domain::types::{ContentId, WorldPos};
use acrux_protocol::GameCommand;
use acrux_sdk::ContentDatabase;
use bevy::prelude::*;
use std::path::PathBuf;

const MAX_FRAMES: u32 = 1500;

enum Action {
    /// Interact with the named prop.
    Use(&'static str),
    /// Teleport the lead onto a point.
    StepOn([f32; 3]),
}

fn crypt_app() -> App {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let Ok(mut database) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load");
    };
    // Unbound monsters never join combat, so the wight cannot interfere.
    for area in database.areas.values_mut() {
        for actor in &mut area.actors {
            actor.definition_id = None;
        }
    }
    let Ok(id) = ContentId::new("dungeon_crypt") else {
        panic!("valid id");
    };
    let Ok(campaign) = ActiveCampaign::new(database, Some(id), Some(1)) else {
        panic!("crypt must exist");
    };
    let mut app = headless_app(campaign);
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "NavMesh never settled"
    );
    app
}

fn flag(app: &App, name: &str) -> bool {
    app.world().resource::<GameSession>().0.flags().get(name)
}

#[test]
fn test_scripted_crypt_hooks_run_and_flip_flags() {
    let cases = [
        ("lever", Action::Use("Rusted Lever"), "crypt_lever_pulled"),
        (
            "trap plate",
            Action::StepOn([5.0, 0.3, 9.5]),
            "crypt_dart_trap_sprung",
        ),
    ];
    for (name, action, expected_flag) in cases {
        let mut app = crypt_app();
        assert!(!flag(&app, expected_flag), "{name}: flag starts unset");
        let command = match action {
            Action::Use(prop) => {
                let uid = app
                    .world_mut()
                    .query::<&InteractableEntity>()
                    .iter(app.world())
                    .find(|i| i.name == prop)
                    .map(|i| i.uid);
                let Some(target_uid) = uid else {
                    panic!("{name}: '{prop}' is in the crypt");
                };
                GameCommand::Interact { target_uid }
            }
            Action::StepOn([x, y, z]) => {
                let lead = app
                    .world()
                    .resource::<GameSession>()
                    .0
                    .party()
                    .map(|p| p.lead_member_uid());
                let Some(entity_uid) = lead else {
                    panic!("{name}: party must be spawned");
                };
                GameCommand::MoveEntity {
                    entity_uid,
                    target: WorldPos::from_xyz(x, y, z),
                }
            }
        };
        app.world_mut().write_message(SimCommand(command));
        let fired = (0..MAX_FRAMES).any(|_| {
            app.update();
            flag(&app, expected_flag)
        });
        assert!(fired, "{name}: script never set '{expected_flag}'");
    }
}
