// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ray cast tests against real meshes in a headless world.

use super::*;
use acrux_domain::interaction::InteractableKind;
use acrux_terrain::{ChunkCoord, LodLevel};
use bevy::camera::primitives::Aabb;
use bevy::ecs::system::RunSystemOnce;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.init_resource::<Assets<Mesh>>();
    app
}

fn spawn_mesh(app: &mut App, shape: Cuboid, at: Vec3, extra: impl Bundle) -> Entity {
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(shape);
    let transform = Transform::from_translation(at);
    app.world_mut()
        .spawn((
            Mesh3d(mesh),
            // The render plugins that normally require this are absent.
            Visibility::default(),
            Aabb {
                center: Vec3::ZERO.into(),
                half_extents: shape.half_size.into(),
            },
            transform,
            GlobalTransform::from(transform),
            extra,
        ))
        .id()
}

fn chunk() -> TerrainChunkEntity {
    TerrainChunkEntity {
        coord: ChunkCoord::new(0, 0),
        lod: LodLevel::Lod0,
    }
}

fn spawn_floor(app: &mut App) -> Entity {
    spawn_mesh(
        app,
        Cuboid::new(20.0, 1.0, 20.0),
        Vec3::new(0.0, -0.5, 0.0),
        chunk(),
    )
}

fn interactable(app: &mut App, at: Vec3, half_extents: Vec3) -> (Entity, EntityUid) {
    let uid = EntityUid::new();
    let transform = Transform::from_translation(at);
    let entity = app
        .world_mut()
        .spawn((
            InteractableEntity {
                uid,
                name: "Chest".to_string(),
                kind: InteractableKind::Container,
                half_extents,
            },
            transform,
            GlobalTransform::from(transform),
        ))
        .id();
    (entity, uid)
}

fn cast_with_party(
    app: &mut App,
    origin: Vec3,
    direction: Dir3,
    include_party: bool,
) -> PointerTarget {
    let ray = Ray3d::new(origin, direction);
    let result =
        app.world_mut()
            .run_system_once(move |mut ray_cast: MeshRayCast, scene: PickScene| {
                cast_pointer(
                    &mut ray_cast,
                    &scene,
                    ray,
                    RayCastVisibility::Any,
                    include_party,
                )
            });
    let Ok(target) = result else {
        panic!("ray cast system failed to run");
    };
    target
}

fn cast(app: &mut App, origin: Vec3, direction: Dir3) -> PointerTarget {
    cast_with_party(app, origin, direction, false)
}

fn down_at(app: &mut App, x: f32, z: f32) -> PointerTarget {
    cast(app, Vec3::new(x, 10.0, z), Dir3::NEG_Y)
}

#[test]
fn test_cast_pointer_on_terrain_returns_ground_point() {
    let mut app = app();
    spawn_floor(&mut app);
    let target = down_at(&mut app, 2.0, 3.0);
    let PointerTarget::Ground(point) = target else {
        panic!("expected ground, got {target:?}");
    };
    assert!(point.distance(Vec3::new(2.0, 0.0, 3.0)) < 1e-4);
}

#[test]
fn test_cast_pointer_wall_face_and_sky_are_not_ground() {
    let mut app = app();
    spawn_mesh(&mut app, Cuboid::new(4.0, 4.0, 1.0), Vec3::ZERO, chunk());
    let face = cast(&mut app, Vec3::new(0.0, 0.0, 10.0), Dir3::NEG_Z);
    assert_eq!(face, PointerTarget::Obstacle);
    let sky = cast(&mut app, Vec3::new(0.0, 10.0, 0.0), Dir3::Y);
    assert_eq!(sky, PointerTarget::Nothing);
}

#[test]
fn test_cast_pointer_scatter_prop_on_chunk_is_obstacle() {
    let mut app = app();
    let floor = spawn_floor(&mut app);
    let Ok(model_id) = acrux_domain::types::ContentId::new("rock") else {
        panic!("valid id");
    };
    spawn_mesh(
        &mut app,
        Cuboid::new(2.0, 1.0, 2.0),
        Vec3::new(0.0, 0.5, 0.0),
        (
            TerrainScatterProp {
                chunk: ChunkCoord::new(0, 0),
                model_id,
            },
            ChildOf(floor),
        ),
    );
    assert_eq!(down_at(&mut app, 0.0, 0.0), PointerTarget::Obstacle);
}

#[test]
fn test_cast_pointer_passes_through_party_avatars_and_ignored_meshes() {
    let mut app = app();
    spawn_floor(&mut app);
    let avatar = app
        .world_mut()
        .spawn(PartyAvatar {
            uid: EntityUid::new(),
            slot: 0,
        })
        .id();
    spawn_mesh(
        &mut app,
        Cuboid::new(1.0, 2.0, 1.0),
        Vec3::new(0.0, 1.0, 0.0),
        ChildOf(avatar),
    );
    spawn_mesh(
        &mut app,
        Cuboid::new(1.0, 0.1, 1.0),
        Vec3::new(0.0, 4.0, 0.0),
        Pickable::IGNORE,
    );
    assert!(matches!(
        down_at(&mut app, 0.0, 0.0),
        PointerTarget::Ground(_)
    ));
}

#[test]
fn test_cast_pointer_with_include_party_picks_avatar_mesh_and_bounds() {
    let mut app = app();
    spawn_floor(&mut app);
    let uid = EntityUid::new();
    let transform = Transform::from_xyz(0.0, 0.0, 0.0);
    let avatar = app
        .world_mut()
        .spawn((
            PartyAvatar { uid, slot: 0 },
            transform,
            GlobalTransform::from(transform),
        ))
        .id();
    // Normal mode passes through party avatar bounds to the floor.
    assert!(matches!(
        cast_with_party(&mut app, Vec3::new(0.0, 10.0, 0.0), Dir3::NEG_Y, false),
        PointerTarget::Ground(_)
    ));
    // Ally-targeting mode hits the party avatar via bounds even without a mesh.
    assert_eq!(
        cast_with_party(&mut app, Vec3::new(0.0, 10.0, 0.0), Dir3::NEG_Y, true),
        PointerTarget::PartyMember {
            entity: avatar,
            uid,
        }
    );
    // A wall in front still occludes the party avatar.
    spawn_mesh(
        &mut app,
        Cuboid::new(4.0, 4.0, 0.5),
        Vec3::new(0.0, 0.0, 3.0),
        chunk(),
    );
    assert_eq!(
        cast_with_party(&mut app, Vec3::new(0.0, 0.5, 10.0), Dir3::NEG_Z, true),
        PointerTarget::Obstacle
    );
}

#[test]
fn test_cast_pointer_looks_through_cut_away_geometry_when_something_is_behind() {
    let mut app = app();
    let faded = || CutawayOriginal {
        owner: Entity::PLACEHOLDER,
        original: Handle::default(),
        faded: Handle::default(),
    };
    spawn_mesh(
        &mut app,
        Cuboid::new(4.0, 0.2, 4.0),
        Vec3::new(0.0, 3.0, 0.0),
        (chunk(), faded()),
    );
    // Alone, the faded surface is still clickable.
    let roof = down_at(&mut app, 0.0, 0.0);
    assert!(matches!(roof, PointerTarget::Ground(p) if p.y > 3.0));
    spawn_floor(&mut app);
    let floor = down_at(&mut app, 0.0, 0.0);
    assert!(matches!(floor, PointerTarget::Ground(p) if p.y.abs() < 1e-4));
}

#[test]
fn test_cast_pointer_descendant_mesh_resolves_to_interactable() {
    let mut app = app();
    spawn_floor(&mut app);
    let (root, uid) = interactable(&mut app, Vec3::ZERO, Vec3::splat(0.1));
    let node = app.world_mut().spawn(ChildOf(root)).id();
    spawn_mesh(
        &mut app,
        Cuboid::new(1.0, 1.0, 1.0),
        Vec3::new(0.0, 0.5, 0.0),
        ChildOf(node),
    );
    assert_eq!(
        down_at(&mut app, 0.4, 0.4),
        PointerTarget::Interactable { entity: root, uid }
    );
}

#[test]
fn test_cast_pointer_uses_bounds_when_no_mesh_is_hit() {
    let mut app = app();
    spawn_floor(&mut app);
    let (entity, uid) = interactable(&mut app, Vec3::ZERO, Vec3::new(0.5, 1.0, 0.5));
    assert_eq!(
        down_at(&mut app, 0.2, 0.2),
        PointerTarget::Interactable { entity, uid }
    );
    assert!(matches!(
        down_at(&mut app, 3.0, 0.0),
        PointerTarget::Ground(_)
    ));
}

#[test]
fn test_cast_pointer_wall_in_front_hides_interactable_bounds() {
    let mut app = app();
    spawn_mesh(
        &mut app,
        Cuboid::new(4.0, 4.0, 0.5),
        Vec3::new(0.0, 0.0, 3.0),
        chunk(),
    );
    interactable(&mut app, Vec3::ZERO, Vec3::new(0.5, 1.0, 0.5));
    let target = cast(&mut app, Vec3::new(0.0, 0.5, 10.0), Dir3::NEG_Z);
    assert_eq!(target, PointerTarget::Obstacle);
}

#[test]
fn test_ray_box_distance_rests_on_origin_and_rejects_inside_start() {
    let transform = GlobalTransform::from_xyz(0.0, 0.0, 0.0);
    let half = Vec3::new(0.5, 1.0, 0.5);
    let above = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::NEG_Y);
    assert!(ray_box_distance(above, &transform, half).is_some_and(|d| (d - 3.0).abs() < 1e-5));
    let below_floor = Ray3d::new(Vec3::new(-5.0, -0.5, 0.0), Dir3::X);
    assert_eq!(ray_box_distance(below_floor, &transform, half), None);
    let inside = Ray3d::new(Vec3::new(0.0, 1.0, 0.0), Dir3::X);
    assert_eq!(ray_box_distance(inside, &transform, half), None);
}

#[test]
fn test_ignore_decorative_meshes_marks_grass_and_sky() {
    let mut app = app();
    app.add_systems(Update, ignore_decorative_meshes);
    let grass = app
        .world_mut()
        .spawn(TerrainGrassEntity {
            chunk: ChunkCoord::new(0, 0),
        })
        .id();
    let stars = app.world_mut().spawn(SkyStarField).id();
    app.update();
    for entity in [grass, stars] {
        assert_eq!(app.world().get::<Pickable>(entity), Some(&Pickable::IGNORE));
    }
}
