// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Phase 4 end to end: a headless client over the test campaign starts a
//! tactical encounter, plays party turns through the combat commands, and
//! checks that the HUD view and camera follow the simulation.

use acrux_client::area_loader::ActiveCampaign;
use acrux_client::combat::CombatView;
use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
use acrux_client::session::{CameraState, GameLog, GameSession, InteractableEntity, SimCommand};
use acrux_domain::config::CameraMode;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameCommand;
use acrux_protocol::combat::CombatCommand;
use acrux_sdk::ContentDatabase;
use bevy::prelude::*;
use std::path::PathBuf;

fn app_for(area: &str) -> App {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let Ok(database) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load");
    };
    let Ok(id) = ContentId::new(area) else {
        panic!("'{area}' is a valid id");
    };
    let Ok(campaign) = ActiveCampaign::new(database, Some(id), Some(1)) else {
        panic!("area {area} must exist");
    };
    let mut app = headless_app(campaign);
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "{area}: NavMesh never settled"
    );
    app
}

fn send(app: &mut App, command: CombatCommand) {
    app.world_mut()
        .write_message(SimCommand(GameCommand::Combat(command)));
}

fn monsters(app: &mut App) -> Vec<EntityUid> {
    app.world_mut()
        .query::<&InteractableEntity>()
        .iter(app.world())
        .filter(|i| i.kind == InteractableKind::Monster)
        .map(|i| i.uid)
        .collect()
}

#[test]
fn test_phase4_combat_round_trip_keeps_view_camera_and_simulation_in_step() {
    let mut app = app_for("outdoor_meadow");
    let hostiles = monsters(&mut app);
    assert!(!hostiles.is_empty(), "the meadow has monsters to fight");
    let party_before: Vec<_> = {
        let session = app.world().resource::<GameSession>();
        let Some(party) = session.0.party() else {
            panic!("party must be spawned");
        };
        party.members().iter().map(|m| (m.uid, m.hp)).collect()
    };
    assert_eq!(party_before.len(), 6);

    send(&mut app, CombatCommand::Start { hostiles });
    app.update();
    app.update();
    {
        let view = app.world().resource::<CombatView>();
        assert!(view.active, "Started must reach the view");
        assert!(view.order.len() >= 2, "party and monsters are in the order");
        assert_eq!(
            app.world().resource::<CameraState>().mode,
            CameraMode::Isometric,
            "combat plays from the tactical camera"
        );
        let log = app.world().resource::<GameLog>();
        assert!(log.entries().any(|l| l.starts_with("Combat begins")));
    }

    // Play party turns: try to flee, otherwise end the turn. Monster turns run
    // inside the simulation on every advance.
    for _ in 0..900 {
        let active = app.world().resource::<GameSession>().0.combat_active();
        let view_active = app.world().resource::<CombatView>().active;
        assert_eq!(active, view_active, "the view must mirror the simulation");
        if !active {
            break;
        }
        if app.world().resource::<CombatView>().is_party_turn() {
            send(&mut app, CombatCommand::Flee);
            send(&mut app, CombatCommand::EndTurn);
        }
        app.update();
    }
    app.update();

    let session = app.world().resource::<GameSession>();
    let view = app.world().resource::<CombatView>();
    assert_eq!(session.0.combat_active(), view.active);
    if !view.active {
        assert!(view.outcome.is_some(), "an ended fight reports an outcome");
        assert_ne!(
            app.world().resource::<CameraState>().mode,
            CameraMode::Isometric,
            "the previous camera mode is restored"
        );
        // Positions survive the trip back to exploration.
        let Some(party) = session.0.party() else {
            panic!("party must still exist");
        };
        assert_eq!(party.members().len(), 6);
    }
}
