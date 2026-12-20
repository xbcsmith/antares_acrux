// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Deterministic procedural heightmap sampling, biome splat weighting,
//! skirted multi-LOD chunk mesh generation, and chunk caching.

pub use crate::chunk_mesh::{ChunkCache, ChunkMeshData};
use crate::chunk_mesh::{build_chunk_mesh, compute_splat_weights_impl};
use crate::stamps::{self, BuildingSiteFootprint};
use acrux_domain::areas::OutdoorGeneratorConfig;
use bevy_math::Vec2;
use noise::{NoiseFn, Perlin as DetailPerlin};
use noiz::prelude::{Noise, Sampleable, SeedableNoise, common_noise};
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// Finite-difference step in meters for surface normal evaluation.
const NORMAL_EPSILON_M: f32 = 0.25;

/// Errors returned when constructing or validating a [`TerrainSampler`].
#[derive(Error, Debug, Clone, PartialEq)]
pub enum TerrainError {
    /// Chunk size must be finite and strictly positive.
    #[error("invalid chunk_size_m {0}: must be finite and > 0.0")]
    InvalidChunkSize(f32),
    /// Vertex resolution must be at least 3 vertices per edge.
    #[error("invalid vertex_resolution {0}: must be >= 3")]
    InvalidVertexResolution(u32),
    /// FBM octave count must be at least 1.
    #[error("invalid noise.octaves {0}: must be >= 1")]
    InvalidOctaves(u32),
}

/// Integer horizontal chunk coordinates on the infinite terrain grid.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub struct ChunkCoord {
    /// Chunk index along the world `+X` axis.
    pub x: i32,
    /// Chunk index along the world `+Z` axis.
    pub z: i32,
}

impl ChunkCoord {
    /// Constructs a new [`ChunkCoord`] from `(x, z)` indices.
    #[must_use]
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Computes Chebyshev (chessboard) distance between two chunk coordinates.
    #[must_use]
    pub const fn chebyshev_distance(self, other: Self) -> u32 {
        let dx = self.x.abs_diff(other.x);
        let dz = self.z.abs_diff(other.z);
        if dx > dz { dx } else { dz }
    }
}

/// Level-of-detail tier for generated terrain chunk meshes.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[repr(u8)]
pub enum LodLevel {
    /// Full resolution (`stride = 1`).
    #[default]
    Lod0 = 0,
    /// Half resolution (`stride = 2`).
    Lod1 = 1,
    /// Quarter resolution (`stride = 4`).
    Lod2 = 2,
}

impl LodLevel {
    /// Returns the grid vertex decimation stride for this LOD tier.
    #[must_use]
    pub const fn stride(&self) -> u32 {
        match self {
            Self::Lod0 => 1,
            Self::Lod1 => 2,
            Self::Lod2 => 4,
        }
    }

    /// Returns the downward perimeter skirt drop in meters used to hide T-junction cracks.
    #[must_use]
    pub const fn skirt_depth_m(&self) -> f32 {
        match self {
            Self::Lod0 => 2.0,
            Self::Lod1 => 4.0,
            Self::Lod2 => 8.0,
        }
    }
}

/// Complete terrain field evaluation at a single world `(x, z)` coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainSample {
    /// Final terrain elevation in meters (including authorial stamps).
    pub height: f32,
    /// Biome moisture factor normalized to `[0.0, 1.0]`.
    pub moisture: f32,
    /// Biome temperature factor normalized to `[0.0, 1.0]`.
    pub temperature: f32,
    /// Unit surface normal `[nx, ny, nz]` with `ny > 0.0`.
    pub normal: [f32; 3],
    /// Surface slope angle from horizontal in degrees (`[0.0, 90.0]`).
    pub slope_deg: f32,
    /// Road surface mask in `[0.0, 1.0]` computed from road spline stamps.
    pub road_mask: f32,
}

/// Deterministic outdoor height, moisture, and temperature field evaluator.
///
/// Combines `noiz` Simplex/Perlin multi-octave FBM with domain warping and
/// secondary `noise::Perlin` micro-detail, then applies authorial [`stamps`].
pub struct TerrainSampler {
    config: OutdoorGeneratorConfig,
    elevation_noise: Noise<common_noise::Simplex>,
    warp_noise: Noise<common_noise::Perlin>,
    moisture_noise: Noise<common_noise::Simplex>,
    temperature_noise: Noise<common_noise::Perlin>,
    detail_noise: DetailPerlin,
    building_sites: Vec<BuildingSiteFootprint>,
}

impl fmt::Debug for TerrainSampler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerrainSampler")
            .field("seed", &self.config.seed)
            .field("chunk_size_m", &self.config.chunk_size_m)
            .field("vertex_resolution", &self.config.vertex_resolution)
            .finish()
    }
}

impl TerrainSampler {
    /// Creates a new deterministic [`TerrainSampler`] from an [`OutdoorGeneratorConfig`].
    ///
    /// # Errors
    ///
    /// Returns [`TerrainError`] if `chunk_size_m <= 0.0` (or non-finite),
    /// `vertex_resolution < 3`, or `noise.octaves == 0`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::areas::{
    ///     BuildingConfig, GrassConfig, OutdoorGeneratorConfig, SkyConfig, TerrainNoiseConfig,
    ///     TreeConfig, WindConfig,
    /// };
    /// use acrux_terrain::heightmap::{ChunkCoord, LodLevel, TerrainSampler};
    ///
    /// let cfg = OutdoorGeneratorConfig {
    ///     seed: 42,
    ///     chunk_size_m: 32.0,
    ///     vertex_resolution: 17,
    ///     stream_radius_chunks: 1,
    ///     noise: TerrainNoiseConfig::default(),
    ///     biome_splat_layers: Vec::new(),
    ///     scatter_tables: Vec::new(),
    ///     stamps: Vec::new(),
    ///     wind: WindConfig::default(),
    ///     grass: GrassConfig::default(),
    ///     trees: TreeConfig::default(),
    ///     buildings: BuildingConfig::default(),
    ///     sky: SkyConfig::default(),
    /// };
    /// let Ok(sampler) = TerrainSampler::new(cfg) else {
    ///     panic!("valid outdoor generator config");
    /// };
    /// let h = sampler.sample_height(4.0, -8.0);
    /// assert!(h.is_finite());
    /// let mesh = sampler.generate_chunk_mesh(ChunkCoord::new(0, 0), LodLevel::Lod0);
    /// assert_eq!(mesh.grid_size, 17);
    /// ```
    pub fn new(config: OutdoorGeneratorConfig) -> Result<Self, TerrainError> {
        if !config.chunk_size_m.is_finite() || config.chunk_size_m <= 0.0 {
            return Err(TerrainError::InvalidChunkSize(config.chunk_size_m));
        }
        if config.vertex_resolution < 3 {
            return Err(TerrainError::InvalidVertexResolution(
                config.vertex_resolution,
            ));
        }
        if config.noise.octaves == 0 {
            return Err(TerrainError::InvalidOctaves(config.noise.octaves));
        }

        let mut elevation_noise = Noise::<common_noise::Simplex>::default();
        elevation_noise.set_seed(derive_subseed_u32(config.seed, 0x1A2B_3C4D));

        let mut warp_noise = Noise::<common_noise::Perlin>::default();
        warp_noise.set_seed(derive_subseed_u32(config.seed, 0x5E6F_7A8B));

        let mut moisture_noise = Noise::<common_noise::Simplex>::default();
        moisture_noise.set_seed(derive_subseed_u32(config.seed, 0x9C0D_1E2F));

        let mut temperature_noise = Noise::<common_noise::Perlin>::default();
        temperature_noise.set_seed(derive_subseed_u32(config.seed, 0x3A4B_5C6D));

        let detail_noise = DetailPerlin::new(derive_subseed_u32(config.seed, 0x7E8F_9A0B));

        Ok(Self {
            config,
            elevation_noise,
            warp_noise,
            moisture_noise,
            temperature_noise,
            detail_noise,
            building_sites: Vec::new(),
        })
    }

    /// Attaches building site footprints used for terrain pad splat blending and scatter exclusion.
    #[must_use]
    pub fn with_building_sites(mut self, sites: Vec<BuildingSiteFootprint>) -> Self {
        self.building_sites = sites;
        self
    }

    /// Returns the registered building site footprints.
    #[must_use]
    pub fn building_sites(&self) -> &[BuildingSiteFootprint] {
        &self.building_sites
    }

    /// Returns the underlying [`OutdoorGeneratorConfig`].
    #[must_use]
    pub fn config(&self) -> &OutdoorGeneratorConfig {
        &self.config
    }

    /// Evaluates the raw procedural terrain elevation in meters before authorial stamps.
    #[must_use]
    pub fn sample_raw_height(&self, x: f32, z: f32) -> f32 {
        let cfg = &self.config.noise;
        let mut pos = Vec2::new(x, z);

        if cfg.domain_warp_strength > 0.0 {
            let warp_freq = (cfg.frequency * 0.65).max(1e-5);
            let wx = self
                .warp_noise
                .sample_for::<f32>(pos * warp_freq + Vec2::new(13.7, -29.3));
            let wz = self
                .warp_noise
                .sample_for::<f32>(pos * warp_freq + Vec2::new(-41.1, 17.9));
            pos += Vec2::new(wx, wz) * cfg.domain_warp_strength;
        }

        let mut freq = cfg.frequency;
        let mut amp = 1.0_f32;
        let mut sum = 0.0_f32;
        let mut amp_total = 0.0_f32;

        for octave in 0..cfg.octaves {
            let offset = Vec2::new(octave as f32 * 37.13, octave as f32 * -53.29);
            let n = self.elevation_noise.sample_for::<f32>(pos * freq + offset);
            sum += n * amp;
            amp_total += amp;
            freq *= cfg.lacunarity;
            amp *= cfg.persistence;
        }

        let normalized = if amp_total > 0.0 {
            sum / amp_total
        } else {
            0.0
        };

        let detail_freq = f64::from((cfg.frequency * 3.5).max(1e-4));
        let detail = self.detail_noise.get([
            f64::from(pos.x) * detail_freq,
            f64::from(pos.y) * detail_freq,
        ]) as f32;

        let raw = cfg.base_elevation + (normalized * 0.92 + detail * 0.08) * cfg.amplitude;
        if cfg.terrace_steps > 0.0 && cfg.amplitude > 0.0 {
            let h_norm = ((raw - cfg.base_elevation) / cfg.amplitude).clamp(-1.0, 1.0);
            let scaled = (h_norm * 0.5 + 0.5) * cfg.terrace_steps;
            let step = scaled.floor();
            let frac = scaled - step;
            let smooth = stamps::smoothstep(0.65, 1.0, frac);
            let terraced_norm = ((step + smooth) / cfg.terrace_steps) * 2.0 - 1.0;
            cfg.base_elevation + terraced_norm * cfg.amplitude
        } else {
            raw
        }
    }

    /// Evaluates the final terrain elevation in meters with all authorial stamps applied.
    #[must_use]
    pub fn sample_height(&self, x: f32, z: f32) -> f32 {
        let raw = self.sample_raw_height(x, z);
        stamps::apply_stamps(raw, x, z, &self.config.stamps)
    }

    /// Evaluates the deterministic biome moisture field normalized to `[0.0, 1.0]`.
    #[must_use]
    pub fn sample_moisture(&self, x: f32, z: f32) -> f32 {
        let p = Vec2::new(x, z) * self.config.noise.moisture_frequency;
        let n0 = self.moisture_noise.sample_for::<f32>(p);
        let n1 = self
            .moisture_noise
            .sample_for::<f32>(p * 2.07 + Vec2::new(19.3, -11.7));
        ((n0 * 0.7 + n1 * 0.3) * 0.5 + 0.5).clamp(0.0, 1.0)
    }

    /// Evaluates the deterministic biome temperature field normalized to `[0.0, 1.0]`.
    #[must_use]
    pub fn sample_temperature(&self, x: f32, z: f32) -> f32 {
        let p = Vec2::new(x, z) * self.config.noise.temperature_frequency;
        let n0 = self.temperature_noise.sample_for::<f32>(p);
        let n1 = self
            .temperature_noise
            .sample_for::<f32>(p * 2.13 + Vec2::new(-23.1, 31.4));
        ((n0 * 0.7 + n1 * 0.3) * 0.5 + 0.5).clamp(0.0, 1.0)
    }

    /// Computes a unit surface normal `[nx, ny, nz]` (`ny > 0.0`) via central finite differences.
    #[must_use]
    pub fn sample_normal(&self, x: f32, z: f32) -> [f32; 3] {
        let h_l = self.sample_height(x - NORMAL_EPSILON_M, z);
        let h_r = self.sample_height(x + NORMAL_EPSILON_M, z);
        let h_d = self.sample_height(x, z - NORMAL_EPSILON_M);
        let h_u = self.sample_height(x, z + NORMAL_EPSILON_M);

        let inv_span = 0.5 / NORMAL_EPSILON_M;
        let dh_dx = (h_r - h_l) * inv_span;
        let dh_dz = (h_u - h_d) * inv_span;

        let nx = -dh_dx;
        let ny = 1.0_f32;
        let nz = -dh_dz;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        if len > f32::EPSILON {
            [nx / len, ny / len, nz / len]
        } else {
            [0.0, 1.0, 0.0]
        }
    }

    /// Evaluates all terrain fields simultaneously at world `(x, z)`.
    #[must_use]
    pub fn sample(&self, x: f32, z: f32) -> TerrainSample {
        let height = self.sample_height(x, z);
        let moisture = self.sample_moisture(x, z);
        let temperature = self.sample_temperature(x, z);
        let normal = self.sample_normal(x, z);
        let slope_deg = normal[1].clamp(0.0, 1.0).acos().to_degrees();
        let road_mask = stamps::road_mask(x, z, &self.config.stamps).max(stamps::site_pad_mask(
            x,
            z,
            &self.building_sites,
            0.85,
        ));

        TerrainSample {
            height,
            moisture,
            temperature,
            normal,
            slope_deg,
            road_mask,
        }
    }

    /// Computes normalized 4-channel RGBA biome splat weights summing to `1.0`.
    ///
    /// Uses configured [`OutdoorGeneratorConfig::biome_splat_layers`] elevation,
    /// slope, and moisture preferences, with [`TerrainSample::road_mask`] boosting
    /// the dirt/road channel.
    #[must_use]
    pub fn compute_splat_weights(&self, sample: &TerrainSample) -> [f32; 4] {
        compute_splat_weights_impl(&self.config.biome_splat_layers, sample)
    }

    /// Returns the integer [`ChunkCoord`] containing world horizontal coordinate `(x, z)`.
    #[must_use]
    pub fn chunk_coord_for_world(&self, x: f32, z: f32) -> ChunkCoord {
        ChunkCoord {
            x: (x / self.config.chunk_size_m).floor() as i32,
            z: (z / self.config.chunk_size_m).floor() as i32,
        }
    }

    /// Generates a deterministic skirted [`ChunkMeshData`] for `coord` at `lod`.
    #[must_use]
    pub fn generate_chunk_mesh(&self, coord: ChunkCoord, lod: LodLevel) -> ChunkMeshData {
        build_chunk_mesh(self, coord, lod)
    }
}

/// Mixes a 64-bit world seed with a domain salt into a deterministic 32-bit sub-seed.
#[inline]
fn derive_subseed_u32(seed: u64, salt: u64) -> u32 {
    let mut z = seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z ^ (z >> 32)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::{
        BuildingConfig, GrassConfig, SkyConfig, TerrainNoiseConfig, TreeConfig, WindConfig,
    };

    fn test_config(seed: u64) -> OutdoorGeneratorConfig {
        OutdoorGeneratorConfig {
            seed,
            chunk_size_m: 32.0,
            vertex_resolution: 17,
            stream_radius_chunks: 1,
            noise: TerrainNoiseConfig::default(),
            biome_splat_layers: Vec::new(),
            scatter_tables: Vec::new(),
            stamps: Vec::new(),
            wind: WindConfig::default(),
            grass: GrassConfig::default(),
            trees: TreeConfig::default(),
            buildings: BuildingConfig::default(),
            sky: SkyConfig::default(),
        }
    }

    #[test]
    fn test_sampler_validation_errors() {
        let mut bad_size = test_config(1);
        bad_size.chunk_size_m = 0.0;
        assert!(matches!(
            TerrainSampler::new(bad_size),
            Err(TerrainError::InvalidChunkSize(_))
        ));

        let mut bad_res = test_config(1);
        bad_res.vertex_resolution = 2;
        assert!(matches!(
            TerrainSampler::new(bad_res),
            Err(TerrainError::InvalidVertexResolution(2))
        ));

        let mut bad_oct = test_config(1);
        bad_oct.noise.octaves = 0;
        assert!(matches!(
            TerrainSampler::new(bad_oct),
            Err(TerrainError::InvalidOctaves(0))
        ));
    }

    #[test]
    fn test_sampler_byte_identical_determinism_and_coords() {
        let Ok(a) = TerrainSampler::new(test_config(987654321)) else {
            panic!("valid config");
        };
        let Ok(b) = TerrainSampler::new(test_config(987654321)) else {
            panic!("valid config");
        };
        assert_eq!(a.chunk_coord_for_world(-0.1, 32.0), ChunkCoord::new(-1, 1));
        for i in -5..=5 {
            let x = i as f32 * 3.7;
            let z = i as f32 * -5.1;
            let sa = a.sample(x, z);
            let sb = b.sample(x, z);
            assert_eq!(sa.height.to_bits(), sb.height.to_bits());
            assert_eq!(sa.moisture.to_bits(), sb.moisture.to_bits());
            assert_eq!(sa.temperature.to_bits(), sb.temperature.to_bits());
            assert_eq!(sa.normal[0].to_bits(), sb.normal[0].to_bits());
            assert_eq!(sa.normal[1].to_bits(), sb.normal[1].to_bits());
            assert_eq!(sa.normal[2].to_bits(), sb.normal[2].to_bits());
            assert!(sa.normal[1] > 0.0);
            assert!((0.0..=1.0).contains(&sa.moisture));
            assert!((0.0..=1.0).contains(&sa.temperature));
            let wa = a.compute_splat_weights(&sa);
            let wb = b.compute_splat_weights(&sb);
            assert_eq!(wa, wb);
            assert!((wa.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn test_sample_raw_height_terrace_steps_creates_flat_plateaus() {
        let mut smooth_cfg = test_config(2026);
        smooth_cfg.noise.terrace_steps = 0.0;
        smooth_cfg.noise.amplitude = 16.0;

        let mut terraced_cfg = smooth_cfg.clone();
        terraced_cfg.noise.terrace_steps = 4.0;

        let Ok(smooth) = TerrainSampler::new(smooth_cfg) else {
            panic!("valid smooth config");
        };
        let Ok(terraced) = TerrainSampler::new(terraced_cfg) else {
            panic!("valid terraced config");
        };

        let mut plateau_hits = 0usize;
        let mut differs_from_smooth = false;
        let step_size = 2.0 * terraced.config().noise.amplitude / 4.0;
        for ix in 0..32 {
            for iz in 0..32 {
                let x = ix as f32 * 2.5 - 40.0;
                let z = iz as f32 * 2.5 - 40.0;
                let hs = smooth.sample_raw_height(x, z);
                let ht = terraced.sample_raw_height(x, z);
                if (ht - hs).abs() > 0.25 {
                    differs_from_smooth = true;
                }
                let min_h =
                    terraced.config().noise.base_elevation - terraced.config().noise.amplitude;
                let step_index = ((ht - min_h) / step_size).round();
                let expected_plateau = min_h + step_index * step_size;
                if (ht - expected_plateau).abs() < 1e-4 {
                    plateau_hits += 1;
                }
            }
        }
        assert!(differs_from_smooth, "terracing must alter raw heights");
        assert!(
            plateau_hits > 100,
            "expected substantial flat plateau coverage, got {plateau_hits}/1024"
        );
    }
}
