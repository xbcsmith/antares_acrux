// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Rebuilds the static collision geometry the client bakes its NavMesh from.
//!
//! Mirrors the client's colliders: shapes rest on the model origin, actors are
//! never solid, and only closed, locked doors block. Terrain scatter tilt is
//! ignored, and spheres and capsules are approximated by upright cylinders.

use crate::database::ContentDatabase;
use acrux_domain::areas::AreaDefinition;
use acrux_domain::interaction::PropKind;
use acrux_domain::models::ColliderSpec;
use acrux_domain::types::{ContentId, WorldPos};
use acrux_nav::NavGeometry;
use acrux_terrain::{ChunkCoord, TerrainSampler, WfcDungeonLayout, generate_chunk_scatter};

/// The generated environment an area's authored objects stand in.
pub(crate) enum Ground {
    /// Heightmap terrain sampled within `[min_x, min_z, max_x, max_z]`.
    Terrain(Box<TerrainSampler>, [f32; 4]),
    /// WFC kit pieces.
    Dungeon(WfcDungeonLayout),
}

/// `position` with its height replaced by the terrain's when `snap` is set.
pub(crate) fn snapped(
    position: WorldPos,
    snap: bool,
    sampler: Option<&TerrainSampler>,
) -> WorldPos {
    match sampler {
        Some(sampler) if snap => WorldPos::from_xyz(
            position.x(),
            sampler.sample_height(position.x(), position.z()),
            position.z(),
        ),
        _ => position,
    }
}

pub(crate) fn area_geometry(
    db: &ContentDatabase,
    area: &AreaDefinition,
    ground: &Ground,
) -> NavGeometry {
    let mut geometry = NavGeometry::default();
    let mut add = |model_id: &ContentId, position: WorldPos, yaw_rad: f32, scale: [f32; 3]| {
        if let Some(model) = db.models.get(model_id) {
            add_collider(&mut geometry, &model.collider, position, yaw_rad, scale);
        }
    };

    let sampler = match ground {
        Ground::Terrain(sampler, region) => {
            for (model_id, position, yaw, scale) in scatter_props(sampler, *region) {
                add(&model_id, position, yaw, [scale; 3]);
            }
            Some(sampler.as_ref())
        }
        Ground::Dungeon(layout) => {
            for piece in &layout.pieces {
                let position = WorldPos(piece.world_pos);
                add(&piece.model_id, position, piece.rotation_y_rad, [1.0; 3]);
            }
            None
        }
    };

    for structure in &area.placed_structures {
        add(
            &structure.model_id,
            snapped(structure.position, structure.snap_to_terrain, sampler),
            structure.yaw_deg.to_radians(),
            structure.scale,
        );
    }
    for object in &area.interactables {
        let passable = object.kind == PropKind::Door && (object.starts_open || !object.locked);
        if !passable {
            add(
                &object.model_id,
                snapped(object.position, object.snap_to_terrain, sampler),
                object.yaw_deg.to_radians(),
                [1.0; 3],
            );
        }
    }

    if let Ground::Terrain(sampler, region) = ground {
        // The same vertex spacing as the client's full-detail chunk meshes.
        let config = sampler.config();
        let step = config.chunk_size_m / (config.vertex_resolution - 1) as f32;
        geometry.add_heightfield(*region, step, |x, z| sampler.sample_height(x, z));
    }
    geometry
}

fn scatter_props(
    sampler: &TerrainSampler,
    [min_x, min_z, max_x, max_z]: [f32; 4],
) -> Vec<(ContentId, WorldPos, f32, f32)> {
    let low = sampler.chunk_coord_for_world(min_x, min_z);
    let high = sampler.chunk_coord_for_world(max_x, max_z);
    (low.x..=high.x)
        .flat_map(|x| (low.z..=high.z).map(move |z| ChunkCoord { x, z }))
        .flat_map(|coord| generate_chunk_scatter(sampler, coord))
        .filter(|prop| {
            let [x, _, z] = prop.position;
            (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z)
        })
        .map(|p| (p.model_id, WorldPos(p.position), p.rotation_y, p.scale))
        .collect()
}

fn add_collider(
    geometry: &mut NavGeometry,
    spec: &ColliderSpec,
    base: WorldPos,
    yaw_rad: f32,
    [sx, sy, sz]: [f32; 3],
) {
    if !spec.has_valid_dimensions() {
        return;
    }
    let round = sx.max(sz);
    match *spec {
        ColliderSpec::None | ColliderSpec::Trimesh => {}
        ColliderSpec::Cuboid {
            half_extents: [hx, hy, hz],
        } => {
            let center = WorldPos::from_xyz(base.x(), base.y() + hy * sy, base.z());
            geometry.add_cuboid(center, [hx * sx, hy * sy, hz * sz], yaw_rad);
        }
        ColliderSpec::Cylinder { radius, height } => {
            geometry.add_cylinder(base, radius * round, height * sy);
        }
        ColliderSpec::Capsule { radius, height } => {
            geometry.add_cylinder(base, radius * round, (height + 2.0 * radius) * sy);
        }
        ColliderSpec::Sphere { radius } => {
            geometry.add_cylinder(base, radius * round, 2.0 * radius * sy);
        }
    }
}
