// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless engine pipeline: avian colliders to Recast tiles to landmass.

#![cfg(feature = "engine")]

use acrux_domain::types::{EntityUid, WorldPos};
use acrux_nav::{
    CrowdAgent, CrowdSteering, ExcludeColliderFromNavmesh, NavQueries, NavTiles, NavigationPlugin,
    TileCoord,
};
use avian3d::prelude::{Collider, PhysicsPlugins, RigidBody};
use bevy::ecs::system::RunSystemOnce;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use std::time::Duration;

const STEP: Duration = Duration::from_millis(50);

/// A 44 x 12 m hall split at `x = 24` by a wall with a closed door.
fn hall() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default(),
        NavigationPlugin::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
    app.finish();
    app.cleanup();

    let mut solid = |size: Vec3, center: Vec3| {
        app.world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(center),
            ))
            .id()
    };
    solid(Vec3::new(44.0, 0.5, 12.0), Vec3::new(24.0, -0.25, 8.0));
    solid(Vec3::new(0.6, 3.0, 5.0), Vec3::new(24.0, 1.5, 4.5));
    solid(Vec3::new(0.6, 3.0, 5.0), Vec3::new(24.0, 1.5, 11.5));
    let door = solid(Vec3::new(0.3, 3.0, 2.0), Vec3::new(24.0, 1.5, 8.0));
    (app, door)
}

fn bake_until_ready(app: &mut App) {
    for _ in 0..2000 {
        app.update();
        if app.world().resource::<NavTiles>().is_ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("navigation never became ready");
}

fn crosses_doorway(app: &mut App) -> bool {
    let to = WorldPos::from_xyz(28.0, 0.0, 8.0);
    app.world_mut()
        .run_system_once(move |nav: NavQueries| {
            nav.find_path(WorldPos::from_xyz(20.0, 0.0, 8.0), to)
                .and_then(|path| path.last().copied())
                .is_some_and(|end| end.distance_xz(to) < 0.5)
        })
        .unwrap_or_else(|err| panic!("query system failed: {err}"))
}

fn bake_counts(app: &App) -> [u64; 3] {
    let tiles = app.world().resource::<NavTiles>();
    [0, 1, 2].map(|x| tiles.tile_bake_count(TileCoord { x, z: 0 }))
}

#[test]
fn test_door_toggle_rebakes_only_its_tile_and_changes_paths() {
    let (mut app, door) = hall();
    bake_until_ready(&mut app);
    assert_eq!(app.world().resource::<NavTiles>().tile_count(), 3);
    assert!(!crosses_doorway(&mut app), "closed door must block");

    for open in [true, false] {
        let [west, middle, east] = bake_counts(&app);
        let mut entity = app.world_mut().entity_mut(door);
        if open {
            entity.insert(ExcludeColliderFromNavmesh);
        } else {
            entity.remove::<ExcludeColliderFromNavmesh>();
        }
        bake_until_ready(&mut app);
        assert_eq!(
            bake_counts(&app),
            [west, middle + 1, east],
            "door open: {open}"
        );
        assert_eq!(crosses_doorway(&mut app), open, "door open: {open}");
    }
}

#[test]
fn test_crowd_agents_walking_head_on_avoid_each_other() {
    let (mut app, _door) = hall();
    bake_until_ready(&mut app);
    let speed = 2.0;
    let walkers = [
        (Vec3::new(4.0, 0.0, 8.0), Vec3::new(13.0, 0.0, 8.0)),
        (Vec3::new(13.0, 0.0, 8.1), Vec3::new(4.0, 0.0, 8.1)),
    ]
    .map(|(from, to)| {
        let mut agent = CrowdAgent::new(EntityUid::new(), speed);
        agent.target = Some(to);
        let entity = app
            .world_mut()
            .spawn((agent, Transform::from_translation(from)))
            .id();
        (entity, to)
    });

    let mut closest = f32::INFINITY;
    for _ in 0..200 {
        app.update();
        for (entity, _) in walkers {
            let mut walker = app.world_mut().entity_mut(entity);
            let velocity = walker
                .get::<CrowdSteering>()
                .and_then(|s| s.velocity)
                .unwrap_or_default();
            if let Some(mut agent) = walker.get_mut::<CrowdAgent>() {
                agent.velocity = velocity;
            }
            if let Some(mut transform) = walker.get_mut::<Transform>() {
                transform.translation += velocity * STEP.as_secs_f32();
            }
        }
        let [a, b] = walkers.map(|(entity, _)| position(&app, entity));
        closest = closest.min(a.distance(b));
    }

    assert!(closest > 0.6, "agents overlapped: {closest} m apart");
    for (entity, to) in walkers {
        let at = position(&app, entity);
        assert!(at.distance(to) < 0.5, "stopped at {at}, wanted {to}");
        let steering = app.world().get::<CrowdSteering>(entity);
        assert_eq!(steering.and_then(|s| s.velocity), None, "arrived");
    }
}

fn position(app: &App, entity: Entity) -> Vec3 {
    app.world()
        .get::<Transform>(entity)
        .map_or(Vec3::ZERO, |t| t.translation)
}
