// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Skirted multi-LOD terrain chunk mesh generation, splat weighting helpers,
//! and deterministic chunk caching.

use crate::heightmap::{ChunkCoord, LodLevel, TerrainSample, TerrainSampler};
use crate::stamps;
use acrux_domain::areas::BiomeSplatLayer;
use std::collections::BTreeMap;

/// Generated geometry and heightfield collider data for one terrain chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkMeshData {
    /// Integer chunk grid coordinate.
    pub coord: ChunkCoord,
    /// Level of detail used to build this mesh.
    pub lod: LodLevel,
    /// Edge length of the chunk in meters.
    pub chunk_size_m: f32,
    /// Number of surface vertices along each axis (`grid_size x grid_size` surface grid).
    pub grid_size: u32,
    /// Vertex positions (chunk-local `x, z` in `[0, chunk_size_m]`, world `y`), including skirts.
    pub positions: Vec<[f32; 3]>,
    /// Unit vertex normals aligned with `positions`.
    pub normals: Vec<[f32; 3]>,
    /// Normalized `[0, 1]` chunk UV coordinates aligned with `positions`.
    pub uvs: Vec<[f32; 2]>,
    /// Normalized 4-channel biome splat weights aligned with `positions`.
    pub splat_weights: Vec<[f32; 4]>,
    /// Triangle index buffer (CCW upward surface triangles + outward perimeter skirt triangles).
    pub indices: Vec<u32>,
    /// Regular `grid_size x grid_size` height matrix (`[iz][ix]`, no skirts) for heightfield colliders.
    pub collider_heights: Vec<Vec<f32>>,
    /// World-space origin `[x, 0.0, z]` corresponding to chunk-local `(0, 0, 0)`.
    pub world_origin: [f32; 3],
}

/// Deterministic cache of generated [`ChunkMeshData`] keyed by `(ChunkCoord, LodLevel)`.
#[derive(Debug, Default)]
pub struct ChunkCache {
    entries: BTreeMap<(ChunkCoord, LodLevel), ChunkMeshData>,
}

impl ChunkCache {
    /// Creates an empty [`ChunkCache`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Returns a cached chunk mesh or generates and stores it on cache miss.
    pub fn get_or_generate(
        &mut self,
        sampler: &TerrainSampler,
        coord: ChunkCoord,
        lod: LodLevel,
    ) -> &ChunkMeshData {
        self.entries
            .entry((coord, lod))
            .or_insert_with(|| sampler.generate_chunk_mesh(coord, lod))
    }

    /// Evicts all cached chunks outside Chebyshev `radius` of `center`.
    pub fn evict_outside(&mut self, center: ChunkCoord, radius: i32) {
        if radius < 0 {
            self.entries.clear();
            return;
        }
        let max_dist = radius as u32;
        self.entries
            .retain(|(coord, _), _| coord.chebyshev_distance(center) <= max_dist);
    }

    /// Returns the number of cached chunk meshes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no chunk meshes are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Removes all cached chunk meshes.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Computes normalized 4-channel RGBA biome splat weights for `sample`.
pub(crate) fn compute_splat_weights_impl(
    layers: &[BiomeSplatLayer],
    sample: &TerrainSample,
) -> [f32; 4] {
    let mut weights = [0.0_f32; 4];

    if layers.is_empty() {
        let rock = stamps::smoothstep(24.0, 46.0, sample.slope_deg);
        let snow = stamps::smoothstep(12.0, 20.0, sample.height) * (1.0 - rock * 0.5);
        let dirt = (1.0 - sample.moisture) * 0.45 * (1.0 - rock);
        let grass = (1.0 - rock - snow - dirt).max(0.05);
        weights = [grass, rock, dirt, snow];
    } else {
        for (idx, layer) in layers.iter().take(4).enumerate() {
            weights[idx] = score_splat_layer(layer, sample);
        }
    }

    normalize_splat(&mut weights);

    if sample.road_mask > 0.0 {
        let rm = sample.road_mask.clamp(0.0, 1.0);
        let road_channel = select_road_channel(layers);
        for w in &mut weights {
            *w *= 1.0 - rm;
        }
        weights[road_channel] += rm;
        normalize_splat(&mut weights);
    }

    weights
}

/// Scores how well `sample` matches a [`BiomeSplatLayer`]'s elevation, slope, and moisture rules.
fn score_splat_layer(layer: &BiomeSplatLayer, sample: &TerrainSample) -> f32 {
    let elev_excess = if sample.height < layer.min_elevation {
        layer.min_elevation - sample.height
    } else if sample.height > layer.max_elevation {
        sample.height - layer.max_elevation
    } else {
        0.0
    };
    let elev_score = (-elev_excess * 1.4).exp();

    let slope_score = if is_cliff_layer(layer) {
        0.02 + 0.98 * stamps::smoothstep(28.0, 42.0, sample.slope_deg)
    } else if sample.slope_deg <= layer.max_slope_deg {
        1.0
    } else {
        (1.0 - (sample.slope_deg - layer.max_slope_deg) / 8.0).clamp(0.0, 1.0)
    };

    let moist_excess = if sample.moisture < layer.min_moisture {
        layer.min_moisture - sample.moisture
    } else if sample.moisture > layer.max_moisture {
        sample.moisture - layer.max_moisture
    } else {
        0.0
    };
    let moist_score = (1.0 - moist_excess * 4.5).clamp(0.0, 1.0);

    let raw = elev_score * slope_score * moist_score;
    raw * raw
}

/// Returns `true` when `layer` represents steep cliff/rock terrain.
fn is_cliff_layer(layer: &BiomeSplatLayer) -> bool {
    let id = layer.id.as_str();
    id.contains("rock") || id.contains("cliff") || id.contains("stone")
}

/// Selects the splat channel index (`0..4`) boosted by road splines.
fn select_road_channel(layers: &[BiomeSplatLayer]) -> usize {
    for (idx, layer) in layers.iter().take(4).enumerate() {
        let id = layer.id.as_str();
        if id.contains("road") || id.contains("dirt") || id.contains("path") {
            return idx;
        }
    }
    2
}

/// Normalizes a 4-channel splat vector so non-negative entries sum to `1.0`.
fn normalize_splat(weights: &mut [f32; 4]) {
    let mut sum = 0.0_f32;
    for w in weights.iter_mut() {
        *w = w.max(0.0);
        sum += *w;
    }
    if sum > f32::EPSILON {
        let inv = 1.0 / sum;
        for w in weights.iter_mut() {
            *w *= inv;
        }
    } else {
        *weights = [1.0, 0.0, 0.0, 0.0];
    }
}

/// Builds a skirted [`ChunkMeshData`] for `coord` at `lod` using `sampler`.
pub(crate) fn build_chunk_mesh(
    sampler: &TerrainSampler,
    coord: ChunkCoord,
    lod: LodLevel,
) -> ChunkMeshData {
    let config = sampler.config();
    let chunk_size = config.chunk_size_m;
    let intervals = ((config.vertex_resolution - 1) / lod.stride()).max(1);
    let grid_size = intervals + 1;
    let g = grid_size as usize;
    let step = chunk_size / intervals as f32;
    let world_origin = [
        coord.x as f32 * chunk_size,
        0.0,
        coord.z as f32 * chunk_size,
    ];

    let total_verts = g * g + 4 * g;
    let total_indices = ((g - 1) * (g - 1) + 4 * (g - 1)) * 6;

    let mut positions = Vec::with_capacity(total_verts);
    let mut normals = Vec::with_capacity(total_verts);
    let mut uvs = Vec::with_capacity(total_verts);
    let mut splat_weights = Vec::with_capacity(total_verts);
    let mut collider_heights = vec![vec![0.0_f32; g]; g];

    for (iz, row) in collider_heights.iter_mut().enumerate() {
        let local_z = iz as f32 * step;
        let wz = world_origin[2] + local_z;
        for (ix, cell_height) in row.iter_mut().enumerate() {
            let local_x = ix as f32 * step;
            let wx = world_origin[0] + local_x;
            let sample = sampler.sample(wx, wz);

            positions.push([local_x, sample.height, local_z]);
            normals.push(sample.normal);
            uvs.push([local_x / chunk_size, local_z / chunk_size]);
            splat_weights.push(sampler.compute_splat_weights(&sample));
            *cell_height = sample.height;
        }
    }

    let mut indices = Vec::with_capacity(total_indices);
    for iz in 0..(g - 1) {
        for ix in 0..(g - 1) {
            let v00 = (iz * g + ix) as u32;
            let v10 = (iz * g + ix + 1) as u32;
            let v01 = ((iz + 1) * g + ix) as u32;
            let v11 = ((iz + 1) * g + ix + 1) as u32;
            indices.extend_from_slice(&[v00, v01, v10, v10, v01, v11]);
        }
    }

    let skirt_depth = lod.skirt_depth_m();
    let north: Vec<usize> = (0..g).collect();
    let south: Vec<usize> = (0..g).map(|ix| (g - 1) * g + ix).collect();
    let west: Vec<usize> = (0..g).map(|iz| iz * g).collect();
    let east: Vec<usize> = (0..g).map(|iz| iz * g + (g - 1)).collect();

    for (edge, flip) in [
        (&north, true),
        (&south, false),
        (&west, false),
        (&east, true),
    ] {
        append_skirt_edge(
            edge,
            skirt_depth,
            flip,
            &mut positions,
            &mut normals,
            &mut uvs,
            &mut splat_weights,
            &mut indices,
        );
    }

    ChunkMeshData {
        coord,
        lod,
        chunk_size_m: chunk_size,
        grid_size,
        positions,
        normals,
        uvs,
        splat_weights,
        indices,
        collider_heights,
        world_origin,
    }
}

/// Appends downward skirt vertices and outward-facing triangles along one chunk edge.
#[allow(clippy::too_many_arguments)]
fn append_skirt_edge(
    top_indices: &[usize],
    skirt_depth: f32,
    flip_winding: bool,
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    uvs: &mut Vec<[f32; 2]>,
    splat_weights: &mut Vec<[f32; 4]>,
    indices: &mut Vec<u32>,
) {
    let skirt_start = positions.len() as u32;
    for &top_idx in top_indices {
        let p = positions[top_idx];
        positions.push([p[0], p[1] - skirt_depth, p[2]]);
        normals.push(normals[top_idx]);
        uvs.push(uvs[top_idx]);
        splat_weights.push(splat_weights[top_idx]);
    }

    for i in 0..top_indices.len().saturating_sub(1) {
        let t0 = top_indices[i] as u32;
        let t1 = top_indices[i + 1] as u32;
        let s0 = skirt_start + i as u32;
        let s1 = skirt_start + (i + 1) as u32;
        if flip_winding {
            indices.extend_from_slice(&[t0, t1, s0, t1, s1, s0]);
        } else {
            indices.extend_from_slice(&[t0, s0, t1, t1, s0, s1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::{
        BuildingConfig, GrassConfig, OutdoorGeneratorConfig, SkyConfig, TerrainNoiseConfig,
        TerrainStamp, TreeConfig, WindConfig,
    };

    fn test_sampler() -> TerrainSampler {
        let cfg = OutdoorGeneratorConfig {
            seed: 77,
            chunk_size_m: 32.0,
            vertex_resolution: 17,
            stream_radius_chunks: 1,
            noise: TerrainNoiseConfig::default(),
            biome_splat_layers: Vec::new(),
            scatter_tables: Vec::new(),
            stamps: vec![TerrainStamp::RoadSpline {
                control_points: vec![[4.0, 2.0, 0.0], [4.0, 2.0, 32.0]],
                width: 4.0,
                shoulder_width: 1.5,
                conform_terrain: false,
            }],
            wind: WindConfig::default(),
            grass: GrassConfig::default(),
            trees: TreeConfig::default(),
            buildings: BuildingConfig::default(),
            sky: SkyConfig::default(),
        };
        let Ok(sampler) = TerrainSampler::new(cfg) else {
            panic!("valid config");
        };
        sampler
    }

    #[test]
    fn test_chunk_mesh_lods_winding_and_skirts() {
        let sampler = test_sampler();
        for (lod, expected_grid) in [
            (LodLevel::Lod0, 17_u32),
            (LodLevel::Lod1, 9),
            (LodLevel::Lod2, 5),
        ] {
            let mesh = sampler.generate_chunk_mesh(ChunkCoord::new(0, 0), lod);
            assert_eq!(mesh.grid_size, expected_grid);
            let g = expected_grid as usize;
            assert_eq!(mesh.positions.len(), g * g + 4 * g);
            assert_eq!(mesh.normals.len(), mesh.positions.len());
            assert_eq!(mesh.uvs.len(), mesh.positions.len());
            assert_eq!(mesh.splat_weights.len(), mesh.positions.len());
            assert_eq!(mesh.collider_heights.len(), g);
            assert!(mesh.collider_heights.iter().all(|row| row.len() == g));
            assert!(
                mesh.indices
                    .iter()
                    .all(|&i| (i as usize) < mesh.positions.len())
            );
            assert_eq!(mesh.indices.len() % 3, 0);

            let surface_tri_count = (g - 1) * (g - 1) * 2;
            for tri in mesh.indices[..(surface_tri_count * 3)].as_chunks::<3>().0 {
                let p0 = mesh.positions[tri[0] as usize];
                let p1 = mesh.positions[tri[1] as usize];
                let p2 = mesh.positions[tri[2] as usize];
                let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                let ny = e1[2] * e2[0] - e1[0] * e2[2];
                assert!(ny > 0.0, "surface triangle must be CCW upward");
            }
        }
    }

    #[test]
    fn test_chunk_cache_generation_and_eviction() {
        let sampler = test_sampler();
        let mut cache = ChunkCache::new();
        assert!(cache.is_empty());
        for cx in -2..=2 {
            for cz in -2..=2 {
                let _mesh =
                    cache.get_or_generate(&sampler, ChunkCoord::new(cx, cz), LodLevel::Lod0);
            }
        }
        assert_eq!(cache.len(), 25);
        cache.evict_outside(ChunkCoord::new(0, 0), 1);
        assert_eq!(cache.len(), 9);
        cache.evict_outside(ChunkCoord::new(0, 0), -1);
        assert!(cache.is_empty());
    }

    #[test]
    fn test_compute_splat_weights_separates_meadow_road_cliff_and_shore() {
        use acrux_domain::types::ContentId;
        let layer = |slug: &str,
                     min_e: f32,
                     max_e: f32,
                     max_slope: f32,
                     min_m: f32,
                     max_m: f32|
         -> BiomeSplatLayer {
            let Ok(id) = ContentId::new(slug) else {
                panic!("valid layer id");
            };
            BiomeSplatLayer {
                id,
                name: slug.to_string(),
                albedo_color: [0.5, 0.5, 0.5, 1.0],
                roughness: 0.85,
                uv_scale: 0.3,
                min_elevation: min_e,
                max_elevation: max_e,
                max_slope_deg: max_slope,
                min_moisture: min_m,
                max_moisture: max_m,
                albedo_texture: None,
                normal_texture: None,
            }
        };
        let layers = vec![
            layer("grass", 0.8, 18.0, 34.0, 0.30, 1.0),
            layer("dirt", 0.2, 22.0, 38.0, 0.0, 0.32),
            layer("rock", -5.0, 60.0, 90.0, 0.0, 1.0),
            layer("sand", -6.0, 0.9, 25.0, 0.0, 1.0),
        ];

        // (height, moisture, slope_deg, road_mask, expected_dominant_channel)
        let cases = [
            (2.5, 0.55, 4.0, 0.0, 0usize),
            (2.5, 0.55, 4.0, 1.0, 1usize),
            (6.0, 0.55, 44.0, 0.0, 2usize),
            (0.1, 0.55, 5.0, 0.0, 3usize),
        ];
        for (height, moisture, slope_deg, road_mask, expected_idx) in cases {
            let sample = TerrainSample {
                height,
                moisture,
                temperature: 0.5,
                normal: [0.0, 1.0, 0.0],
                slope_deg,
                road_mask,
            };
            let w = compute_splat_weights_impl(&layers, &sample);
            assert!(
                w[expected_idx] > 0.80,
                "expected channel {expected_idx} to dominate, got {w:?}"
            );
        }
    }
}
