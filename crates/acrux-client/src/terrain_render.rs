// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Chunked procedural terrain streaming, `avian3d` collider attachment,
//! biome `.glb` scatter spawning, and GPU grass batch generation.

use crate::gltf_avatar::{
    GlbHandleCache, ModelDatabaseResource, attach_glb_model, collider_from_spec, spec_half_extents,
};
use crate::grass::{
    DEFAULT_GRASS_PATCH_RADIUS_M, GrassInstanceBatch, GrassInstanceGpu, GrassInstancingPlugin,
    GrassWindSettings, build_grass_patch_mesh,
};
use crate::session::Occluder;
use crate::sky::SkyPlugin;
use crate::terrain_material::{
    TerrainMaterialPlugin, TerrainSplatMaterial, build_terrain_splat_material,
};
use acrux_domain::areas::{GrassConfig, OutdoorGeneratorConfig};
use acrux_domain::types::ContentId;
use acrux_terrain::{
    ChunkCache, ChunkCoord, ChunkMeshData, LodLevel, TerrainError, TerrainSampler,
    generate_chunk_scatter, is_excluded_from_scatter,
};
use avian3d::prelude::{Collider, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rand::RngExt;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Marker component placed on the camera or lead actor driving terrain chunk streaming.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct TerrainFocus;

/// Component identifying a streamed terrain chunk entity in the Bevy world.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerrainChunkEntity {
    /// Integer chunk coordinate on the XZ grid.
    pub coord: ChunkCoord,
    /// Detail level currently rendered for this chunk.
    pub lod: LodLevel,
}

/// Marker component placed on `.glb` biome scatter props spawned by [`TerrainRenderPlugin`].
#[derive(Component, Debug, Clone)]
pub struct TerrainScatterProp {
    /// Chunk coordinate that owns this prop.
    pub chunk: ChunkCoord,
    /// Model identifier from `models.ron`.
    pub model_id: ContentId,
}

/// Marker component placed on child GPU grass batch entities belonging to a chunk.
#[derive(Component, Debug, Clone, Copy)]
pub struct TerrainGrassEntity {
    /// Chunk coordinate that owns this grass batch.
    pub chunk: ChunkCoord,
}

/// Runtime state resource driving active outdoor terrain chunk streaming and caching.
#[derive(Resource, Default)]
pub struct ActiveTerrainState {
    /// Currently active outdoor area identifier, if any.
    pub area_id: Option<ContentId>,
    /// Shared deterministic outdoor terrain sampler (`None` for indoor/WFC areas).
    pub sampler: Option<Arc<TerrainSampler>>,
    /// In-memory cache of generated chunk mesh geometry keyed by `(ChunkCoord, LodLevel)`.
    pub cache: ChunkCache,
    /// Streaming radius in chunks (`1` => `3x3` = 9 chunks, `2` => `5x5` = 25 chunks).
    pub stream_radius: i32,
    /// Map of currently spawned chunk coordinates to their root Bevy entity.
    pub active_chunks: HashMap<ChunkCoord, Entity>,
    /// Shared splatmap PBR material handle for the active outdoor area.
    pub chunk_material: Option<Handle<TerrainSplatMaterial>>,
    /// Shared grass blade mesh handle for the active outdoor area.
    pub grass_blade_mesh: Option<Handle<Mesh>>,
    /// Active grass configuration copied from the area definition.
    pub grass_config: GrassConfig,
    /// World-space XZ focus position used when no [`TerrainFocus`] entity is present.
    pub focus_position: Vec3,
}

impl ActiveTerrainState {
    /// Configures the terrain streaming state for an outdoor area.
    ///
    /// # Errors
    ///
    /// Returns [`TerrainError`] if the area's outdoor generator configuration is invalid.
    pub fn configure_outdoor(
        &mut self,
        area_id: ContentId,
        config: OutdoorGeneratorConfig,
        stream_radius_override: Option<u32>,
    ) -> Result<(), TerrainError> {
        let radius = stream_radius_override
            .unwrap_or(config.stream_radius_chunks)
            .clamp(1, 4);
        self.grass_config = config.grass.clone();
        self.sampler = Some(Arc::new(TerrainSampler::new(config)?));
        self.area_id = Some(area_id);
        self.stream_radius = radius as i32;
        self.cache.clear();
        self.active_chunks.clear();
        self.chunk_material = None;
        self.grass_blade_mesh = None;
        Ok(())
    }

    /// Clears the active outdoor terrain sampler and chunk cache (e.g., when entering a dungeon).
    pub fn clear(&mut self) {
        self.area_id = None;
        self.sampler = None;
        self.cache.clear();
        self.active_chunks.clear();
        self.chunk_material = None;
        self.grass_blade_mesh = None;
    }
}

/// Chooses a terrain chunk [`LodLevel`] based on Chebyshev chunk distance from the focus chunk.
///
/// # Examples
///
/// ```
/// use acrux_client::terrain_render::lod_for_chunk_distance;
/// use acrux_terrain::LodLevel;
///
/// assert_eq!(lod_for_chunk_distance(0), LodLevel::Lod0);
/// assert_eq!(lod_for_chunk_distance(1), LodLevel::Lod0);
/// assert_eq!(lod_for_chunk_distance(2), LodLevel::Lod1);
/// assert_eq!(lod_for_chunk_distance(3), LodLevel::Lod2);
/// ```
#[must_use]
pub const fn lod_for_chunk_distance(chebyshev_dist: i32) -> LodLevel {
    if chebyshev_dist <= 1 {
        LodLevel::Lod0
    } else if chebyshev_dist == 2 {
        LodLevel::Lod1
    } else {
        LodLevel::Lod2
    }
}

/// Converts a headless [`ChunkMeshData`] into a renderable Bevy [`Mesh`] with vertex splat weights.
#[must_use]
pub fn build_bevy_chunk_mesh(data: &ChunkMeshData) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, data.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, data.uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, data.splat_weights.clone());
    mesh.insert_indices(Indices::U32(data.indices.clone()));
    mesh
}

/// Builds an exact `avian3d` triangle-mesh [`Collider`] from a chunk's top-surface vertices.
#[must_use]
pub fn build_chunk_trimesh_collider(data: &ChunkMeshData) -> Option<Collider> {
    let grid = data.grid_size as usize;
    let surface_vert_count = grid.saturating_mul(grid);
    if grid < 2 || data.positions.len() < surface_vert_count {
        return None;
    }

    let vertices: Vec<Vec3> = data.positions[..surface_vert_count]
        .iter()
        .map(|p| Vec3::from_array(*p))
        .collect();

    let mut triangles = Vec::with_capacity((grid - 1) * (grid - 1) * 2);
    for gz in 0..(grid - 1) {
        for gx in 0..(grid - 1) {
            let tl = (gz * grid + gx) as u32;
            let tr = tl + 1;
            let bl = ((gz + 1) * grid + gx) as u32;
            let br = bl + 1;
            triangles.push([tl, bl, tr]);
            triangles.push([tr, bl, br]);
        }
    }

    Some(Collider::trimesh(vertices, triangles))
}

/// Builds an `avian3d` heightfield [`Collider`] from the chunk's regular height matrix.
#[must_use]
pub fn build_chunk_heightfield_collider(data: &ChunkMeshData) -> Collider {
    Collider::heightfield(
        data.collider_heights.clone(),
        Vec3::new(data.chunk_size_m, 1.0, data.chunk_size_m),
    )
}

/// Deterministically generates a [`GrassInstanceBatch`] of dense grass patches for one chunk.
///
/// Uses a jittered stratified grid scaled by `lod` (`Lod0 = 100%`, `Lod1 = 45%`, `Lod2 = 15%`)
/// so walkable meadows get an even, continuous carpet while roads, pads, water, and steep
/// slopes remain crisp and clear.
#[must_use]
pub fn build_chunk_grass_batch(
    sampler: &TerrainSampler,
    coord: ChunkCoord,
    grass: &GrassConfig,
    lod: LodLevel,
) -> GrassInstanceBatch {
    if !grass.enabled || grass.blades_per_chunk == 0 {
        return GrassInstanceBatch::default();
    }

    let lod_factor = match lod {
        LodLevel::Lod0 => 1.0_f32,
        LodLevel::Lod1 => 0.45_f32,
        LodLevel::Lod2 => 0.15_f32,
    };
    let target = ((grass.blades_per_chunk as f32) * lod_factor)
        .round()
        .max(1.0) as usize;

    let cfg = sampler.config();
    let chunk_size = cfg.chunk_size_m;
    let origin_x = coord.x as f32 * chunk_size;
    let origin_z = coord.z as f32 * chunk_size;

    let seed = cfg
        .seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((coord.x as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add((coord.z as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB))
        ^ 0x6772_6173_735F_7632;
    let mut rng = ChaCha8Rng::seed_from_u64(seed);

    let cells_per_axis = (target as f32).sqrt().ceil().max(1.0) as usize;
    let cell_size = chunk_size / cells_per_axis as f32;
    let mut instances = Vec::with_capacity(target);

    for cz in 0..cells_per_axis {
        for cx in 0..cells_per_axis {
            let wx = origin_x + (cx as f32 + rng.random_range(0.08_f32..0.92_f32)) * cell_size;
            let wz = origin_z + (cz as f32 + rng.random_range(0.08_f32..0.92_f32)) * cell_size;
            let sample = sampler.sample(wx, wz);
            if sample.height < grass.min_elevation
                || sample.height > grass.max_elevation
                || sample.slope_deg > grass.max_slope_deg
                || sample.road_mask > 0.15
                || is_excluded_from_scatter(wx, wz, sample.height, &cfg.stamps)
            {
                continue;
            }
            // Gently taper blade height near the cliff slope limit so the rock border reads cleanly.
            let slope_fade =
                1.0 - ((sample.slope_deg - (grass.max_slope_deg - 6.0)) / 6.0).clamp(0.0, 0.45);
            let scale = rng.random_range(0.78_f32..1.38_f32) * slope_fade;
            instances.push(GrassInstanceGpu::new(
                [wx, sample.height, wz],
                sample.normal,
                scale,
                rng.random_range(0.0_f32..std::f32::consts::TAU),
            ));
        }
    }

    GrassInstanceBatch::new(instances)
}

/// System streaming active terrain chunks (`3x3` / `5x5`) around [`TerrainFocus`],
/// attaching `avian3d` colliders, splatmap PBR materials, GPU grass batches, and `.glb` scatter props.
#[allow(clippy::too_many_arguments)]
pub fn stream_terrain_chunks(
    mut commands: Commands,
    mut terrain: ResMut<ActiveTerrainState>,
    focus_query: Query<&Transform, With<TerrainFocus>>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut splat_materials: Option<ResMut<Assets<TerrainSplatMaterial>>>,
    asset_server: Option<Res<AssetServer>>,
    model_db: Res<ModelDatabaseResource>,
    mut glb_cache: ResMut<GlbHandleCache>,
) {
    if let Some(focus_tf) = focus_query.iter().next() {
        terrain.focus_position = focus_tf.translation;
    }

    let Some(sampler) = terrain.sampler.clone() else {
        return;
    };

    let focus = terrain.focus_position;
    let center = sampler.chunk_coord_for_world(focus.x, focus.z);
    let radius = terrain.stream_radius.max(1);

    if terrain.chunk_material.is_none()
        && let Some(ref mut mats) = splat_materials
    {
        let material = build_terrain_splat_material(&sampler.config().biome_splat_layers);
        terrain.chunk_material = Some(mats.add(material));
    }
    if terrain.grass_blade_mesh.is_none()
        && terrain.grass_config.enabled
        && let Some(ref mut mesh_assets) = meshes
    {
        let patch = build_grass_patch_mesh(
            terrain.grass_config.blade_width,
            terrain.grass_config.blade_height,
            DEFAULT_GRASS_PATCH_RADIUS_M,
        );
        terrain.grass_blade_mesh = Some(mesh_assets.add(patch));
    }

    let mut desired = HashSet::new();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            desired.insert(ChunkCoord::new(center.x + dx, center.z + dz));
        }
    }

    let stale_coords: Vec<ChunkCoord> = terrain
        .active_chunks
        .keys()
        .copied()
        .filter(|coord| !desired.contains(coord))
        .collect();
    for coord in stale_coords {
        if let Some(entity) = terrain.active_chunks.remove(&coord) {
            commands.entity(entity).despawn();
        }
    }
    terrain.cache.evict_outside(center, radius + 1);

    let mut to_spawn: Vec<ChunkCoord> = desired
        .into_iter()
        .filter(|coord| !terrain.active_chunks.contains_key(coord))
        .collect();
    to_spawn.sort();

    let grass_cfg = terrain.grass_config.clone();
    let chunk_mat_handle = terrain.chunk_material.clone();
    let blade_mesh_handle = terrain.grass_blade_mesh.clone();

    for coord in to_spawn {
        let chebyshev = (coord.x - center.x).abs().max((coord.z - center.z).abs());
        let lod = lod_for_chunk_distance(chebyshev);
        let chunk_data = terrain.cache.get_or_generate(&sampler, coord, lod).clone();
        let origin = Vec3::from_array(chunk_data.world_origin);

        let mut chunk_cmd = commands.spawn((
            TerrainChunkEntity { coord, lod },
            Transform::from_translation(origin),
            Visibility::default(),
            RigidBody::Static,
        ));
        if let Some(collider) = build_chunk_trimesh_collider(&chunk_data) {
            chunk_cmd.insert(collider);
        }
        if let Some(ref mut mesh_assets) = meshes {
            chunk_cmd.insert(Mesh3d(mesh_assets.add(build_bevy_chunk_mesh(&chunk_data))));
        }
        if let Some(ref mat_handle) = chunk_mat_handle {
            chunk_cmd.insert(MeshMaterial3d(mat_handle.clone()));
        }
        let chunk_entity = chunk_cmd.id();

        if grass_cfg.enabled {
            let batch = build_chunk_grass_batch(&sampler, coord, &grass_cfg, lod);
            if !batch.instances.is_empty() {
                let mut grass_cmd = commands.spawn((
                    TerrainGrassEntity { chunk: coord },
                    batch,
                    Transform::IDENTITY,
                    Visibility::default(),
                    NotShadowCaster,
                    ChildOf(chunk_entity),
                ));
                if let Some(ref blade) = blade_mesh_handle {
                    grass_cmd.insert(Mesh3d(blade.clone()));
                }
            }
        }

        for inst in generate_chunk_scatter(&sampler, coord) {
            let Some(model_def) = model_db.0.get(&inst.model_id) else {
                continue;
            };
            let local_pos = Vec3::from_array(inst.position) - origin;
            let up = Vec3::from_array(inst.normal).normalize_or(Vec3::Y);
            let rotation =
                Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(inst.rotation_y);

            let mut prop_cmd = commands.spawn((
                TerrainScatterProp {
                    chunk: coord,
                    model_id: inst.model_id.clone(),
                },
                Transform {
                    translation: local_pos,
                    rotation,
                    scale: Vec3::splat(inst.scale),
                },
                Visibility::default(),
                RigidBody::Static,
                ChildOf(chunk_entity),
            ));
            if let Some(col) = collider_from_spec(&model_def.collider) {
                prop_cmd.insert(col);
            }
            if let Some(half_extents) = spec_half_extents(&model_def.collider) {
                prop_cmd.insert(Occluder { half_extents });
            }
            let prop_entity = prop_cmd.id();
            if let Some(ref server) = asset_server {
                let scene =
                    glb_cache.load_scene(server, &model_def.glb_path, model_def.scene_index);
                attach_glb_model(&mut commands, prop_entity, model_def, scene);
            }
        }

        terrain.active_chunks.insert(coord, chunk_entity);
    }
}

/// Composite Bevy `0.20` plugin registering outdoor terrain streaming, WGSL splatmap material,
/// GPU-instanced wind grass, and day/night sky rendering.
///
/// Safe under headless [`MinimalPlugins`] tests.
pub struct TerrainRenderPlugin;

impl Plugin for TerrainRenderPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<TerrainMaterialPlugin>() {
            app.add_plugins(TerrainMaterialPlugin);
        }
        if !app.is_plugin_added::<GrassInstancingPlugin>() {
            app.add_plugins(GrassInstancingPlugin);
        }
        if !app.is_plugin_added::<SkyPlugin>() {
            app.add_plugins(SkyPlugin);
        }
        app.init_resource::<ActiveTerrainState>();
        app.init_resource::<GrassWindSettings>();
        app.add_systems(Update, stream_terrain_chunks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::{TerrainNoiseConfig, TerrainStamp};

    fn test_outdoor_config() -> OutdoorGeneratorConfig {
        OutdoorGeneratorConfig {
            seed: 42,
            chunk_size_m: 32.0,
            vertex_resolution: 9,
            stream_radius_chunks: 1,
            noise: TerrainNoiseConfig::default(),
            biome_splat_layers: Vec::new(),
            scatter_tables: Vec::new(),
            stamps: vec![TerrainStamp::FlattenCircle {
                center: [0.0, 0.0],
                radius: 6.0,
                falloff: 2.0,
                target_elevation: 3.0,
            }],
            grass: GrassConfig {
                blades_per_chunk: 64,
                ..GrassConfig::default()
            },
            sky: Default::default(),
        }
    }

    #[test]
    fn test_build_bevy_chunk_mesh_and_colliders() {
        let Ok(sampler) = TerrainSampler::new(test_outdoor_config()) else {
            panic!("valid outdoor config");
        };
        let chunk = sampler.generate_chunk_mesh(ChunkCoord::new(0, 0), LodLevel::Lod0);
        let mesh = build_bevy_chunk_mesh(&chunk);
        assert!(mesh.attribute(Mesh::ATTRIBUTE_POSITION).is_some());
        assert!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
        assert!(build_chunk_trimesh_collider(&chunk).is_some());
        let _hf = build_chunk_heightfield_collider(&chunk);
    }

    #[test]
    fn test_stream_terrain_chunks_3x3_and_5x5_headless() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<ModelDatabaseResource>();
        app.init_resource::<GlbHandleCache>();
        app.add_plugins(TerrainRenderPlugin);

        let Ok(area_id) = ContentId::new("test_outdoor") else {
            panic!("valid area id");
        };
        let configure_res = app
            .world_mut()
            .resource_mut::<ActiveTerrainState>()
            .configure_outdoor(area_id, test_outdoor_config(), Some(1));
        assert!(configure_res.is_ok());

        app.update();
        let count_3x3 = app
            .world_mut()
            .query::<(&TerrainChunkEntity, &Collider)>()
            .iter(app.world())
            .count();
        assert_eq!(count_3x3, 9);

        app.world_mut()
            .resource_mut::<ActiveTerrainState>()
            .stream_radius = 2;
        app.update();
        let count_5x5 = app
            .world_mut()
            .query::<(&TerrainChunkEntity, &Collider)>()
            .iter(app.world())
            .count();
        assert_eq!(count_5x5, 25);
    }
}
