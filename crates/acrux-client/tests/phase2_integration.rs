// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! End-to-end Phase 2 tests: the full client plugin stack over the real test
//! campaign with real `avian3d` colliders, without a window or GPU.

use acrux_client::area_loader::ActiveCampaign;
use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
use acrux_client::session::{
    CameraState, GameSession, InteractableEntity, MainCamera, PartyAvatar, SimCommand, SimEvent,
};
use acrux_client::terrain_render::ActiveTerrainState;
use acrux_domain::config::CameraMode;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_nav::NavTiles;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sdk::ContentDatabase;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use std::path::PathBuf;

const AREAS: [&str; 2] = ["outdoor_meadow", "dungeon_crypt"];
const SETTLE_FRAMES: u32 = 60;
const DUNGEON_FLOOR_Y: f32 = 0.3;

/// Collects every simulation event so tests can inspect them after many frames.
#[derive(Resource, Default)]
struct Seen(Vec<GameEvent>);

fn record(mut events: MessageReader<SimEvent>, mut seen: ResMut<Seen>) {
    seen.0.extend(events.read().map(|e| e.0.clone()));
}

fn content_id(value: &str) -> ContentId {
    let Ok(id) = ContentId::new(value) else {
        panic!("'{value}' is a valid id");
    };
    id
}

fn app_for(area: &str) -> App {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let Ok(database) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load");
    };
    let Ok(campaign) = ActiveCampaign::new(database, Some(content_id(area)), Some(1)) else {
        panic!("area {area} must exist");
    };
    let mut app = headless_app(campaign);
    app.init_resource::<Seen>().add_systems(Last, record);
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "{area}: NavMesh never settled"
    );
    frames(&mut app, SETTLE_FRAMES);
    app
}

fn frames(app: &mut App, count: u32) {
    for _ in 0..count {
        app.update();
    }
}

fn send(app: &mut App, command: GameCommand) {
    app.world_mut().write_message(SimCommand(command));
    app.update();
}

fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

fn positions(app: &App) -> Vec<WorldPos> {
    let Some(party) = app.world().resource::<GameSession>().0.party() else {
        panic!("party must be spawned");
    };
    party.members().iter().map(|m| m.position).collect()
}

fn lead(app: &App) -> WorldPos {
    let Some(party) = app.world().resource::<GameSession>().0.party() else {
        panic!("party must be spawned");
    };
    party.lead().position
}

fn interactables(app: &mut App) -> Vec<(EntityUid, String)> {
    let mut found: Vec<_> = app
        .world_mut()
        .query::<&InteractableEntity>()
        .iter(app.world())
        .map(|i| (i.uid, i.name.clone()))
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

fn ground_below(app: &App, position: WorldPos) -> f32 {
    app.world()
        .resource::<ActiveTerrainState>()
        .sampler
        .as_ref()
        .map_or(DUNGEON_FLOOR_Y, |s| {
            s.sample_height(position.x(), position.z())
        })
}

fn assert_party_grounded(app: &App, area: &str) {
    for position in positions(app) {
        let ground = ground_below(app, position);
        assert!(
            (position.y() - ground).abs() < 0.05,
            "{area}: member at {position:?} is not on ground {ground}"
        );
    }
}

#[test]
fn test_each_area_spawns_six_grounded_distinct_party_avatars() {
    for (area, expected) in AREAS.into_iter().zip([12, 7]) {
        let mut app = app_for(area);
        let avatars = app
            .world_mut()
            .query::<&PartyAvatar>()
            .iter(app.world())
            .count();
        assert_eq!(avatars, 6, "{area}");
        // Actors and props together.
        assert_eq!(interactables(&mut app).len(), expected, "{area}");
        assert_party_grounded(&app, area);
        let all = positions(&app);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(a.distance_xz(*b) > 0.5, "{area}: stacked at {a:?}");
            }
        }
    }
}

#[test]
fn test_every_interactable_is_reachable_by_approach_then_interact() {
    for area in AREAS {
        let mut app = app_for(area);
        let names: Vec<String> = interactables(&mut app)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        let mut needs_reset = false;
        for name in names {
            if needs_reset {
                app = app_for(area);
                needs_reset = false;
            }
            app.world_mut().resource_mut::<Seen>().0.clear();
            let Some((uid, _)) = interactables(&mut app)
                .into_iter()
                .find(|(_, n)| *n == name)
            else {
                panic!("{area}: {name} must exist");
            };
            send(&mut app, GameCommand::Interact { target_uid: uid });
            let mut reached = false;
            for _ in 0..600 {
                app.update();
                // A locked door answers with `DoorLocked` once reached. Walking up to a
                // monster starts a fight instead.
                let seen = &app.world().resource::<Seen>().0;
                let combat_started = seen.iter().any(|e| {
                    matches!(
                        e,
                        GameEvent::Combat(acrux_protocol::combat::CombatEvent::Started { .. })
                    )
                });
                let interacted = seen.iter().any(|e| {
                    matches!(
                        e,
                        GameEvent::Interacted { target_uid, .. }
                        | GameEvent::DoorLocked { target_uid, .. } if *target_uid == uid
                    )
                });
                if interacted || combat_started {
                    reached = true;
                    needs_reset = combat_started;
                    break;
                }
            }
            assert!(
                reached,
                "{area}: could not reach {name} from {:?}",
                lead(&app)
            );
            assert_party_grounded(&app, area);
            if !needs_reset {
                send(
                    &mut app,
                    GameCommand::Dialogue(acrux_protocol::dialogue::DialogueCommand::End),
                );
            }
        }
    }
}

#[test]
fn test_dungeon_steering_never_leaves_the_floor() {
    for direction in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [0.7, 0.7]] {
        let mut app = app_for("dungeon_crypt");
        send(
            &mut app,
            GameCommand::SteerLead {
                direction,
                run: true,
            },
        );
        // Eight seconds at running speed is far longer than the room is wide.
        frames(&mut app, 500);
        assert_party_grounded(&app, "dungeon_crypt");
        let end = lead(&app);
        assert!(
            (-2.5..=22.5).contains(&end.x()) && (-2.5..=18.5).contains(&end.z()),
            "walked out of the dungeon to {end:?}"
        );
    }
}

#[test]
fn test_move_party_to_follows_outdoor_terrain() {
    let mut app = app_for("outdoor_meadow");
    let start = lead(&app);
    // Ground clicks carry the terrain height.
    let height = ground_below(&app, WorldPos::from_xyz(-12.0, 0.0, -9.0));
    send(
        &mut app,
        GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(-12.0, height, -9.0),
        },
    );
    frames(&mut app, 600);
    assert!(lead(&app).distance_xz(start) > 5.0);
    assert_party_grounded(&app, "outdoor_meadow");
}

#[test]
fn test_lead_switching_keys_change_the_lead() {
    let mut app = app_for("outdoor_meadow");
    let slot = |app: &App| {
        app.world()
            .resource::<GameSession>()
            .0
            .party()
            .map(|p| p.lead_slot())
    };
    key(&mut app, KeyCode::F3, ButtonState::Pressed);
    key(&mut app, KeyCode::F3, ButtonState::Released);
    assert_eq!(slot(&app), Some(2));
    key(&mut app, KeyCode::Tab, ButtonState::Pressed);
    key(&mut app, KeyCode::Tab, ButtonState::Released);
    assert_eq!(slot(&app), Some(3));
}

#[test]
fn test_camera_toggle_preserves_party_and_stays_above_ground() {
    for area in AREAS {
        let mut app = app_for(area);
        let before = positions(&app);
        let assert_camera_above_ground = |app: &mut App| {
            let camera = app
                .world_mut()
                .query_filtered::<&Transform, With<MainCamera>>()
                .iter(app.world())
                .map(|t| t.translation)
                .next();
            let Some(camera) = camera else {
                panic!("main camera must exist");
            };
            let ground = ground_below(app, WorldPos::from_xyz(camera.x, camera.y, camera.z));
            assert!(
                camera.y > ground,
                "{area}: camera {camera:?} below {ground}"
            );
        };
        assert_eq!(
            app.world().resource::<CameraState>().mode,
            CameraMode::ThirdPerson
        );
        assert_camera_above_ground(&mut app);

        for expected in [CameraMode::Isometric, CameraMode::ThirdPerson] {
            key(&mut app, KeyCode::KeyV, ButtonState::Pressed);
            key(&mut app, KeyCode::KeyV, ButtonState::Released);
            assert_eq!(app.world().resource::<CameraState>().mode, expected);
            for _ in 0..60 {
                app.update();
                assert_camera_above_ground(&mut app);
            }
        }
        assert_eq!(positions(&app), before, "{area}: toggling moved the party");
    }
}

#[test]
fn test_wasd_steers_only_in_third_person() {
    let mut app = app_for("outdoor_meadow");
    let start = lead(&app);
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    frames(&mut app, 60);
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    let walked = lead(&app);
    assert!(walked.distance_xz(start) > 2.0, "W moves the lead");
    frames(&mut app, 30);
    assert!(lead(&app).distance_xz(walked) < 0.2, "release stops");

    key(&mut app, KeyCode::KeyV, ButtonState::Pressed);
    key(&mut app, KeyCode::KeyV, ButtonState::Released);
    let focus = app.world().resource::<CameraState>().focus;
    let standing = lead(&app);
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    frames(&mut app, 60);
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    assert!(lead(&app).distance_xz(standing) < 0.2, "W pans, not walks");
    assert!(app.world().resource::<CameraState>().focus.distance(focus) > 2.0);
}

#[test]
fn test_area_switch_respawns_party_and_replaces_interactables() {
    let mut app = app_for("outdoor_meadow");
    let before = interactables(&mut app);
    let request = app
        .world_mut()
        .resource_mut::<ActiveCampaign>()
        .request_area(content_id("dungeon_crypt"));
    assert!(request.is_ok());
    frames(&mut app, SETTLE_FRAMES);
    // The meadow's tiles are discarded and the crypt is baked in their place.
    assert!(wait_for_navigation(&mut app, BAKE_TIMEOUT));
    assert_eq!(app.world().resource::<NavTiles>().tile_count(), 9);

    let after = interactables(&mut app);
    assert_eq!(after.len(), 7);
    assert!(
        after
            .iter()
            .all(|(uid, _)| before.iter().all(|(b, _)| b != uid))
    );
    let avatars = app
        .world_mut()
        .query::<&PartyAvatar>()
        .iter(app.world())
        .count();
    assert_eq!(avatars, 6, "old avatars are despawned");
    assert_party_grounded(&app, "dungeon_crypt");
    let gold = app
        .world()
        .resource::<GameSession>()
        .0
        .party()
        .map(|p| p.gold);
    assert_eq!(gold, Some(120));
}
