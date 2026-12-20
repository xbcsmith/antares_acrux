// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Deterministic Poisson-disc (Bridson) biome prop scatter generation per terrain chunk.

use crate::heightmap::{ChunkCoord, TerrainSampler};
use crate::stamps;
use acrux_domain::areas::ScatterRule;
use acrux_domain::types::ContentId;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::f32::consts::{SQRT_2, TAU};

/// Number of candidate attempts per active point in Bridson's Poisson-disc algorithm.
const BRIDSON_ATTEMPTS_K: usize = 30;

/// A single deterministically placed `.glb` scatter prop instance on terrain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScatterInstance {
    /// Model identifier from `models.ron` to spawn.
    pub model_id: ContentId,
    /// World-space placement position `[x, y, z]` in meters.
    pub position: [f32; 3],
    /// Rotation around `+Y` in radians.
    pub rotation_y: f32,
    /// Surface alignment up-vector `[nx, ny, nz]` (`[0, 1, 0]` when not aligned to normal).
    pub normal: [f32; 3],
    /// Uniform scale factor.
    pub scale: f32,
    /// Deterministic per-instance seed for procedural variant selection and jitter.
    pub variant_seed: u64,
}

/// Generates deterministic biome prop placements inside terrain chunk `coord`
/// using Bridson's Poisson-disc sampling for every [`ScatterRule`] in the
/// sampler's configuration.
///
/// Each rule uses an independent `ChaCha8Rng` seeded deterministically from
/// `(config.seed, coord.x, coord.z, rule.seed_salt, rule_index)` so chunk
/// scatter is completely reproducible regardless of streaming order.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::{
///     BuildingConfig, GrassConfig, OutdoorGeneratorConfig, ScatterRule, ScatterVariant,
///     SkyConfig, TerrainNoiseConfig, TreeConfig, WindConfig,
/// };
/// use acrux_domain::types::ContentId;
/// use acrux_terrain::heightmap::{ChunkCoord, TerrainSampler};
/// use acrux_terrain::scatter::generate_chunk_scatter;
///
/// let Ok(rule_id) = ContentId::new("pine_trees") else { panic!("valid id"); };
/// let Ok(model_id) = ContentId::new("pine_01") else { panic!("valid id"); };
/// let cfg = OutdoorGeneratorConfig {
///     seed: 123,
///     chunk_size_m: 32.0,
///     vertex_resolution: 17,
///     stream_radius_chunks: 1,
///     noise: TerrainNoiseConfig::default(),
///     biome_splat_layers: Vec::new(),
///     scatter_tables: vec![ScatterRule {
///         id: rule_id,
///         variants: vec![ScatterVariant { model_id, weight: 1.0 }],
///         min_spacing_m: 6.0,
///         density: 1.0,
///         scale_range: (0.8, 1.2),
///         slope_range_deg: (0.0, 45.0),
///         elevation_range: (-50.0, 50.0),
///         moisture_range: (0.0, 1.0),
///         align_to_normal: false,
///         random_yaw: true,
///         seed_salt: 1,
///     }],
///     stamps: Vec::new(),
///     wind: WindConfig::default(),
///     grass: GrassConfig::default(),
///     trees: TreeConfig::default(),
///     buildings: BuildingConfig::default(),
///     sky: SkyConfig::default(),
/// };
/// let Ok(sampler) = TerrainSampler::new(cfg) else { panic!("valid config"); };
/// let a = generate_chunk_scatter(&sampler, ChunkCoord::new(0, 0));
/// let b = generate_chunk_scatter(&sampler, ChunkCoord::new(0, 0));
/// assert_eq!(a, b);
/// assert!(!a.is_empty());
/// ```
#[must_use]
pub fn generate_chunk_scatter(sampler: &TerrainSampler, coord: ChunkCoord) -> Vec<ScatterInstance> {
    let config = sampler.config();
    let chunk_size = config.chunk_size_m;
    let origin_x = coord.x as f32 * chunk_size;
    let origin_z = coord.z as f32 * chunk_size;

    let mut instances = Vec::new();

    for (rule_index, rule) in config.scatter_tables.iter().enumerate() {
        if !rule.min_spacing_m.is_finite()
            || rule.min_spacing_m <= 0.0
            || !rule.density.is_finite()
            || rule.density <= 0.0
        {
            continue;
        }
        let total_weight: f32 = rule
            .variants
            .iter()
            .filter(|v| v.weight.is_finite() && v.weight > 0.0)
            .map(|v| v.weight)
            .sum();
        if !total_weight.is_finite() || total_weight <= 0.0 {
            continue;
        }

        let seed_bytes = derive_scatter_seed(
            config.seed,
            coord.x,
            coord.z,
            rule.seed_salt,
            rule_index as u64,
        );
        let mut rng = ChaCha8Rng::from_seed(seed_bytes);

        let points = bridson_poisson_disc_2d(chunk_size, rule.min_spacing_m, &mut rng);

        for [local_x, local_z] in points {
            if rule.density < 1.0 && rng.random::<f32>() > rule.density {
                continue;
            }

            let wx = origin_x + local_x;
            let wz = origin_z + local_z;
            let sample = sampler.sample(wx, wz);

            if !matches_rule_filters(rule, sample.height, sample.slope_deg, sample.moisture) {
                continue;
            }
            if stamps::is_excluded_from_scatter(wx, wz, sample.height, &config.stamps)
                || stamps::site_excludes_scatter(wx, wz, sampler.building_sites(), 1.5)
            {
                continue;
            }

            let mut roll = rng.random::<f32>() * total_weight;
            let mut selected_model = None;
            for variant in &rule.variants {
                if !variant.weight.is_finite() || variant.weight <= 0.0 {
                    continue;
                }
                roll -= variant.weight;
                selected_model = Some(&variant.model_id);
                if roll <= 0.0 {
                    break;
                }
            }
            let Some(model_id) = selected_model else {
                continue;
            };
            let variant_seed = rng.random::<u64>();

            let rotation_y = if rule.random_yaw {
                rng.random::<f32>() * TAU
            } else {
                0.0
            };

            let (s_min, s_max) = if rule.scale_range.0 <= rule.scale_range.1 {
                rule.scale_range
            } else {
                (rule.scale_range.1, rule.scale_range.0)
            };
            let scale = if (s_max - s_min).abs() <= f32::EPSILON {
                s_min
            } else {
                s_min + rng.random::<f32>() * (s_max - s_min)
            };

            let normal = if rule.align_to_normal {
                sample.normal
            } else {
                [0.0, 1.0, 0.0]
            };

            instances.push(ScatterInstance {
                model_id: model_id.clone(),
                position: [wx, sample.height, wz],
                rotation_y,
                normal,
                scale,
                variant_seed,
            });
        }
    }

    instances
}

/// Checks whether a candidate terrain sample satisfies elevation, slope, and moisture bounds.
#[inline]
fn matches_rule_filters(rule: &ScatterRule, height: f32, slope_deg: f32, moisture: f32) -> bool {
    height >= rule.elevation_range.0
        && height <= rule.elevation_range.1
        && slope_deg >= rule.slope_range_deg.0
        && slope_deg <= rule.slope_range_deg.1
        && moisture >= rule.moisture_range.0
        && moisture <= rule.moisture_range.1
}

/// Runs Bridson's fast Poisson-disc sampling over `[0, domain_size) x [0, domain_size)`.
///
/// Guarantees every pair of returned points is separated by at least `min_dist`.
fn bridson_poisson_disc_2d(domain_size: f32, min_dist: f32, rng: &mut ChaCha8Rng) -> Vec<[f32; 2]> {
    let cell_size = min_dist / SQRT_2;
    let grid_dim = ((domain_size / cell_size).ceil() as usize).max(1);
    let mut grid: Vec<Option<usize>> = vec![None; grid_dim * grid_dim];

    let mut samples: Vec<[f32; 2]> = Vec::new();
    let mut active: Vec<usize> = Vec::new();

    let first = [
        rng.random::<f32>() * domain_size,
        rng.random::<f32>() * domain_size,
    ];
    let first_idx = 0;
    samples.push(first);
    active.push(first_idx);
    let gx = ((first[0] / cell_size) as usize).min(grid_dim - 1);
    let gz = ((first[1] / cell_size) as usize).min(grid_dim - 1);
    grid[gz * grid_dim + gx] = Some(first_idx);

    let min_dist_sq = min_dist * min_dist;

    while !active.is_empty() {
        let active_slot = rng.random_range(0..active.len());
        let base_idx = active[active_slot];
        let base = samples[base_idx];

        let mut found = false;
        for _ in 0..BRIDSON_ATTEMPTS_K {
            let angle = rng.random::<f32>() * TAU;
            // Uniform area distribution in annulus [min_dist, 2 * min_dist].
            let radius = (rng.random::<f32>() * 3.0 + 1.0).sqrt() * min_dist;
            let cx = base[0] + radius * angle.cos();
            let cz = base[1] + radius * angle.sin();

            if cx < 0.0 || cx >= domain_size || cz < 0.0 || cz >= domain_size {
                continue;
            }

            let cgx = ((cx / cell_size) as usize).min(grid_dim - 1);
            let cgz = ((cz / cell_size) as usize).min(grid_dim - 1);

            if is_far_enough(cx, cz, cgx, cgz, grid_dim, min_dist_sq, &grid, &samples) {
                let new_idx = samples.len();
                samples.push([cx, cz]);
                active.push(new_idx);
                grid[cgz * grid_dim + cgx] = Some(new_idx);
                found = true;
                break;
            }
        }

        if !found {
            active.swap_remove(active_slot);
        }
    }

    samples
}

/// Checks the 5x5 neighborhood around `(cgx, cgz)` in the Bridson acceleration grid.
#[allow(clippy::too_many_arguments)]
fn is_far_enough(
    cx: f32,
    cz: f32,
    cgx: usize,
    cgz: usize,
    grid_dim: usize,
    min_dist_sq: f32,
    grid: &[Option<usize>],
    samples: &[[f32; 2]],
) -> bool {
    let x_start = cgx.saturating_sub(2);
    let x_end = (cgx + 2).min(grid_dim - 1);
    let z_start = cgz.saturating_sub(2);
    let z_end = (cgz + 2).min(grid_dim - 1);

    for nz in z_start..=z_end {
        let row_offset = nz * grid_dim;
        for nx in x_start..=x_end {
            if let Some(existing_idx) = grid[row_offset + nx] {
                let p = samples[existing_idx];
                let dx = cx - p[0];
                let dz = cz - p[1];
                if dx * dx + dz * dz < min_dist_sq {
                    return false;
                }
            }
        }
    }
    true
}

/// Mixes world seed, chunk coordinates, rule salt, and rule index into a 256-bit ChaCha seed.
fn derive_scatter_seed(
    world_seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    rule_salt: u64,
    rule_index: u64,
) -> [u8; 32] {
    let coords = ((chunk_x as u32 as u64) << 32) | (chunk_z as u32 as u64);
    let mut state = world_seed
        ^ coords.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ rule_salt.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ rule_index.wrapping_mul(0x94D0_49BB_1331_11EB);

    let mut out = [0_u8; 32];
    for chunk in out.as_chunks_mut::<8>().0 {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        chunk.copy_from_slice(&z.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::{
        BuildingConfig, GrassConfig, OutdoorGeneratorConfig, ScatterVariant, SkyConfig,
        TerrainNoiseConfig, TerrainStamp, TreeConfig, WindConfig,
    };

    fn make_rule(id: &str, model: &str, spacing: f32) -> ScatterRule {
        let Ok(rule_id) = ContentId::new(id) else {
            panic!("valid rule id");
        };
        let Ok(model_id) = ContentId::new(model) else {
            panic!("valid model id");
        };
        ScatterRule {
            id: rule_id,
            variants: vec![ScatterVariant {
                model_id,
                weight: 1.0,
            }],
            min_spacing_m: spacing,
            density: 1.0,
            scale_range: (0.85, 1.15),
            slope_range_deg: (0.0, 90.0),
            elevation_range: (-100.0, 100.0),
            moisture_range: (0.0, 1.0),
            align_to_normal: true,
            random_yaw: true,
            seed_salt: 42,
        }
    }

    fn make_config(
        seed: u64,
        rules: Vec<ScatterRule>,
        stamps: Vec<TerrainStamp>,
    ) -> OutdoorGeneratorConfig {
        OutdoorGeneratorConfig {
            seed,
            chunk_size_m: 32.0,
            vertex_resolution: 17,
            stream_radius_chunks: 1,
            noise: TerrainNoiseConfig::default(),
            biome_splat_layers: Vec::new(),
            scatter_tables: rules,
            stamps,
            wind: WindConfig::default(),
            grass: GrassConfig::default(),
            trees: TreeConfig::default(),
            buildings: BuildingConfig::default(),
            sky: SkyConfig::default(),
        }
    }

    #[test]
    fn test_scatter_poisson_min_spacing_and_determinism() {
        let min_spacing = 4.5;
        let cfg = make_config(
            1337,
            vec![make_rule("oak", "oak_tree", min_spacing)],
            Vec::new(),
        );
        let Ok(sampler) = TerrainSampler::new(cfg) else {
            panic!("valid config");
        };

        let run_a = generate_chunk_scatter(&sampler, ChunkCoord::new(1, -2));
        let run_b = generate_chunk_scatter(&sampler, ChunkCoord::new(1, -2));
        assert_eq!(run_a, run_b);
        assert!(run_a.len() >= 10);

        for i in 0..run_a.len() {
            for j in (i + 1)..run_a.len() {
                let dx = run_a[i].position[0] - run_a[j].position[0];
                let dz = run_a[i].position[2] - run_a[j].position[2];
                let dist = dx.hypot(dz);
                assert!(
                    dist >= min_spacing - 1e-4,
                    "spacing violation: {dist} < {min_spacing}"
                );
            }
        }
    }

    #[test]
    fn test_scatter_respects_stamp_exclusion_zones() {
        let stamps = vec![
            TerrainStamp::FlattenCircle {
                center: [16.0, 16.0],
                radius: 8.0,
                falloff: 2.0,
                target_elevation: 3.0,
            },
            TerrainStamp::RoadSpline {
                control_points: vec![[0.0, 3.0, 4.0], [32.0, 3.0, 4.0]],
                width: 4.0,
                shoulder_width: 1.5,
                conform_terrain: false,
            },
        ];
        let cfg = make_config(
            555,
            vec![make_rule("bush", "shrub_01", 2.5)],
            stamps.clone(),
        );
        let Ok(sampler) = TerrainSampler::new(cfg) else {
            panic!("valid config");
        };
        let instances = generate_chunk_scatter(&sampler, ChunkCoord::new(0, 0));
        assert!(!instances.is_empty());

        for inst in &instances {
            let [x, y, z] = inst.position;
            assert!(!stamps::is_excluded_from_scatter(x, z, y, &stamps));
            assert!((x - 16.0).hypot(z - 16.0) > 8.0);
            assert!((z - 4.0).abs() > 3.5);
        }
    }

    #[test]
    fn test_generate_chunk_scatter_weighted_variants_deterministic() {
        let Ok(rule_id) = ContentId::new("mixed_trees") else {
            panic!("valid rule id");
        };
        let Ok(id_a) = ContentId::new("oak_a") else {
            panic!("valid model id");
        };
        let Ok(id_b) = ContentId::new("pine_b") else {
            panic!("valid model id");
        };
        let Ok(id_zero) = ContentId::new("zero_w") else {
            panic!("valid model id");
        };
        let Ok(id_neg) = ContentId::new("neg_w") else {
            panic!("valid model id");
        };
        let Ok(skip_rule_id) = ContentId::new("skipped_rule") else {
            panic!("valid rule id");
        };

        let weighted_rule = ScatterRule {
            id: rule_id,
            variants: vec![
                ScatterVariant {
                    model_id: id_a.clone(),
                    weight: 3.0,
                },
                ScatterVariant {
                    model_id: id_b.clone(),
                    weight: 1.0,
                },
                ScatterVariant {
                    model_id: id_zero.clone(),
                    weight: 0.0,
                },
                ScatterVariant {
                    model_id: id_neg.clone(),
                    weight: -2.0,
                },
            ],
            min_spacing_m: 1.8,
            density: 1.0,
            scale_range: (0.9, 1.1),
            slope_range_deg: (0.0, 90.0),
            elevation_range: (-100.0, 100.0),
            moisture_range: (0.0, 1.0),
            align_to_normal: false,
            random_yaw: true,
            seed_salt: 99,
        };
        let skipped_rule = ScatterRule {
            id: skip_rule_id,
            variants: vec![
                ScatterVariant {
                    model_id: id_zero.clone(),
                    weight: 0.0,
                },
                ScatterVariant {
                    model_id: id_neg.clone(),
                    weight: f32::NAN,
                },
            ],
            ..weighted_rule.clone()
        };

        let cfg = make_config(2026, vec![weighted_rule, skipped_rule], Vec::new());
        let Ok(sampler) = TerrainSampler::new(cfg) else {
            panic!("valid config");
        };

        let run_a = generate_chunk_scatter(&sampler, ChunkCoord::new(0, 0));
        let run_b = generate_chunk_scatter(&sampler, ChunkCoord::new(0, 0));
        assert_eq!(run_a, run_b);
        assert!(run_a.len() >= 50);

        let mut count_a = 0usize;
        let mut count_b = 0usize;
        let mut unique_seeds = std::collections::BTreeSet::new();
        for inst in &run_a {
            assert_ne!(inst.model_id, id_zero);
            assert_ne!(inst.model_id, id_neg);
            if inst.model_id == id_a {
                count_a += 1;
            } else if inst.model_id == id_b {
                count_b += 1;
            }
            unique_seeds.insert(inst.variant_seed);
        }
        assert!(
            count_a > count_b,
            "expected oak_a ({count_a}) > pine_b ({count_b})"
        );
        assert!(count_b > 0, "expected pine_b to be selected at least once");
        assert!(
            unique_seeds.len() > 1,
            "expected distinct variant_seed values"
        );
    }
}
