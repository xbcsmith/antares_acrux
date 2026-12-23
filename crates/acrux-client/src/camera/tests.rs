// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless [`App`] tests of [`DualCameraPlugin`].

use super::DualCameraPlugin;
use crate::movement_world::ClientMovementWorld;
use crate::party::PartySpawnState;
use crate::session::{CameraState, GameSession, MainCamera, SnapCameraToLead, UiPointerState};
use acrux_domain::config::CameraMode;
use acrux_domain::party::{PartyDefinition, PartyMemberDef};
use acrux_domain::types::{ContentId, WorldPos};
use avian3d::prelude::{Collider, PhysicsPlugins, RigidBody};
use bevy::asset::AssetPlugin;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use std::time::Duration;

fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<AccumulatedMouseScroll>()
        .add_plugins(DualCameraPlugin);
    app.update();
    app
}

fn camera_position(app: &mut App) -> Vec3 {
    let mut query = app
        .world_mut()
        .query_filtered::<&Transform, With<MainCamera>>();
    let Ok(transform) = query.single(app.world()) else {
        panic!("exactly one main camera");
    };
    transform.translation
}

fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
}

fn run_frames(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

fn spawn_lead(app: &mut App, at: Vec3) {
    let Ok(id) = ContentId::new("hero") else {
        panic!("valid id");
    };
    let definition = PartyDefinition {
        recruits: Vec::new(),
        members: vec![PartyMemberDef {
            id: id.clone(),
            name: "Hero".to_string(),
            model_id: id,
            max_hp: 10,
            portrait_color: [0.0; 3],
            equipment: Default::default(),
            stealth_modifier: 0,
            class_id: None,
            race_id: None,
            stats: None,
            starting_items: Vec::new(),
            known_spells: Vec::new(),
            in_party: true,
            sex: Default::default(),
            alignment: Default::default(),
            portrait_path: None,
            description: String::new(),
            lore_file: None,
            lore: None,
            starting_gold: 0,
            starting_gems: 0,
        }],
    };
    let world = ClientMovementWorld {
        sampler: None,
        spatial: None,
        nav: None,
    };
    let spawned = app
        .world_mut()
        .resource_mut::<GameSession>()
        .0
        .spawn_party(
            &definition,
            WorldPos::from_xyz(at.x, at.y, at.z),
            0.0,
            &world,
        )
        .is_ok();
    assert!(spawned);
}

#[test]
fn test_toggle_key_switches_mode_and_moves_camera_smoothly() {
    let mut app = test_app();
    let third_person = camera_position(&mut app);

    tap(&mut app, KeyCode::KeyV);
    assert_eq!(
        app.world().resource::<CameraState>().mode,
        CameraMode::Isometric
    );
    let midway = camera_position(&mut app);
    run_frames(&mut app, 10);
    let isometric = camera_position(&mut app);

    assert!(midway.distance(third_person) > 0.05);
    assert!(midway.distance(isometric) > 1.0);
    let focus = app.world().resource::<CameraState>().focus;
    assert!((isometric.distance(focus) - 18.0).abs() < 1e-3);

    tap(&mut app, KeyCode::KeyV);
    run_frames(&mut app, 10);
    assert!(camera_position(&mut app).distance(third_person) < 1e-3);
}

#[test]
fn test_scroll_zoom_is_clamped_and_ignored_over_ui() {
    let mut app = test_app();
    tap(&mut app, KeyCode::KeyV);
    run_frames(&mut app, 10);
    let distance = |app: &mut App| {
        let focus = app.world().resource::<CameraState>().focus;
        camera_position(app).distance(focus)
    };

    app.insert_resource(AccumulatedMouseScroll {
        unit: MouseScrollUnit::Line,
        delta: Vec2::new(0.0, -100.0),
    });
    app.world_mut().resource_mut::<UiPointerState>().over_ui = true;
    app.update();
    assert!((distance(&mut app) - 18.0).abs() < 1e-3);

    app.world_mut().resource_mut::<UiPointerState>().over_ui = false;
    app.update();
    assert!((distance(&mut app) - 35.0).abs() < 1e-3);
}

#[test]
fn test_pan_key_moves_focus_and_snap_returns_to_lead() {
    let mut app = test_app();
    let lead = Vec3::new(5.0, 0.0, 7.0);
    spawn_lead(&mut app, lead);
    tap(&mut app, KeyCode::KeyV);
    run_frames(&mut app, 10);
    let focus = |app: &App| app.world().resource::<CameraState>().focus;
    assert!(focus(&app).abs_diff_eq(lead, 1e-3));

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    run_frames(&mut app, 3);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let yaw = app.world().resource::<CameraState>().yaw;
    let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
    assert!((focus(&app) - lead).dot(forward) > 3.0);

    app.world_mut().write_message(SnapCameraToLead);
    app.update();
    assert!(focus(&app).abs_diff_eq(lead, 1e-3));
}

#[test]
fn test_entering_an_area_snaps_to_lead_without_smoothing() {
    let mut app = test_app();
    app.init_resource::<PartySpawnState>();
    spawn_lead(&mut app, Vec3::ZERO);
    app.update();
    spawn_lead(&mut app, Vec3::new(40.0, 0.0, 0.0));
    let Ok(area) = ContentId::new("next_area") else {
        panic!("valid id");
    };
    app.world_mut()
        .resource_mut::<PartySpawnState>()
        .spawned_area = Some(area);
    app.update();
    let focus = app.world().resource::<CameraState>().focus;
    assert!((focus.x - 40.0).abs() < 1.0, "smoothed: {focus}");
}

/// Distance from the focus and height of the camera behind a lead at the
/// origin, with a thin wall whose near face is `gap` meters behind them.
fn arm_with_wall(gap: f32) -> (f32, Vec3) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        MeshPlugin,
        TransformPlugin,
        PhysicsPlugins::default(),
        DualCameraPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )));
    app.finish();
    app.cleanup();
    spawn_lead(&mut app, Vec3::ZERO);
    app.world_mut().spawn((
        RigidBody::Static,
        Collider::cuboid(20.0, 10.0, 0.2),
        Transform::from_xyz(0.0, 0.0, -gap - 0.1),
    ));
    run_frames(&mut app, 5);
    let focus = app.world().resource::<CameraState>().focus;
    let position = camera_position(&mut app);
    (position.distance(focus), position)
}

#[test]
fn test_spring_arm_stops_in_front_of_a_wall() {
    let (distance, position) = arm_with_wall(2.0);
    assert!(distance < 2.5, "arm not shortened: {distance}");
    assert!(position.z > -2.0 + 0.2, "camera clipped: {position}");
}

#[test]
fn test_spring_arm_lifts_over_lead_standing_against_a_wall() {
    let (distance, position) = arm_with_wall(0.35);
    assert!(
        distance >= 0.8 - 1e-3,
        "closer than the minimum: {distance}"
    );
    assert!(position.z > -0.35, "camera behind the wall: {position}");
}
