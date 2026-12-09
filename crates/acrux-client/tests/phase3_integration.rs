// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! End-to-end Phase 3 tests: real NavMesh baking, crowd steering, wandering AI,
//! formations, and doors over the test campaign, without a window or GPU.

use acrux_client::area_loader::ActiveCampaign;
use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
use acrux_client::session::{GameSession, InteractableEntity, SimCommand, SimEvent};
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_nav::NavQueries;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sdk::ContentDatabase;
use avian3d::prelude::{Collider, ColliderDisabled, SpatialQuery, SpatialQueryFilter};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Collects every simulation event so tests can inspect them after many frames.
#[derive(Resource, Default)]
struct Seen(Vec<GameEvent>);

fn record(mut events: MessageReader<SimEvent>, mut seen: ResMut<Seen>) {
    seen.0.extend(events.read().map(|e| e.0.clone()));
}

fn app_for(area: &str) -> App {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let Ok(mut database) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load");
    };
    // These tests cover navigation. Unbound monsters never join combat, so a
    // wandering wight cannot start a fight that would reject door orders.
    for area in database.areas.values_mut() {
        for actor in &mut area.actors {
            actor.definition_id = None;
        }
    }
    let Ok(id) = ContentId::new(area) else {
        panic!("'{area}' is a valid id");
    };
    let Ok(campaign) = ActiveCampaign::new(database, Some(id), Some(1)) else {
        panic!("area {area} must exist");
    };
    let mut app = headless_app(campaign);
    app.init_resource::<Seen>().add_systems(Last, record);
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "{area}: NavMesh never settled"
    );
    app
}

fn session(app: &App) -> &GameSession {
    app.world().resource::<GameSession>()
}

fn party(app: &App) -> Vec<(EntityUid, WorldPos)> {
    let Some(party) = session(app).0.party() else {
        panic!("party must be spawned");
    };
    party
        .members()
        .iter()
        .map(|m| (m.uid, m.position))
        .collect()
}

fn named(app: &mut App, name: &str) -> (Entity, EntityUid) {
    let found = app
        .world_mut()
        .query::<(Entity, &InteractableEntity)>()
        .iter(app.world())
        .find(|(_, i)| i.name == name)
        .map(|(e, i)| (e, i.uid));
    let Some(found) = found else {
        panic!("'{name}' is in the area");
    };
    found
}

fn path_exists(app: &mut App, from: WorldPos, to: WorldPos) -> bool {
    let result = app
        .world_mut()
        .run_system_once(move |nav: NavQueries| nav.find_path(from, to).is_some());
    matches!(result, Ok(true))
}

/// Whether a body standing at `feet` overlaps solid world geometry.
fn inside_geometry(app: &mut App, feet: WorldPos) -> bool {
    let result = app
        .world_mut()
        .run_system_once(move |spatial: SpatialQuery| {
            !spatial
                .shape_intersections(
                    &Collider::sphere(0.2),
                    Vec3::from_array(feet.to_array()) + Vec3::Y * 0.9,
                    Quat::IDENTITY,
                    &SpatialQueryFilter::from_mask(acrux_client::session::WorldLayer::World),
                )
                .is_empty()
        });
    matches!(result, Ok(true))
}

/// Frames until nobody in the party is walking, checking along the way that no
/// member passes through geometry.
fn walk_party(app: &mut App, case: &str) {
    for frame in 0..1200 {
        app.update();
        if frame % 5 == 0 {
            for (_, position) in party(app) {
                assert!(
                    !inside_geometry(app, position),
                    "{case}: member inside geometry at {position:?}"
                );
            }
        }
        let resting = party(app)
            .iter()
            .all(|&(uid, _)| !session(app).0.is_moving(uid));
        if frame > 30 && resting {
            return;
        }
    }
}

fn assert_party_gathered(app: &App, goal: WorldPos, case: &str) {
    let members = party(app);
    assert_eq!(members.len(), 6, "{case}");
    assert!(
        members[0].1.distance_xz(goal) < 1.0,
        "{case}: lead stopped at {:?}",
        members[0].1
    );
    for &(_, position) in &members[1..] {
        assert!(
            position.distance_xz(goal) < 6.0,
            "{case}: companion left behind at {position:?}"
        );
    }
}

#[test]
fn test_phase3_ambient_actors_travel_without_entering_walls() {
    let cases: [(&str, &[&str]); 2] = [
        (
            "outdoor_meadow",
            &["Goblin Raider", "Goblin Scout", "Goblin Prowler"],
        ),
        ("dungeon_crypt", &["Brother Aldous", "Crypt Wight"]),
    ];
    for (area, names) in cases {
        let mut app = app_for(area);
        let uids: Vec<EntityUid> = names.iter().map(|n| named(&mut app, n).1).collect();
        let position = |app: &App, uid| session(app).0.actor(uid).map(|a| a.position);
        let starts: Vec<_> = uids.iter().map(|&uid| position(&app, uid)).collect();
        let mut travel: HashMap<EntityUid, f32> = HashMap::new();
        for frame in 0..1200 {
            app.update();
            if frame % 10 != 0 {
                continue;
            }
            for (&uid, start) in uids.iter().zip(&starts) {
                let (Some(start), Some(now)) = (*start, position(&app, uid)) else {
                    panic!("{area}: actor is simulated");
                };
                let best = travel.entry(uid).or_default();
                *best = best.max(start.distance_xz(now));
                assert!(
                    !inside_geometry(&mut app, now),
                    "{area}: actor inside geometry at {now:?}"
                );
            }
        }
        for (name, uid) in names.iter().zip(&uids) {
            let covered = travel.get(uid).copied().unwrap_or_default();
            assert!(covered > 0.5, "{area}: {name} only moved {covered} m");
        }
    }
}

#[test]
fn test_phase3_companions_follow_the_lead_around_an_obstacle() {
    // The closed shrine door stands between the spawn point and the goal.
    let mut app = app_for("outdoor_meadow");
    let start = party(&app)[0].1;
    let goal = WorldPos::from_xyz(7.5, start.y(), 0.0);
    let route = app
        .world_mut()
        .run_system_once(move |nav: NavQueries| nav.find_path(start, goal));
    assert!(
        matches!(&route, Ok(Some(points)) if points.len() > 1),
        "the route must bend around the door: {route:?}"
    );
    app.world_mut()
        .write_message(SimCommand(GameCommand::MovePartyTo { target: goal }));
    walk_party(&mut app, "shrine door");
    assert_party_gathered(&app, goal, "shrine door");
}

#[test]
fn test_phase3_doors_gate_navigation_until_opened() {
    let mut app = app_for("dungeon_crypt");
    let start = party(&app)[0].1;
    let reliquary = WorldPos::from_xyz(4.0, 0.3, 14.0);
    assert!(
        !path_exists(&mut app, start, reliquary),
        "the closed door must seal the reliquary"
    );

    let (sealed, sealed_uid) = named(&mut app, "Sealed Crypt Door");
    app.world_mut()
        .write_message(SimCommand(GameCommand::Interact {
            target_uid: sealed_uid,
        }));
    walk_party(&mut app, "locked door");
    let seen = &app.world().resource::<Seen>().0;
    assert!(
        seen.iter()
            .any(|e| matches!(e, GameEvent::DoorLocked { .. })),
        "{seen:?}"
    );
    assert_eq!(
        session(&app).0.door_state(sealed_uid).map(|d| d.open),
        Some(false)
    );
    assert!(app.world().get::<ColliderDisabled>(sealed).is_none());

    // Open, close again from the swung panel, and reopen.
    let (door, door_uid) = named(&mut app, "Reliquary Door");
    let closed = app.world().get::<Transform>(door).copied();
    for open in [true, false, true] {
        app.world_mut()
            .write_message(SimCommand(GameCommand::Interact {
                target_uid: door_uid,
            }));
        walk_party(&mut app, "reliquary door");
        assert_eq!(
            session(&app).0.door_state(door_uid).map(|d| d.open),
            Some(open),
            "{:?}",
            app.world().resource::<Seen>().0.last()
        );
        assert_eq!(app.world().get::<ColliderDisabled>(door).is_some(), open);
        assert_eq!(
            app.world().get::<Transform>(door).copied() != closed,
            open,
            "the panel swings with the door state"
        );
    }

    let start = party(&app)[0].1;
    let deadline = Instant::now() + BAKE_TIMEOUT;
    while !path_exists(&mut app, start, reliquary) {
        assert!(Instant::now() < deadline, "opening never re-baked the mesh");
        app.update();
        std::thread::sleep(Duration::from_millis(1));
    }

    app.world_mut()
        .write_message(SimCommand(GameCommand::MovePartyTo { target: reliquary }));
    walk_party(&mut app, "through the doorway");
    assert_party_gathered(&app, reliquary, "through the doorway");
}
