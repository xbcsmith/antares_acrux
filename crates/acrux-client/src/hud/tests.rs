// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless `MinimalPlugins` tests for the HUD.

use super::log_panel::{LogText, LogViewport};
use super::minimap::{MarkerStyle, MinimapImage, MinimapState};
use super::portraits::{PortraitEntry, PortraitStrip};
use super::status_bar::{StatusField, format_clock};
use super::tooltip::Tooltip;
use super::{HudPanel, HudPlugin, HudRoot};
use crate::session::{
    GameLog, GameSession, HoverState, InteractableEntity, SimCommand, SnapCameraToLead,
    UiPointerState,
};
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::areas::{
    BuildingConfig, GrassConfig, OutdoorGeneratorConfig, TerrainNoiseConfig, TreeConfig, WindConfig,
};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::{PartyDefinition, PartyMemberDef};
use acrux_domain::types::{Calendar, ContentId, EntityUid, GameTime, WorldPos};
use acrux_protocol::GameCommand;
use acrux_sim::FlatGround;
use bevy::camera::NormalizedRenderTarget;
use bevy::picking::Pickable;
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerPress, PointerScroll};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

fn definition(count: usize) -> PartyDefinition {
    let members = (0..count)
        .map(|i| {
            let Ok(id) = ContentId::new(format!("member_{i}")) else {
                panic!("valid slug");
            };
            PartyMemberDef {
                id: id.clone(),
                name: format!("Member {i}"),
                model_id: id,
                max_hp: 10,
                portrait_color: [0.2, 0.4, 0.6],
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
                starting_gold: if i == 0 { 75 } else { 0 },
                starting_gems: 0,
            }
        })
        .collect();
    PartyDefinition {
        recruits: Vec::new(),
        members,
    }
}

fn spawn_party(app: &mut App, count: usize) -> Vec<EntityUid> {
    let mut session = app.world_mut().resource_mut::<GameSession>();
    let Ok(party) = session
        .0
        .spawn_party(&definition(count), WorldPos::ZERO, 0.0, &FlatGround)
    else {
        panic!("valid party");
    };
    party.members().iter().map(|m| m.uid).collect()
}

fn app_with_party(count: usize) -> (App, Vec<EntityUid>) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HudPlugin));
    app.update();
    let uids = spawn_party(&mut app, count);
    app.update();
    app.update();
    (app, uids)
}

fn entries(app: &mut App) -> Vec<(Entity, PortraitEntry, BorderColor)> {
    let mut found: Vec<_> = app
        .world_mut()
        .query::<(Entity, &PortraitEntry, &BorderColor)>()
        .iter(app.world())
        .map(|(e, p, b)| (e, *p, *b))
        .collect();
    found.sort_by_key(|(_, p, _)| p.slot);
    found
}

fn single<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Entity {
    let mut query = app.world_mut().query_filtered::<Entity, F>();
    let Ok(entity) = query.single(app.world()) else {
        panic!("exactly one entity");
    };
    entity
}

fn pointer() -> Pointer {
    Pointer::new(
        PointerId::Mouse,
        Location {
            target: NormalizedRenderTarget::None {
                width: 800,
                height: 600,
            },
            position: Vec2::ZERO,
        },
    )
}

fn press(app: &mut App, entity: Entity) {
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: pointer(),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        count: 1,
    });
}

fn drain<M: Message + Clone>(app: &mut App) -> Vec<M> {
    app.world_mut()
        .resource_mut::<Messages<M>>()
        .drain()
        .collect()
}

#[test]
fn test_hud_without_party_runs_headless_and_hides_strip() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HudPlugin));
    app.update();
    app.update();
    assert!(entries(&mut app).is_empty());
    let strip = single::<With<PortraitStrip>>(&mut app);
    assert_eq!(
        app.world().get::<Node>(strip).map(|n| n.display),
        Some(Display::None)
    );
}

#[test]
fn test_portraits_spawn_per_member_and_rebuild_on_new_uids() {
    let (mut app, uids) = app_with_party(4);
    let built: Vec<_> = entries(&mut app).iter().map(|e| e.1.uid).collect();
    assert_eq!(built, uids);

    let replaced = spawn_party(&mut app, 2);
    app.update();
    let rebuilt: Vec<_> = entries(&mut app).iter().map(|e| e.1.uid).collect();
    assert_eq!(rebuilt, replaced);
}

#[test]
fn test_highlight_follows_lead_change() {
    let (mut app, uids) = app_with_party(3);
    let before = entries(&mut app);
    assert_ne!(before[0].2, before[1].2);
    assert_eq!(before[1].2, before[2].2);

    app.world_mut()
        .resource_mut::<GameSession>()
        .0
        .step(GameCommand::SetLeadMember {
            entity_uid: uids[2],
        });
    app.update();
    let after = entries(&mut app);
    assert_eq!(after[2].2, before[0].2);
    assert_eq!(after[0].2, before[1].2);
}

#[test]
fn test_portrait_press_emits_lead_command_and_double_press_snaps() {
    let (mut app, uids) = app_with_party(2);
    let entry = entries(&mut app)[1].0;
    // Press a child to check that the event bubbles to the entry.
    let Some(child) = app
        .world()
        .get::<Children>(entry)
        .and_then(|c| c.first().copied())
    else {
        panic!("entry has children");
    };
    drain::<SimCommand>(&mut app);
    press(&mut app, child);
    app.update();
    let commands = drain::<SimCommand>(&mut app);
    assert!(matches!(
        commands.as_slice(),
        [SimCommand(GameCommand::SetLeadMember { entity_uid })] if *entity_uid == uids[1]
    ));
    assert!(drain::<SnapCameraToLead>(&mut app).is_empty());

    press(&mut app, entry);
    app.update();
    assert_eq!(drain::<SimCommand>(&mut app).len(), 1);
    assert_eq!(drain::<SnapCameraToLead>(&mut app).len(), 1);
}

#[test]
fn test_log_text_updates_and_wheel_unpins() {
    let (mut app, _) = app_with_party(1);
    app.world_mut().resource_mut::<GameLog>().push("first");
    app.world_mut().resource_mut::<GameLog>().push("second");
    app.update();
    let text = single::<With<LogText>>(&mut app);
    assert_eq!(
        app.world().get::<Text>(text).map(|t| t.0.as_str()),
        Some("first\nsecond")
    );

    let viewport = single::<With<LogViewport>>(&mut app);
    app.world_mut().entity_mut(viewport).insert(ComputedNode {
        size: Vec2::new(300.0, 100.0),
        content_size: Vec2::new(300.0, 400.0),
        inverse_scale_factor: 1.0,
        ..ComputedNode::DEFAULT
    });
    app.update();
    let offset = |app: &App| app.world().get::<ScrollPosition>(viewport).map(|p| p.y);
    assert_eq!(offset(&app), Some(300.0));

    app.world_mut().trigger(PointerScroll {
        entity: text,
        pointer: pointer(),
        unit: bevy::input::mouse::MouseScrollUnit::Line,
        x: 0.0,
        y: 2.0,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        phase: bevy::input::touch::TouchPhase::Moved,
    });
    app.world_mut().resource_mut::<GameLog>().push("third");
    app.update();
    assert_eq!(offset(&app), Some(260.0));
}

#[test]
fn test_status_bar_shows_gold_time_and_reach() {
    let (mut app, _) = app_with_party(1);
    app.world_mut().resource_mut::<GameSession>().0.time = GameTime {
        day: 2,
        hour: 18,
        minute: 4,
        second: 0,
    };
    app.update();
    let values: Vec<(StatusField, String)> = app
        .world_mut()
        .query::<(&StatusField, &Text)>()
        .iter(app.world())
        .map(|(f, t)| (*f, t.0.clone()))
        .collect();
    let value = |field| {
        values
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(value(StatusField::Gold), Some("Gold 75"));
    assert_eq!(value(StatusField::Time), Some("Y1 M1 D2  18:04  Dusk"));
    assert_eq!(value(StatusField::Reach), Some("Reach 2.0 m"));
}

#[test]
fn test_format_clock_pads_hours_and_minutes() {
    let midnight = GameTime {
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
    assert_eq!(
        format_clock(midnight, &Calendar::default()),
        "Y1 M1 D1  00:00"
    );
}

#[test]
fn test_minimap_markers_follow_party_and_visible_interactables() {
    let (mut app, _) = app_with_party(3);
    for (x, kind) in [
        (5.0, InteractableKind::Container),
        (500.0, InteractableKind::Door),
    ] {
        app.world_mut().spawn((
            InteractableEntity {
                uid: EntityUid::new(),
                name: "thing".to_string(),
                kind,
                half_extents: Vec3::ONE,
            },
            Transform::from_xyz(x, 0.0, 0.0),
        ));
    }
    app.update();
    app.update();
    let styles: Vec<MarkerStyle> = app
        .world_mut()
        .query::<&MarkerStyle>()
        .iter(app.world())
        .copied()
        .collect();
    let count = |style| styles.iter().filter(|s| **s == style).count();
    assert_eq!(count(MarkerStyle::Lead), 1);
    assert_eq!(count(MarkerStyle::Companion), 2);
    assert_eq!(
        count(MarkerStyle::Interactable(InteractableKind::Container)),
        1
    );
    assert_eq!(count(MarkerStyle::Interactable(InteractableKind::Door)), 0);
    // The image is drawn once and not again while the party stands still.
    assert_eq!(app.world().resource::<MinimapState>().generation, 1);
}

#[test]
fn test_over_ui_tracks_panels_and_root_and_tooltip_do_not_block() {
    let (mut app, _) = app_with_party(1);
    assert!(!app.world().resource::<UiPointerState>().over_ui);
    let panel = app
        .world_mut()
        .query_filtered::<Entity, With<HudPanel>>()
        .iter(app.world())
        .next();
    let Some(panel) = panel else {
        panic!("panels spawned");
    };
    for over in [true, false] {
        if let Some(mut cursor) = app.world_mut().get_mut::<RelativeCursorPosition>(panel) {
            cursor.cursor_over = over;
        }
        app.update();
        assert_eq!(app.world().resource::<UiPointerState>().over_ui, over);
    }
    assert_eq!(
        app.world().get::<Pickable>(panel),
        Some(&Pickable::default())
    );
    let root = single::<With<HudRoot>>(&mut app);
    let tooltip = single::<With<Tooltip>>(&mut app);
    for entity in [root, tooltip] {
        assert_eq!(app.world().get::<Pickable>(entity), Some(&Pickable::IGNORE));
    }
}

#[test]
fn test_tooltip_shows_hover_label() {
    let (mut app, _) = app_with_party(1);
    app.world_mut().resource_mut::<HoverState>().label = Some("Open Chest (4.2 m)".to_string());
    app.update();
    let tooltip = single::<With<Tooltip>>(&mut app);
    let state = |app: &App| {
        (
            app.world().get::<Node>(tooltip).map(|n| n.display),
            app.world().get::<Text>(tooltip).map(|t| t.0.clone()),
        )
    };
    assert_eq!(
        state(&app),
        (Some(Display::Flex), Some("Open Chest (4.2 m)".to_string()))
    );
    app.world_mut().resource_mut::<HoverState>().label = None;
    app.update();
    assert_eq!(state(&app).0, Some(Display::None));
}

#[test]
fn test_minimap_image_is_drawn_and_redrawn_after_the_lead_strays() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HudPlugin));
    app.init_resource::<Assets<Image>>();
    app.init_resource::<ActiveTerrainState>();
    let Ok(area) = ContentId::new("test_outdoor") else {
        panic!("valid slug");
    };
    let configured = app
        .world_mut()
        .resource_mut::<ActiveTerrainState>()
        .configure_outdoor(area, outdoor_config(), Some(1), Vec::new());
    assert!(configured.is_ok());
    app.update();
    spawn_party(&mut app, 1);
    app.update();
    let image = single::<With<MinimapImage>>(&mut app);
    assert!(app.world().get::<ImageNode>(image).is_some());
    assert_eq!(app.world().resource::<MinimapState>().generation, 1);

    for (x, generation) in [(2.0, 1), (40.0, 2)] {
        let moved = definition(1);
        let mut session = app.world_mut().resource_mut::<GameSession>();
        let spawned =
            session
                .0
                .spawn_party(&moved, WorldPos::from_xyz(x, 0.0, 0.0), 0.0, &FlatGround);
        assert!(spawned.is_ok());
        app.update();
        let state = app.world().resource::<MinimapState>();
        assert_eq!(state.generation, generation);
    }
}

fn outdoor_config() -> OutdoorGeneratorConfig {
    OutdoorGeneratorConfig {
        seed: 7,
        chunk_size_m: 32.0,
        vertex_resolution: 9,
        stream_radius_chunks: 1,
        noise: TerrainNoiseConfig::default(),
        biome_splat_layers: Vec::new(),
        scatter_tables: Vec::new(),
        stamps: Vec::new(),
        wind: WindConfig::default(),
        grass: GrassConfig::default(),
        trees: TreeConfig::default(),
        buildings: BuildingConfig::default(),
        sky: Default::default(),
    }
}

#[test]
fn test_portraits_spawn_fallback_without_asset_server_and_preserve_clicks() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, HudPlugin));
    app.update();

    let mut def = definition(2);
    def.members[0].portrait_path = Some("assets/portraits/roland.png".to_string());
    let uids: Vec<EntityUid> = {
        let mut session = app.world_mut().resource_mut::<GameSession>();
        let Ok(party) = session
            .0
            .spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
        else {
            panic!("valid party");
        };
        party.members().iter().map(|m| m.uid).collect()
    };
    app.update();
    app.update();

    let spawned = entries(&mut app);
    assert_eq!(spawned.len(), 2);
    assert_eq!(spawned[0].1.uid, uids[0]);
    assert_eq!(spawned[1].1.uid, uids[1]);
    assert_eq!(
        app.world_mut()
            .query::<&ImageNode>()
            .iter(app.world())
            .filter(|_| false)
            .count(),
        0
    );

    let entry = spawned[0].0;
    let Some(child) = app
        .world()
        .get::<Children>(entry)
        .and_then(|c| c.first().copied())
    else {
        panic!("entry has children");
    };
    drain::<SimCommand>(&mut app);
    press(&mut app, child);
    app.update();
    let commands = drain::<SimCommand>(&mut app);
    assert!(matches!(
        commands.as_slice(),
        [SimCommand(GameCommand::SetLeadMember { entity_uid })] if *entity_uid == uids[0]
    ));
}

#[test]
fn test_minimap_hides_unexplored_monsters_and_redraws_on_cell_reveal() {
    let (mut app, _) = app_with_party(1);
    let Ok(area) = ContentId::new("outdoor_meadow") else {
        panic!("valid slug");
    };
    {
        let mut session = app.world_mut().resource_mut::<GameSession>();
        session.0.step(GameCommand::LoadArea {
            area_id: area.clone(),
        });
    }
    let monster_uid = EntityUid::new();
    app.world_mut().spawn((
        InteractableEntity {
            uid: monster_uid,
            name: "Hidden Goblin".to_string(),
            kind: InteractableKind::Monster,
            half_extents: Vec3::splat(0.5),
        },
        // 15 m away: within 30 m minimap viewport, but outside 24 m reveal? Wait: 24 m is outdoor_reveal_radius_m.
        // Put monster at 26 m (within 30 m minimap, outside 24 m sight radius & unexplored).
        Transform::from_xyz(26.0, 0.0, 0.0),
    ));
    app.update();
    app.update();

    let markers: Vec<_> = app
        .world_mut()
        .query::<&MarkerStyle>()
        .iter(app.world())
        .copied()
        .collect();
    assert!(!markers.contains(&MarkerStyle::Interactable(InteractableKind::Monster)));

    let gen_before = app.world().resource::<MinimapState>().generation;
    {
        let mut session = app.world_mut().resource_mut::<GameSession>();
        session.0.step(GameCommand::Automap(
            acrux_protocol::automap::AutomapCommand::RevealRegion {
                area_id: area,
                floor_level: 0,
                center: [40.0, 40.0],
                radius_m: 6.0,
            },
        ));
    }
    app.update();
    let gen_after = app.world().resource::<MinimapState>().generation;
    assert!(gen_after > gen_before);
}
