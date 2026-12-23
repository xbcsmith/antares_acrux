// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless `App` tests: input in, messages out.

use super::*;
use crate::session::{
    CameraState, GameSession, HoverState, InteractableEntity, SimCommand, SimEvent,
    SnapCameraToLead, UiPointerState,
};
use acrux_domain::config::CameraMode;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::{PartyDefinition, PartyMemberDef};
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::FlatGround;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(100);

#[derive(Resource, Default)]
struct Sent {
    commands: Vec<GameCommand>,
    snaps: usize,
}

fn record(
    mut commands: MessageReader<SimCommand>,
    mut snaps: MessageReader<SnapCameraToLead>,
    mut sent: ResMut<Sent>,
) {
    sent.commands.extend(commands.read().map(|c| c.0.clone()));
    sent.snaps += snaps.read().count();
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Sent>()
        .add_plugins(GameInputPlugin)
        .add_systems(Update, record.in_set(AcruxSet::Simulate));
    app.update();
    app
}

/// Runs one frame, returns what was sent, and ends the frame's key edges.
fn frame(app: &mut App) -> Vec<GameCommand> {
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    std::mem::take(&mut app.world_mut().resource_mut::<Sent>().commands)
}

fn press(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
}

fn release(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(key);
}

fn tap(app: &mut App, key: KeyCode) -> Vec<GameCommand> {
    press(app, key);
    let sent = frame(app);
    release(app, key);
    sent
}

fn snaps(app: &App) -> usize {
    app.world().resource::<Sent>().snaps
}

fn member(id: &str) -> PartyMemberDef {
    let (Ok(id), Ok(model_id)) = (ContentId::new(id), ContentId::new("model")) else {
        panic!("valid ids");
    };
    PartyMemberDef {
        name: id.to_string(),
        id,
        model_id,
        max_hp: 10,
        portrait_color: [0.5; 3],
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
    }
}

fn spawn_party(app: &mut App) {
    let definition = PartyDefinition {
        recruits: Vec::new(),
        members: vec![member("a"), member("b")],
    };
    let mut session = app.world_mut().resource_mut::<GameSession>();
    let spawned = session
        .0
        .spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .is_ok();
    assert!(spawned);
}

fn steer(direction: [f32; 2], run: bool) -> GameCommand {
    GameCommand::SteerLead { direction, run }
}

/// With yaw zero the camera looks down +Z.
const FORWARD: [f32; 2] = [0.0, 1.0];

#[test]
fn test_slot_key_selects_lead_and_double_tap_snaps_camera() {
    let mut app = app();
    assert_eq!(
        tap(&mut app, KeyCode::F2),
        vec![GameCommand::SelectLeadSlot { slot: 1 }]
    );
    assert_eq!(snaps(&app), 0);
    assert_eq!(
        tap(&mut app, KeyCode::F2),
        vec![GameCommand::SelectLeadSlot { slot: 1 }]
    );
    assert_eq!(snaps(&app), 1);
}

#[test]
fn test_slow_or_different_slot_presses_do_not_snap() {
    let mut app = app();
    tap(&mut app, KeyCode::F1);
    for _ in 0..5 {
        frame(&mut app);
    }
    tap(&mut app, KeyCode::F1);
    tap(&mut app, KeyCode::F3);
    assert_eq!(snaps(&app), 0);
}

#[test]
fn test_cycle_and_cancel_keys_write_commands() {
    let mut app = app();
    assert_eq!(tap(&mut app, KeyCode::Tab), vec![GameCommand::CycleLead]);
    assert_eq!(
        tap(&mut app, KeyCode::Escape),
        vec![GameCommand::CancelOrders]
    );
}

#[test]
fn test_steering_sent_only_on_change_including_release() {
    let mut app = app();
    press(&mut app, KeyCode::KeyW);
    assert_eq!(frame(&mut app), vec![steer(FORWARD, true)]);
    assert_eq!(frame(&mut app), vec![]);
    press(&mut app, KeyCode::ShiftLeft);
    assert_eq!(frame(&mut app), vec![steer(FORWARD, false)]);
    release(&mut app, KeyCode::KeyW);
    assert_eq!(frame(&mut app), vec![steer([0.0; 2], false)]);
    release(&mut app, KeyCode::ShiftLeft);
    assert_eq!(frame(&mut app), vec![]);
}

#[test]
fn test_isometric_mode_stops_and_sends_no_steering() {
    let mut app = app();
    press(&mut app, KeyCode::KeyW);
    frame(&mut app);
    app.world_mut().resource_mut::<CameraState>().mode = CameraMode::Isometric;
    assert_eq!(frame(&mut app), vec![steer([0.0; 2], false)]);
    press(&mut app, KeyCode::KeyA);
    assert_eq!(frame(&mut app), vec![]);
}

#[test]
fn test_focus_loss_stops_until_focus_returns() {
    let mut app = app();
    press(&mut app, KeyCode::KeyW);
    frame(&mut app);
    let window = Entity::PLACEHOLDER;
    app.world_mut().write_message(WindowFocused {
        window,
        focused: false,
    });
    assert_eq!(frame(&mut app), vec![steer([0.0; 2], false)]);
    assert_eq!(frame(&mut app), vec![]);
    app.world_mut().write_message(WindowFocused {
        window,
        focused: true,
    });
    assert_eq!(frame(&mut app), vec![steer(FORWARD, true)]);
}

#[test]
fn test_held_steering_is_resent_after_lead_change() {
    let mut app = app();
    spawn_party(&mut app);
    press(&mut app, KeyCode::KeyW);
    assert_eq!(frame(&mut app), vec![steer(FORWARD, true)]);
    app.world_mut()
        .resource_mut::<GameSession>()
        .0
        .step(GameCommand::CycleLead);
    assert_eq!(frame(&mut app), vec![steer(FORWARD, true)]);
    assert_eq!(frame(&mut app), vec![]);
}

#[test]
fn test_held_steering_is_resent_after_interaction() {
    let mut app = app();
    press(&mut app, KeyCode::KeyW);
    frame(&mut app);
    app.world_mut()
        .write_message(SimEvent(GameEvent::Interacted {
            actor_uid: EntityUid::new(),
            target_uid: EntityUid::new(),
            kind: InteractableKind::Door,
            name: "Door".to_string(),
        }));
    assert_eq!(frame(&mut app), vec![steer(FORWARD, true)]);
}

fn spawn_window(app: &mut App) -> Entity {
    let mut window = Window::default();
    window.set_cursor_position(Some(Vec2::new(100.0, 100.0)));
    app.world_mut().spawn((window, PrimaryWindow)).id()
}

fn move_cursor(app: &mut App, window: Entity, to: Vec2) {
    let Some(mut window) = app.world_mut().get_mut::<Window>(window) else {
        panic!("window entity");
    };
    window.set_cursor_position(Some(to));
}

fn point_at(app: &mut App, target: PointerTarget) {
    app.world_mut().resource_mut::<PointerProbe>().0 = target;
}

fn mouse(app: &mut App, down: bool) -> Vec<GameCommand> {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if down {
        buttons.press(MouseButton::Left);
    } else {
        buttons.release(MouseButton::Left);
    }
    frame(app)
}

fn isometric_app() -> (App, Entity) {
    let mut app = app();
    app.world_mut().resource_mut::<CameraState>().mode = CameraMode::Isometric;
    let window = spawn_window(&mut app);
    (app, window)
}

#[test]
fn test_ground_click_orders_party_and_shows_marker() {
    let (mut app, _) = isometric_app();
    spawn_party(&mut app);
    point_at(&mut app, PointerTarget::Ground(Vec3::new(1.0, 0.0, 2.0)));
    assert_eq!(mouse(&mut app, true), vec![]);
    let order = GameCommand::MovePartyTo {
        target: WorldPos::from_xyz(1.0, 0.0, 2.0),
    };
    assert_eq!(mouse(&mut app, false), vec![order]);

    app.world_mut()
        .write_message(SimEvent(GameEvent::MoveOrdered {
            target: WorldPos::from_xyz(1.0, 0.0, 2.0),
        }));
    frame(&mut app);
    assert_eq!(
        app.world().resource::<DestinationMarker>().point,
        Some(Vec3::new(1.0, 0.0, 2.0))
    );
    for _ in 0..20 {
        frame(&mut app);
    }
    assert_eq!(app.world().resource::<DestinationMarker>().point, None);
}

#[test]
fn test_drag_release_and_ui_press_are_not_clicks() {
    let (mut app, window) = isometric_app();
    point_at(&mut app, PointerTarget::Ground(Vec3::ZERO));
    mouse(&mut app, true);
    move_cursor(&mut app, window, Vec2::new(150.0, 100.0));
    frame(&mut app);
    move_cursor(&mut app, window, Vec2::new(100.0, 100.0));
    assert_eq!(mouse(&mut app, false), vec![]);

    app.world_mut().resource_mut::<UiPointerState>().over_ui = true;
    mouse(&mut app, true);
    app.world_mut().resource_mut::<UiPointerState>().over_ui = false;
    assert_eq!(mouse(&mut app, false), vec![]);
}

fn spawn_chest(app: &mut App) -> (Entity, EntityUid) {
    let uid = EntityUid::new();
    let transform = Transform::from_xyz(0.0, 0.0, 4.2);
    let entity = app
        .world_mut()
        .spawn((
            InteractableEntity {
                uid,
                name: "Iron Chest".to_string(),
                kind: InteractableKind::Container,
                half_extents: Vec3::splat(0.5),
            },
            transform,
            GlobalTransform::from(transform),
        ))
        .id();
    (entity, uid)
}

#[test]
fn test_click_on_interactable_in_third_person_interacts() {
    let mut app = app();
    let (entity, uid) = spawn_chest(&mut app);
    point_at(&mut app, PointerTarget::Interactable { entity, uid });
    mouse(&mut app, true);
    assert_eq!(
        mouse(&mut app, false),
        vec![GameCommand::Interact { target_uid: uid }]
    );
}

fn cursor_icon(app: &App, window: Entity) -> Option<SystemCursorIcon> {
    match app.world().get::<CursorIcon>(window) {
        Some(CursorIcon::System(icon)) => Some(*icon),
        _ => None,
    }
}

#[test]
fn test_hover_sets_label_and_cursor_then_clears() {
    let mut app = app();
    let window = spawn_window(&mut app);
    spawn_party(&mut app);
    let (entity, uid) = spawn_chest(&mut app);
    point_at(&mut app, PointerTarget::Interactable { entity, uid });
    frame(&mut app);
    let hover = app.world().resource::<HoverState>();
    assert_eq!(hover.entity, Some(entity));
    assert_eq!(hover.label.as_deref(), Some("Open Iron Chest (4.2 m)"));
    assert_eq!(cursor_icon(&app, window), Some(SystemCursorIcon::Grab));

    app.world_mut().resource_mut::<UiPointerState>().over_ui = true;
    frame(&mut app);
    assert_eq!(app.world().resource::<HoverState>().entity, None);
    assert_eq!(cursor_icon(&app, window), Some(SystemCursorIcon::Default));

    app.world_mut().resource_mut::<UiPointerState>().over_ui = false;
    frame(&mut app);
    app.world_mut().despawn(entity);
    frame(&mut app);
    let hover = app.world().resource::<HoverState>();
    assert_eq!(hover.entity, None);
    assert_eq!(hover.label, None);
}

#[test]
fn test_plugin_runs_picking_and_gizmo_systems_when_engine_resources_exist() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        bevy::gizmos::GizmoPlugin,
    ))
    .init_resource::<Assets<Mesh>>()
    // Needed by Bevy's own skinned-bounds gizmo system.
    .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
    .add_plugins(GameInputPlugin);
    let (entity, uid) = spawn_chest(&mut app);
    point_at(&mut app, PointerTarget::Interactable { entity, uid });
    app.update();
    // Without a window or camera the real probe reports nothing.
    assert_eq!(
        app.world().resource::<PointerProbe>().0,
        PointerTarget::Nothing
    );
    app.world_mut().resource_mut::<HoverState>().entity = Some(entity);
    app.world_mut().resource_mut::<DestinationMarker>().point = Some(Vec3::ZERO);
    app.world_mut()
        .resource_mut::<DestinationMarker>()
        .remaining_secs = 1.0;
    app.update();
}
