// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Collider change detection, tile baking, and island publication.

use super::{ExcludeColliderFromNavmesh, NavArchipelago, NavTiles, Tracked};
use crate::config::{CELL_HEIGHT_M, NavConfig, TileCoord};
use crate::mesh::{HeightMesh, HeightPatch, TileMesh, stitch};
use crate::world::to_landmass_mesh;
use avian3d::prelude::{
    Collider, ColliderDisabled, ColliderOf, Position, RigidBody, Rotation, Sensor, SimpleCollider,
};
use bevy::ecs::system::ParamSet;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::shape::Aabb3d;
use bevy_landmass::coords::ThreeD;
use bevy_landmass::{ArchipelagoRef3d, Island, NavMesh3d, NavMeshHandle, NavMeshHandle3d};
use bevy_rerecast::{Navmesh, NavmeshSettings, generator::NavmeshGenerator};
use landmass_rerecast::convert_rerecast_navmesh_to_landmass_navmesh;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Colliders wider than this (such as half-spaces) are not baked.
const MAX_COLLIDER_EXTENT_M: f32 = 4096.0;

type BakeableColliders<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Collider,
        &'static Position,
        &'static Rotation,
        &'static ColliderOf,
    ),
    (
        Without<ExcludeColliderFromNavmesh>,
        Without<Sensor>,
        Without<ColliderDisabled>,
    ),
>;

/// Marks the tiles touched by any collider change.
pub(super) fn track_colliders(
    colliders: BakeableColliders,
    bodies: Query<&RigidBody, Without<ExcludeColliderFromNavmesh>>,
    mut tiles: ResMut<NavTiles>,
) {
    let tiles = tiles.as_mut();
    tiles.waiting = false;
    let mut seen = BTreeSet::new();
    for (entity, collider, position, rotation, collider_of) in &colliders {
        if !bodies.get(collider_of.body).is_ok_and(RigidBody::is_static) {
            continue;
        }
        seen.insert(entity);
        if *position == Position::PLACEHOLDER || *rotation == Rotation::PLACEHOLDER {
            tiles.waiting = true;
            continue;
        }
        let shape = collider.shape_scaled();
        let unchanged = tiles.colliders.get(&entity).is_some_and(|old| {
            old.position == position.0
                && old.rotation == rotation.0
                && Arc::ptr_eq(&old.shape.0, &shape.0)
        });
        if unchanged {
            continue;
        }
        let aabb = collider.aabb(position.0, rotation.0, 0.0);
        let extent = aabb.max - aabb.min;
        let covered = if extent.is_finite() && extent.max_element() <= MAX_COLLIDER_EXTENT_M {
            tiles
                .config
                .tiles_touching([aabb.min.x, aabb.min.z], [aabb.max.x, aabb.max.z])
        } else {
            warn!("collider {entity} is too large to bake into the NavMesh");
            Vec::new()
        };
        tiles.dirty.extend(covered.iter().copied());
        let current = Tracked {
            position: position.0,
            rotation: rotation.0,
            shape: shape.clone(),
            min: aabb.min,
            max: aabb.max,
            tiles: covered,
        };
        if let Some(old) = tiles.colliders.insert(entity, current) {
            tiles.dirty.extend(old.tiles);
        }
    }

    let dirty = &mut tiles.dirty;
    tiles.colliders.retain(|entity, old| {
        let keep = seen.contains(entity);
        if !keep {
            dirty.extend(old.tiles.iter().copied());
        }
        keep
    });
}

/// Where finished tiles are published.
struct Publisher<'a, 'w, 's> {
    archipelago: Entity,
    meshes: &'a mut Assets<NavMesh3d>,
    commands: &'a mut Commands<'w, 's>,
}

impl Publisher<'_, '_, '_> {
    /// Records a bake result and republishes every seam it may have changed.
    fn set_tile(&mut self, tiles: &mut NavTiles, coord: TileCoord, mesh: Option<TileMesh>) {
        match mesh {
            Some(mesh) => tiles.raw.insert(coord, mesh),
            None => tiles.raw.remove(&coord),
        };
        for near in coord.neighborhood() {
            let mesh = stitch(&tiles.config, near, &tiles.raw);
            if tiles.islands.get(&near).map(|(_, old)| old) == mesh.as_ref() {
                continue;
            }
            let valid = mesh.and_then(|mesh| {
                to_landmass_mesh::<ThreeD>(&mesh, Vec3::from)
                    .validate()
                    .map_err(|err| warn!("invalid nav tile {near:?}: {err}"))
                    .ok()
                    .map(|valid| (mesh, valid))
            });
            let island = tiles.islands.remove(&near).map(|(island, _)| island);
            let Some((mesh, valid)) = valid else {
                if let Some(island) = island {
                    self.commands.entity(island).try_despawn();
                }
                continue;
            };
            let handle: NavMeshHandle3d = NavMeshHandle(self.meshes.add(NavMesh3d {
                nav_mesh: Arc::new(valid),
            }));
            let island = match island {
                Some(island) => {
                    self.commands.entity(island).insert(handle);
                    island
                }
                None => self
                    .commands
                    .spawn((
                        Island,
                        ArchipelagoRef3d::new(self.archipelago),
                        handle,
                        Transform::default(),
                    ))
                    .id(),
            };
            tiles.islands.insert(near, (island, mesh));
        }
    }
}

/// Publishes finished bakes and starts one for every changed tile.
pub(super) fn bake_tiles(
    mut tiles: ResMut<NavTiles>,
    mut rerecast: ParamSet<(ResMut<Assets<Navmesh>>, NavmeshGenerator)>,
    mut meshes: ResMut<Assets<NavMesh3d>>,
    archipelago: Res<NavArchipelago>,
    mut commands: Commands,
) {
    let tiles = tiles.as_mut();
    if tiles.reset_requested {
        for (island, _) in tiles.islands.values() {
            commands.entity(*island).try_despawn();
        }
        *tiles = NavTiles::new(tiles.config);
        // Colliders are seen as new on the next frame; not ready until then.
        tiles.waiting = true;
        return;
    }
    let mut publisher = Publisher {
        archipelago: archipelago.0,
        meshes: &mut meshes,
        commands: &mut commands,
    };

    let mut finished = Vec::new();
    for (&coord, handle) in &tiles.pending {
        if let Some(navmesh) = rerecast.p0().remove(handle) {
            finished.push((coord, tile_mesh(&navmesh, &tiles.config, coord)));
        } else if rerecast.p1().regenerate(handle, NavmeshSettings::default()) {
            // No longer queued yet no result: Recast failed (and logged why).
            // Dropping the handle below cancels the request just made.
            finished.push((coord, None));
        }
    }
    for (coord, mesh) in finished {
        tiles.pending.remove(&coord);
        tiles.baked.insert(coord);
        *tiles.bakes.entry(coord).or_default() += 1;
        publisher.set_tile(tiles, coord, mesh);
    }

    // A tile already baking stays dirty until that bake finishes.
    let startable: Vec<TileCoord> = tiles
        .dirty
        .iter()
        .filter(|coord| !tiles.pending.contains_key(coord))
        .copied()
        .collect();
    for coord in startable {
        tiles.dirty.remove(&coord);
        match bake_settings(tiles, coord) {
            Some(settings) => {
                let handle = rerecast.p1().generate(settings);
                tiles.pending.insert(coord, handle);
            }
            None => {
                tiles.baked.remove(&coord);
                publisher.set_tile(tiles, coord, None);
            }
        }
    }
    tiles.settled |= tiles.is_ready();
}

/// Recast settings for one tile, or `None` if no collider touches it.
fn bake_settings(tiles: &NavTiles, coord: TileCoord) -> Option<NavmeshSettings> {
    let mut filter = HashSet::default();
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for (&entity, collider) in &tiles.colliders {
        if collider.tiles.contains(&coord) {
            filter.insert(entity);
            low = low.min(collider.min.y);
            high = high.max(collider.max.y);
        }
    }
    if filter.is_empty() {
        return None;
    }
    let config = &tiles.config;
    let (min, max) = config.bake_bounds(coord, low, high);
    Some(NavmeshSettings {
        agent_radius: config.agent_radius,
        agent_height: config.agent_height,
        walkable_climb: config.recast_climb(),
        walkable_slope_angle: config.max_slope_deg.to_radians(),
        cell_size_fraction: config.agent_radius / config.cell_size(),
        cell_height_fraction: config.agent_radius / CELL_HEIGHT_M,
        tile_size: config.tile_cells(),
        tiling: true,
        aabb: Some(Aabb3d {
            min: Vec3::from(min).into(),
            max: Vec3::from(max).into(),
        }),
        filter: Some(filter),
        ..NavmeshSettings::default()
    })
}

/// Converts a Recast result, or `None` if nothing in it is walkable.
fn tile_mesh(navmesh: &Navmesh, config: &NavConfig, coord: TileCoord) -> Option<TileMesh> {
    let converted = convert_rerecast_navmesh_to_landmass_navmesh(navmesh);
    if converted.polygons.is_empty() {
        return None;
    }
    let mut mesh = TileMesh {
        vertices: converted.vertices.iter().map(Vec3::to_array).collect(),
        polygons: converted.polygons,
        height_mesh: converted.height_mesh.map(|height| HeightMesh {
            patches: height
                .polygons
                .iter()
                .map(|p| HeightPatch {
                    base_vertex: p.base_vertex_index,
                    vertex_count: p.vertex_count,
                    base_triangle: p.base_triangle_index,
                    triangle_count: p.triangle_count,
                })
                .collect(),
            vertices: height.vertices.iter().map(Vec3::to_array).collect(),
            triangles: height.triangles,
        }),
    };
    mesh.snap_to_borders(config, coord);
    Some(mesh)
}
