// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Area definitions (`data/areas/*.ron`) supporting deterministic outdoor
//! chunked heightmap terrain and Wave Function Collapse (WFC) `.glb` dungeons.

use crate::ai::AiProfile;
use crate::interaction::{ActorKind, InteractableDef};
use crate::models::AnimationAction;
use crate::procedural::GroundcoverShape;
use crate::types::{ContentId, WorldPos};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Default terrain chunk edge length in meters.
pub const DEFAULT_CHUNK_SIZE_M: f32 = 32.0;

/// Default vertices per chunk edge (yields `32 x 32` quads per chunk).
pub const DEFAULT_VERTEX_RESOLUTION: u32 = 33;

/// Default streaming radius in chunks (`1` => `3x3`, `2` => `5x5`).
pub const DEFAULT_STREAM_RADIUS_CHUNKS: u32 = 1;

/// Default WFC dungeon tile width/depth in meters.
pub const DEFAULT_WFC_TILE_SIZE_M: f32 = 4.0;

/// Default WFC dungeon level height in meters.
pub const DEFAULT_WFC_LEVEL_HEIGHT_M: f32 = 4.0;

fn default_chunk_size_m() -> f32 {
    DEFAULT_CHUNK_SIZE_M
}
fn default_vertex_resolution() -> u32 {
    DEFAULT_VERTEX_RESOLUTION
}
fn default_stream_radius() -> u32 {
    DEFAULT_STREAM_RADIUS_CHUNKS
}
fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}
fn default_unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_ambient_lux() -> f32 {
    450.0
}
fn default_wfc_tile_size() -> f32 {
    DEFAULT_WFC_TILE_SIZE_M
}
fn default_wfc_level_height() -> f32 {
    DEFAULT_WFC_LEVEL_HEIGHT_M
}
fn default_wfc_retries() -> u32 {
    64
}

/// Multi-octave noise parameters for outdoor height, moisture, and temperature fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainNoiseConfig {
    /// Number of fractal Brownian motion octaves (`>= 1`).
    pub octaves: u32,
    /// Base spatial frequency in cycles per meter.
    pub frequency: f32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub persistence: f32,
    /// Peak-to-trough elevation amplitude in meters.
    pub amplitude: f32,
    /// Base sea-level elevation offset in meters.
    pub base_elevation: f32,
    /// Spatial frequency for the moisture biome field.
    pub moisture_frequency: f32,
    /// Spatial frequency for the temperature biome field.
    pub temperature_frequency: f32,
    /// Domain warp strength in meters (`0.0` disables warping).
    #[serde(default)]
    pub domain_warp_strength: f32,
    /// Smooth-stepped terrace quantization count (`0.0` disables terracing; `0.0..=24.0`).
    pub terrace_steps: f32,
    /// Slope angle in degrees where cliff/rock splat transition begins (`10.0..=85.0`).
    pub cliff_slope_deg: f32,
}

impl Default for TerrainNoiseConfig {
    fn default() -> Self {
        Self {
            octaves: 5,
            frequency: 0.015,
            lacunarity: 2.0,
            persistence: 0.5,
            amplitude: 14.0,
            base_elevation: 2.0,
            moisture_frequency: 0.008,
            temperature_frequency: 0.006,
            domain_warp_strength: 4.0,
            terrace_steps: 0.0,
            cliff_slope_deg: 36.0,
        }
    }
}

/// Terrain splatmap material layer definition used for PBR height/slope/moisture blending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BiomeSplatLayer {
    /// Unique identifier for the layer (e.g., `grass`, `rock`, `dirt`, `snow`).
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Base linear/sRGB tint color `[r, g, b, a]` used when no texture is provided or as tint.
    pub albedo_color: [f32; 4],
    /// Surface roughness in `[0.0, 1.0]`.
    pub roughness: f32,
    /// Triplanar/UV tiling scale in repeats per meter.
    pub uv_scale: f32,
    /// Preferred minimum elevation in meters.
    pub min_elevation: f32,
    /// Preferred maximum elevation in meters.
    pub max_elevation: f32,
    /// Maximum surface slope in degrees for this layer (`90.0` allows cliffs).
    pub max_slope_deg: f32,
    /// Preferred minimum moisture in `[0.0, 1.0]`.
    pub min_moisture: f32,
    /// Preferred maximum moisture in `[0.0, 1.0]`.
    pub max_moisture: f32,
    /// Optional campaign-relative albedo texture path.
    #[serde(default)]
    pub albedo_texture: Option<String>,
    /// Optional campaign-relative normal texture path.
    #[serde(default)]
    pub normal_texture: Option<String>,
}

/// Non-destructive authorial modifier applied on top of procedural terrain heights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TerrainStamp {
    /// Flattens a circular pad at `target_elevation` with smooth outer `falloff`.
    FlattenCircle {
        /// Horizontal center `[x, z]` in meters.
        center: [f32; 2],
        /// Inner flat radius in meters.
        radius: f32,
        /// Smooth transition width beyond `radius` in meters.
        falloff: f32,
        /// Target pad elevation in meters.
        target_elevation: f32,
    },
    /// Flattens an oriented rectangular pad at `target_elevation`.
    FlattenRect {
        /// Horizontal center `[x, z]` in meters.
        center: [f32; 2],
        /// Inner half-extents `[hx, hz]` in meters.
        half_extents: [f32; 2],
        /// Orientation around `+Y` in degrees.
        #[serde(default)]
        yaw_deg: f32,
        /// Smooth outer transition width in meters.
        falloff: f32,
        /// Target pad elevation in meters.
        target_elevation: f32,
    },
    /// Smooth spline road cutting/raising terrain along control points and clearing scatter.
    RoadSpline {
        /// Ordered 3D control points `[x, y, z]` in meters.
        control_points: Vec<[f32; 3]>,
        /// Full drivable road width in meters.
        width: f32,
        /// Smooth shoulder blend width on each side in meters.
        shoulder_width: f32,
        /// When `true`, road elevation conforms to underlying terrain; when `false`, uses control point `y`.
        #[serde(default)]
        conform_terrain: bool,
    },
    /// Defines a horizontal water plane elevation (and optional `[min_x, min_z, max_x, max_z]` bounds).
    WaterLevel {
        /// Water surface elevation in meters.
        elevation: f32,
        /// Optional horizontal bounding box `[min_x, min_z, max_x, max_z]`.
        #[serde(default)]
        bounds: Option<[f32; 4]>,
    },
}

/// Weighted model candidate within a [`ScatterRule`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScatterVariant {
    /// Model identifier in `models.ron` to spawn.
    pub model_id: ContentId,
    /// Relative positive selection weight among variants in the same rule.
    pub weight: f32,
}

/// Deterministic Poisson-disc biome scatter rule emitting prop placements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScatterRule {
    /// Unique rule identifier within the area.
    pub id: ContentId,
    /// Weighted candidate models selected deterministically per scatter instance.
    pub variants: Vec<ScatterVariant>,
    /// Minimum center-to-center spacing in meters.
    pub min_spacing_m: f32,
    /// Probability in `[0.0, 1.0]` of accepting a valid Poisson candidate.
    #[serde(default = "default_one")]
    pub density: f32,
    /// Inclusive uniform scale range `(min_scale, max_scale)`.
    pub scale_range: (f32, f32),
    /// Inclusive allowed slope range in degrees `(min_deg, max_deg)`.
    pub slope_range_deg: (f32, f32),
    /// Inclusive allowed elevation range in meters `(min_y, max_y)`.
    pub elevation_range: (f32, f32),
    /// Inclusive allowed moisture range in `[0.0, 1.0]` `(min_m, max_m)`.
    pub moisture_range: (f32, f32),
    /// Whether prop up-vector tilts to match terrain surface normal.
    #[serde(default)]
    pub align_to_normal: bool,
    /// Whether each prop gets a deterministic random yaw in `[0, 2*pi)`.
    #[serde(default = "default_true")]
    pub random_yaw: bool,
    /// Salt mixed into the per-chunk RNG seed for this rule.
    #[serde(default)]
    pub seed_salt: u64,
}

/// Shared area wind parameters driving grass, trees, shrubs, and actor cloth shaders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindConfig {
    /// Enables or disables wind motion and clock accumulation for this area.
    pub enabled: bool,
    /// Horizontal XZ wind direction vector (non-zero when enabled).
    pub direction: [f32; 2],
    /// Base displacement strength (`0.0..=2.0`).
    pub strength: f32,
    /// Wave oscillation speed multiplier (`0.0..=10.0`).
    pub speed: f32,
    /// Traveling gust wave intensity (`0.0..=2.0`).
    pub gust_strength: f32,
    /// Traveling gust spatial frequency (`0.01..=5.0`).
    pub gust_frequency: f32,
    /// High-frequency curl/turbulence intensity (`0.0..=2.0`).
    pub turbulence: f32,
}

impl Default for WindConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            direction: [0.80, 0.60],
            strength: 0.18,
            speed: 1.80,
            gust_strength: 0.35,
            gust_frequency: 0.24,
            turbulence: 0.30,
        }
    }
}

/// Single GPU-instanced groundcover layer within [`GrassConfig`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrassLayerConfig {
    /// Unique layer slug within the area.
    pub id: ContentId,
    /// Blade or frond geometry shape.
    pub shape: GroundcoverShape,
    /// Target patches generated per active terrain chunk (`0..=20_000`).
    pub blades_per_chunk: u32,
    /// Blades packed into each patch mesh (`1..=64`).
    pub blades_per_patch: u32,
    /// Horizontal patch radius in meters (`0.05..=2.0`).
    pub patch_radius_m: f32,
    /// Base blade height in meters (`0.05..=4.0`).
    pub blade_height: f32,
    /// Base blade width in meters (`0.005..=1.0`).
    pub blade_width: f32,
    /// Forward curvature arch factor (`0.0..=1.5`).
    pub blade_arch: f32,
    /// Tip width taper ratio (`0.0..=1.0`).
    pub tip_taper: f32,
    /// Overall layer RGBA tint multiplier (`0.0..=1.0`).
    pub tint_color: [f32; 4],
    /// Root RGBA color at `uv.y == 0` (`0.0..=1.0`).
    pub root_color: [f32; 4],
    /// Tip RGBA color at `uv.y == 1` (`0.0..=1.0`).
    pub tip_color: [f32; 4],
    /// Linear HDR emissive RGBA color (`>= 0.0`).
    pub emissive_color: [f32; 4],
    /// Bottom-35% root blend weight toward underlying terrain albedo (`0.0..=1.0`).
    pub ground_color_blend: f32,
    /// Wind resistance stiffness divisor (`0.1..=3.0`).
    pub wind_stiffness: f32,
    /// Minimum elevation in meters where this layer grows.
    pub min_elevation: f32,
    /// Maximum elevation in meters where this layer grows.
    pub max_elevation: f32,
    /// Maximum terrain slope in degrees where this layer grows (`0.0..=90.0`).
    pub max_slope_deg: f32,
    /// Inclusive biome moisture range `(min, max)` within `[0.0, 1.0]`.
    pub moisture_range: (f32, f32),
}

impl Default for GrassLayerConfig {
    fn default() -> Self {
        Self {
            id: ContentId::new("meadow_turf").unwrap_or_else(|_| unreachable!("valid slug")),
            shape: GroundcoverShape::CurvedBlade,
            blades_per_chunk: 2400,
            blades_per_patch: 15,
            patch_radius_m: 0.34,
            blade_height: 0.38,
            blade_width: 0.045,
            blade_arch: 0.30,
            tip_taper: 0.12,
            tint_color: [0.27, 0.48, 0.18, 1.0],
            root_color: [0.10, 0.20, 0.08, 1.0],
            tip_color: [0.42, 0.64, 0.24, 1.0],
            emissive_color: [0.0, 0.0, 0.0, 0.0],
            ground_color_blend: 0.75,
            wind_stiffness: 1.0,
            min_elevation: 0.7,
            max_elevation: 18.0,
            max_slope_deg: 34.0,
            moisture_range: (0.0, 1.0),
        }
    }
}

/// Configuration for multi-layer GPU-instanced groundcover in outdoor zones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrassConfig {
    /// Enables or disables GPU grass rendering for this area.
    pub enabled: bool,
    /// Ordered groundcover layers (non-empty when enabled; unique `id` values).
    pub layers: Vec<GrassLayerConfig>,
}

impl Default for GrassConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            layers: vec![GrassLayerConfig::default()],
        }
    }
}

/// Area-level shading, wind, shadow, and LOD settings for procedural trees and shrubs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeConfig {
    /// Enables or disables procedural tree and shrub spawning for this area.
    pub enabled: bool,
    /// Multiplier for low-frequency trunk and limb wind bend (`0.0..=3.0`).
    pub trunk_sway_scale: f32,
    /// Multiplier for high-frequency leaf card flutter (`0.0..=3.0`).
    pub leaf_flutter_scale: f32,
    /// Area canopy RGBA tint multiplier (`0.0..=1.0`).
    pub canopy_tint: [f32; 4],
    /// Backlit foliage subsurface sun translucency (`0.0..=1.0`).
    pub sun_translucency: f32,
    /// Interior crown ambient occlusion strength (`0.0..=1.0`).
    pub crown_ao_strength: f32,
    /// Chebyshev chunk distance at or beyond which `Lod1` is used (`1..=8`).
    pub lod1_distance_chunks: u32,
    /// Whether procedural trees cast shadows.
    pub cast_shadows: bool,
    /// Alpha-cutout threshold for leaf card materials (`0.05..=0.95`).
    pub alpha_cutoff: f32,
}

impl Default for TreeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            trunk_sway_scale: 1.0,
            leaf_flutter_scale: 1.0,
            canopy_tint: [1.0, 1.0, 1.0, 1.0],
            sun_translucency: 0.35,
            crown_ao_strength: 0.65,
            lod1_distance_chunks: 2,
            cast_shadows: true,
            alpha_cutoff: 0.45,
        }
    }
}

/// Area-level weathering, tint, overgrowth, and LOD settings for procedural buildings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingConfig {
    /// Enables or disables procedural building spawning for this area.
    pub enabled: bool,
    /// Area wall RGBA tint multiplier (`0.0..=1.0`).
    pub wall_tint: [f32; 4],
    /// Area roof RGBA tint multiplier (`0.0..=1.0`).
    pub roof_tint: [f32; 4],
    /// World-space surface weathering/grime blend strength (`0.0..=1.0`).
    pub weathering: f32,
    /// Lower-wall moss/sand/grime weathering RGBA color (`0.0..=1.0`).
    pub ground_weathering_color: [f32; 4],
    /// Height above ground over which ground weathering fades out (`0.0..=4.0`).
    pub ground_weathering_height_m: f32,
    /// Snow accumulation blend on upward-facing surfaces (`0.0..=1.0`).
    pub snow_coverage: f32,
    /// Perimeter grass height boost factor around building foundations (`0.0..=2.0`).
    pub foundation_overgrowth: f32,
    /// Emissive intensity multiplier for lit window glazing (`0.0..=10.0`).
    pub window_glow_intensity: f32,
    /// Chebyshev chunk distance at or beyond which `Lod1` is used (`1..=8`).
    pub lod1_distance_chunks: u32,
    /// Whether procedural buildings cast shadows.
    pub cast_shadows: bool,
}

impl Default for BuildingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            wall_tint: [1.0, 1.0, 1.0, 1.0],
            roof_tint: [1.0, 1.0, 1.0, 1.0],
            weathering: 0.25,
            ground_weathering_color: [0.22, 0.36, 0.16, 1.0],
            ground_weathering_height_m: 0.85,
            snow_coverage: 0.0,
            foundation_overgrowth: 1.0,
            window_glow_intensity: 1.5,
            lod1_distance_chunks: 2,
            cast_shadows: true,
        }
    }
}

/// Day/night sky gradient and celestial body settings for outdoor zones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkyConfig {
    /// Clear sky RGBA color during daytime.
    pub day_sky_color: [f32; 4],
    /// Clear sky RGBA color during dawn and dusk.
    pub dusk_dawn_sky_color: [f32; 4],
    /// Clear sky RGBA color at night.
    pub night_sky_color: [f32; 4],
    /// Number of sun discs rendered (`0..=2`).
    pub sun_count: u8,
    /// Star field density factor in `[0.0, 1.0]`.
    pub star_density: f32,
    /// Cloud layer coverage factor in `[0.0, 1.0]`.
    pub cloud_coverage: f32,
}

impl Default for SkyConfig {
    fn default() -> Self {
        Self {
            day_sky_color: [0.42, 0.68, 0.94, 1.0],
            dusk_dawn_sky_color: [0.85, 0.46, 0.30, 1.0],
            night_sky_color: [0.03, 0.05, 0.12, 1.0],
            sun_count: 1,
            star_density: 0.7,
            cloud_coverage: 0.4,
        }
    }
}

/// Configuration for deterministic chunked outdoor heightmap terrain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutdoorGeneratorConfig {
    /// Deterministic 64-bit world seed.
    pub seed: u64,
    /// Edge length of one square terrain chunk in meters (default `32.0`).
    #[serde(default = "default_chunk_size_m")]
    pub chunk_size_m: f32,
    /// Number of vertices along each chunk edge (default `33`).
    #[serde(default = "default_vertex_resolution")]
    pub vertex_resolution: u32,
    /// Active streaming radius around focus chunk (`1` => `3x3`, `2` => `5x5`).
    #[serde(default = "default_stream_radius")]
    pub stream_radius_chunks: u32,
    /// Procedural elevation, moisture, and temperature noise settings.
    #[serde(default)]
    pub noise: TerrainNoiseConfig,
    /// Ordered terrain PBR splatmap layers (up to 4 primary blended weights).
    #[serde(default)]
    pub biome_splat_layers: Vec<BiomeSplatLayer>,
    /// Deterministic Poisson-disc `.glb` scatter tables.
    #[serde(default)]
    pub scatter_tables: Vec<ScatterRule>,
    /// Authorial non-destructive height/road/water stamps.
    #[serde(default)]
    pub stamps: Vec<TerrainStamp>,
    /// Shared wind field configuration for grass, trees, shrubs, and actor cloth.
    pub wind: WindConfig,
    /// Multi-layer GPU-instanced groundcover configuration.
    pub grass: GrassConfig,
    /// Procedural tree and shrub shading/LOD configuration.
    pub trees: TreeConfig,
    /// Procedural building weathering/overgrowth/LOD configuration.
    pub buildings: BuildingConfig,
    /// Day/night sky and celestial configuration.
    pub sky: SkyConfig,
}

/// Directional socket names for a 3D WFC dungeon architectural kit piece.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DungeonPieceSockets {
    /// Socket name on the `+X` (East) face.
    pub x_pos: String,
    /// Socket name on the `-X` (West) face.
    pub x_neg: String,
    /// Socket name on the `+Z` (South) face.
    pub z_pos: String,
    /// Socket name on the `-Z` (North) face.
    pub z_neg: String,
    /// Socket name on the `+Y` (Ceiling/Up) face.
    pub y_pos: String,
    /// Socket name on the `-Y` (Floor/Down) face.
    pub y_neg: String,
}

/// Single architectural `.glb` kit piece registered with the WFC solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DungeonKitPiece {
    /// Unique piece identifier within the kit.
    pub id: ContentId,
    /// Model identifier in `models.ron`.
    pub model_id: ContentId,
    /// Directional face sockets governing neighbor compatibility.
    pub sockets: DungeonPieceSockets,
    /// Relative selection weight (`> 0.0`).
    #[serde(default = "default_one")]
    pub weight: f32,
    /// Whether the WFC solver may generate 90/180/270-degree Y-rotations of this piece.
    #[serde(default = "default_true")]
    pub allow_rotations: bool,
}

/// A single pre-constrained grid cell inside a [`PinnedRoom`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedCell {
    /// Grid cell coordinates `[x, y, z]`.
    pub grid_pos: [u32; 3],
    /// Required [`DungeonKitPiece::id`] to place at this cell.
    pub piece_id: ContentId,
    /// Quarter-turn rotation steps (`0..4`, i.e., `0`, `90`, `180`, `270` degrees).
    #[serde(default)]
    pub rotation_steps: u8,
}

/// Authored room layout pinned into the WFC grid prior to propagation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedRoom {
    /// Human-readable room name (e.g., `entrance_foyer`, `boss_chamber`).
    pub name: String,
    /// Cells constrained before WFC generation begins.
    pub cells: Vec<PinnedCell>,
}

/// Configuration for Wave Function Collapse `.glb` dungeon/interior assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DungeonWfcConfig {
    /// Deterministic 64-bit generation seed.
    pub seed: u64,
    /// Horizontal tile spacing in meters (default `4.0`).
    #[serde(default = "default_wfc_tile_size")]
    pub tile_size_m: f32,
    /// Vertical floor-to-floor height in meters (default `4.0`).
    #[serde(default = "default_wfc_level_height")]
    pub level_height_m: f32,
    /// 3D grid dimensions `[size_x, size_y, size_z]`.
    pub grid_bounds: [u32; 3],
    /// Maximum solver retry attempts before returning a contradiction error.
    #[serde(default = "default_wfc_retries")]
    pub max_retries: u32,
    /// Architectural `.glb` kit pieces and their face sockets.
    pub kit_registry: Vec<DungeonKitPiece>,
    /// Additional compatible socket name pairs (matching names always connect automatically).
    #[serde(default)]
    pub socket_connections: Vec<(String, String)>,
    /// Pre-authored rooms pinned into the grid before WFC propagation.
    #[serde(default)]
    pub pinned_rooms: Vec<PinnedRoom>,
}

/// Procedural environment generator mode for an area.
// Stored once per area definition; keep unboxed to avoid unnecessary indirection.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AreaGenerator {
    /// Chunked 3D outdoor heightmap terrain with stamps, splatmap, scatter, and grass.
    Outdoor(OutdoorGeneratorConfig),
    /// Wave Function Collapse 3D `.glb` architectural kit dungeon/interior.
    DungeonWfc(DungeonWfcConfig),
}

/// Static authored `.glb` structure or prop placed at a specific world coordinate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacedStructure {
    /// Unique placement identifier within the area.
    pub id: ContentId,
    /// Model identifier in `models.ron`.
    pub model_id: ContentId,
    /// World position in meters.
    pub position: WorldPos,
    /// Rotation around `+Y` in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
    /// Per-axis scale override `[sx, sy, sz]`.
    #[serde(default = "default_unit_scale")]
    pub scale: [f32; 3],
    /// When `true` in outdoor zones, snaps `position.y` onto the terrain heightmap.
    #[serde(default)]
    pub snap_to_terrain: bool,
}

/// Light type placed inside an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AreaLightKind {
    /// Omnidirectional point light (torches, braziers).
    Point {
        /// Intensity in lumens.
        intensity: f32,
        /// Maximum attenuation range in meters.
        range: f32,
    },
    /// Directional sun/moon light.
    Directional {
        /// Illuminance in lux.
        illuminance: f32,
        /// Direction vector `[x, y, z]`.
        direction: [f32; 3],
    },
}

/// Authored light source in an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaLightDef {
    /// Unique identifier for this light.
    pub id: ContentId,
    /// World position in meters (ignored for directional lights).
    pub position: WorldPos,
    /// RGB color in `[0.0, 1.0]`.
    pub color: [f32; 3],
    /// Light kind and intensity parameters.
    pub kind: AreaLightKind,
    /// Whether this light casts shadows.
    #[serde(default)]
    pub shadows_enabled: bool,
}

/// Trigger volume shape in meters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TriggerShape {
    /// Spherical trigger volume.
    Sphere {
        /// Trigger radius in meters.
        radius: f32,
    },
    /// Box trigger volume.
    Box {
        /// Half-extents `[hx, hy, hz]` in meters.
        half_extents: [f32; 3],
    },
}

/// Spatial event trigger region in an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaTriggerDef {
    /// Unique trigger identifier.
    pub id: ContentId,
    /// World center in meters.
    pub position: WorldPos,
    /// Volume geometry.
    pub shape: TriggerShape,
    /// Script hooks bound to this content.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

/// Authored navigation or spawn waypoint in an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaWaypointDef {
    /// Unique waypoint identifier.
    pub id: ContentId,
    /// World position in meters.
    pub position: WorldPos,
    /// Facing yaw in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
    /// Arbitrary authorial tags (e.g., `party_spawn`, `patrol_a`).
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Animated `.glb` character or creature spawn placed inside an area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaActorSpawn {
    /// Unique spawn identifier.
    pub id: ContentId,
    /// Display name of the character/creature.
    pub name: String,
    /// Whether the actor is an NPC or a monster.
    #[serde(default)]
    pub kind: ActorKind,
    /// Character `.glb` model identifier in `models.ron`.
    pub model_id: ContentId,
    /// World spawn position in meters.
    pub position: WorldPos,
    /// Facing yaw in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
    /// When `true` in outdoor zones, snaps `position.y` onto the terrain heightmap.
    #[serde(default)]
    pub snap_to_terrain: bool,
    /// Initial skeletal animation action to play.
    #[serde(default)]
    pub initial_animation: AnimationAction,
    /// Equipped `.glb` model IDs keyed by logical socket (`hand_r`, `hand_l`, `head`, `back`, `chest`).
    #[serde(default)]
    pub equipment: BTreeMap<String, ContentId>,
    /// Ambient wandering, patrol, schedule, and perception behavior.
    #[serde(default)]
    pub ai_profile: AiProfile,
    /// Waypoint IDs forming this actor's own route, used by a `Patrol` that
    /// lists no waypoints.
    #[serde(default)]
    pub waypoints: Vec<ContentId>,
    /// Trigger IDs that alert this actor when a party member enters them.
    #[serde(default)]
    pub triggers: Vec<ContentId>,
    /// Monster or NPC definition in `monsters.ron` or `npcs.ron` that this
    /// actor instantiates, chosen by `kind`.
    #[serde(default)]
    pub definition_id: Option<ContentId>,
}

/// Complete area definition loaded from `data/areas/*.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaDefinition {
    /// Unique area identifier.
    pub id: ContentId,
    /// Human-readable area title.
    pub name: String,
    /// Whether this area uses outdoor sky/day-night lighting.
    #[serde(default = "default_true")]
    pub is_outdoor: bool,
    /// Base ambient light brightness in lux.
    #[serde(default = "default_ambient_lux")]
    pub ambient_light_lux: f32,
    /// Procedural terrain or dungeon generator specification.
    pub generator: AreaGenerator,
    /// Placed static `.glb` structures and props.
    #[serde(default)]
    pub placed_structures: Vec<PlacedStructure>,
    /// Authored area lights.
    #[serde(default)]
    pub lights: Vec<AreaLightDef>,
    /// Authored trigger volumes.
    #[serde(default)]
    pub triggers: Vec<AreaTriggerDef>,
    /// Authored navigation and spawn waypoints.
    #[serde(default)]
    pub waypoints: Vec<AreaWaypointDef>,
    /// Authored animated `.glb` characters/creatures.
    #[serde(default)]
    pub actors: Vec<AreaActorSpawn>,
    /// Doors, containers, and ground items.
    #[serde(default)]
    pub interactables: Vec<InteractableDef>,
    /// Logical audio ID of the looping area music.
    #[serde(default)]
    pub music: Option<ContentId>,
    /// Logical audio ID of the looping ambient bed.
    #[serde(default)]
    pub ambience: Option<ContentId>,
    /// Script hooks bound to this content.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

/// Errors produced when loading an [`AreaDefinition`].
#[derive(Error, Debug)]
pub enum AreaError {
    /// Failed to read the area RON file.
    #[error("Failed to read area file '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse the area RON syntax.
    #[error("Failed to parse area RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
}

impl AreaDefinition {
    /// Parses an [`AreaDefinition`] from a RON string.
    ///
    /// # Errors
    ///
    /// Returns [`AreaError::Parse`] if the RON syntax or schema is invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::areas::{AreaDefinition, AreaGenerator};
    ///
    /// let ron_src = r#"(
    ///     id: "meadow",
    ///     name: "Sunlit Meadow",
    ///     is_outdoor: true,
    ///     generator: Outdoor((
    ///         seed: 12345,
    ///         noise: (
    ///             octaves: 5,
    ///             frequency: 0.015,
    ///             lacunarity: 2.0,
    ///             persistence: 0.5,
    ///             amplitude: 14.0,
    ///             base_elevation: 2.0,
    ///             moisture_frequency: 0.008,
    ///             temperature_frequency: 0.006,
    ///             domain_warp_strength: 4.0,
    ///             terrace_steps: 0.0,
    ///             cliff_slope_deg: 36.0,
    ///         ),
    ///         wind: (
    ///             enabled: true,
    ///             direction: (0.8, 0.6),
    ///             strength: 0.18,
    ///             speed: 1.8,
    ///             gust_strength: 0.35,
    ///             gust_frequency: 0.24,
    ///             turbulence: 0.30,
    ///         ),
    ///         grass: (
    ///             enabled: true,
    ///             layers: [
    ///                 (
    ///                     id: "meadow_turf",
    ///                     shape: CurvedBlade,
    ///                     blades_per_chunk: 2400,
    ///                     blades_per_patch: 15,
    ///                     patch_radius_m: 0.34,
    ///                     blade_height: 0.38,
    ///                     blade_width: 0.045,
    ///                     blade_arch: 0.30,
    ///                     tip_taper: 0.12,
    ///                     tint_color: (0.27, 0.48, 0.18, 1.0),
    ///                     root_color: (0.10, 0.20, 0.08, 1.0),
    ///                     tip_color: (0.42, 0.64, 0.24, 1.0),
    ///                     emissive_color: (0.0, 0.0, 0.0, 0.0),
    ///                     ground_color_blend: 0.75,
    ///                     wind_stiffness: 1.0,
    ///                     min_elevation: 0.7,
    ///                     max_elevation: 18.0,
    ///                     max_slope_deg: 34.0,
    ///                     moisture_range: (0.0, 1.0),
    ///                 ),
    ///             ],
    ///         ),
    ///         trees: (
    ///             enabled: true,
    ///             trunk_sway_scale: 1.0,
    ///             leaf_flutter_scale: 1.0,
    ///             canopy_tint: (1.0, 1.0, 1.0, 1.0),
    ///             sun_translucency: 0.35,
    ///             crown_ao_strength: 0.65,
    ///             lod1_distance_chunks: 2,
    ///             cast_shadows: true,
    ///             alpha_cutoff: 0.45,
    ///         ),
    ///         buildings: (
    ///             enabled: true,
    ///             wall_tint: (1.0, 1.0, 1.0, 1.0),
    ///             roof_tint: (1.0, 1.0, 1.0, 1.0),
    ///             weathering: 0.25,
    ///             ground_weathering_color: (0.22, 0.36, 0.16, 1.0),
    ///             ground_weathering_height_m: 0.85,
    ///             snow_coverage: 0.0,
    ///             foundation_overgrowth: 1.0,
    ///             window_glow_intensity: 1.5,
    ///             lod1_distance_chunks: 2,
    ///             cast_shadows: true,
    ///         ),
    ///         sky: (
    ///             day_sky_color: (0.42, 0.68, 0.94, 1.0),
    ///             dusk_dawn_sky_color: (0.85, 0.46, 0.30, 1.0),
    ///             night_sky_color: (0.03, 0.05, 0.12, 1.0),
    ///             sun_count: 1,
    ///             star_density: 0.7,
    ///             cloud_coverage: 0.4,
    ///         ),
    ///     )),
    /// )"#;
    /// let area = AreaDefinition::load_from_str(ron_src).expect("valid area RON");
    /// assert!(matches!(area.generator, AreaGenerator::Outdoor(_)));
    /// ```
    pub fn load_from_str(contents: &str) -> Result<Self, AreaError> {
        let area: Self = ron::from_str(contents)?;
        Ok(area)
    }

    /// Loads an [`AreaDefinition`] from a RON file on disk.
    ///
    /// # Errors
    ///
    /// Returns [`AreaError::Io`] or [`AreaError::Parse`].
    pub fn load_from_file(path: &Path) -> Result<Self, AreaError> {
        let contents = std::fs::read_to_string(path).map_err(|source| AreaError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::load_from_str(&contents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outdoor_generator_config_requires_explicit_sections_and_roundtrips() {
        let base_outdoor = OutdoorGeneratorConfig {
            seed: 99,
            chunk_size_m: DEFAULT_CHUNK_SIZE_M,
            vertex_resolution: DEFAULT_VERTEX_RESOLUTION,
            stream_radius_chunks: DEFAULT_STREAM_RADIUS_CHUNKS,
            noise: TerrainNoiseConfig::default(),
            biome_splat_layers: Vec::new(),
            scatter_tables: Vec::new(),
            stamps: vec![
                TerrainStamp::FlattenCircle {
                    center: [0.0, 0.0],
                    radius: 6.0,
                    falloff: 3.0,
                    target_elevation: 2.0,
                },
                TerrainStamp::RoadSpline {
                    control_points: vec![[0.0, 2.0, -10.0], [0.0, 2.0, 10.0]],
                    width: 3.0,
                    shoulder_width: 1.5,
                    conform_terrain: false,
                },
                TerrainStamp::WaterLevel {
                    elevation: -1.0,
                    bounds: None,
                },
            ],
            wind: WindConfig::default(),
            grass: GrassConfig::default(),
            trees: TreeConfig::default(),
            buildings: BuildingConfig::default(),
            sky: SkyConfig::default(),
        };

        let Ok(encoded) = ron::to_string(&base_outdoor) else {
            panic!("failed to encode OutdoorGeneratorConfig");
        };
        let Ok(decoded) = ron::from_str::<OutdoorGeneratorConfig>(&encoded) else {
            panic!("failed to decode OutdoorGeneratorConfig");
        };
        assert_eq!(decoded, base_outdoor);

        let missing_cases = [
            (
                "missing_wind",
                r#"(seed: 1, grass: (enabled: false, layers: []), trees: (enabled: true, trunk_sway_scale: 1.0, leaf_flutter_scale: 1.0, canopy_tint: (1.0,1.0,1.0,1.0), sun_translucency: 0.35, crown_ao_strength: 0.65, lod1_distance_chunks: 2, cast_shadows: true, alpha_cutoff: 0.45), buildings: (enabled: true, wall_tint: (1.0,1.0,1.0,1.0), roof_tint: (1.0,1.0,1.0,1.0), weathering: 0.25, ground_weathering_color: (0.2,0.3,0.1,1.0), ground_weathering_height_m: 0.85, snow_coverage: 0.0, foundation_overgrowth: 1.0, window_glow_intensity: 1.5, lod1_distance_chunks: 2, cast_shadows: true), sky: (day_sky_color: (0.4,0.6,0.9,1.0), dusk_dawn_sky_color: (0.8,0.4,0.3,1.0), night_sky_color: (0.03,0.05,0.12,1.0), sun_count: 1, star_density: 0.7, cloud_coverage: 0.4))"#,
            ),
            (
                "missing_grass",
                r#"(seed: 1, wind: (enabled: true, direction: (0.8,0.6), strength: 0.18, speed: 1.8, gust_strength: 0.35, gust_frequency: 0.24, turbulence: 0.30), trees: (enabled: true, trunk_sway_scale: 1.0, leaf_flutter_scale: 1.0, canopy_tint: (1.0,1.0,1.0,1.0), sun_translucency: 0.35, crown_ao_strength: 0.65, lod1_distance_chunks: 2, cast_shadows: true, alpha_cutoff: 0.45), buildings: (enabled: true, wall_tint: (1.0,1.0,1.0,1.0), roof_tint: (1.0,1.0,1.0,1.0), weathering: 0.25, ground_weathering_color: (0.2,0.3,0.1,1.0), ground_weathering_height_m: 0.85, snow_coverage: 0.0, foundation_overgrowth: 1.0, window_glow_intensity: 1.5, lod1_distance_chunks: 2, cast_shadows: true), sky: (day_sky_color: (0.4,0.6,0.9,1.0), dusk_dawn_sky_color: (0.8,0.4,0.3,1.0), night_sky_color: (0.03,0.05,0.12,1.0), sun_count: 1, star_density: 0.7, cloud_coverage: 0.4))"#,
            ),
            (
                "missing_trees",
                r#"(seed: 1, wind: (enabled: true, direction: (0.8,0.6), strength: 0.18, speed: 1.8, gust_strength: 0.35, gust_frequency: 0.24, turbulence: 0.30), grass: (enabled: false, layers: []), buildings: (enabled: true, wall_tint: (1.0,1.0,1.0,1.0), roof_tint: (1.0,1.0,1.0,1.0), weathering: 0.25, ground_weathering_color: (0.2,0.3,0.1,1.0), ground_weathering_height_m: 0.85, snow_coverage: 0.0, foundation_overgrowth: 1.0, window_glow_intensity: 1.5, lod1_distance_chunks: 2, cast_shadows: true), sky: (day_sky_color: (0.4,0.6,0.9,1.0), dusk_dawn_sky_color: (0.8,0.4,0.3,1.0), night_sky_color: (0.03,0.05,0.12,1.0), sun_count: 1, star_density: 0.7, cloud_coverage: 0.4))"#,
            ),
            (
                "missing_buildings",
                r#"(seed: 1, wind: (enabled: true, direction: (0.8,0.6), strength: 0.18, speed: 1.8, gust_strength: 0.35, gust_frequency: 0.24, turbulence: 0.30), grass: (enabled: false, layers: []), trees: (enabled: true, trunk_sway_scale: 1.0, leaf_flutter_scale: 1.0, canopy_tint: (1.0,1.0,1.0,1.0), sun_translucency: 0.35, crown_ao_strength: 0.65, lod1_distance_chunks: 2, cast_shadows: true, alpha_cutoff: 0.45), sky: (day_sky_color: (0.4,0.6,0.9,1.0), dusk_dawn_sky_color: (0.8,0.4,0.3,1.0), night_sky_color: (0.03,0.05,0.12,1.0), sun_count: 1, star_density: 0.7, cloud_coverage: 0.4))"#,
            ),
            (
                "missing_sky",
                r#"(seed: 1, wind: (enabled: true, direction: (0.8,0.6), strength: 0.18, speed: 1.8, gust_strength: 0.35, gust_frequency: 0.24, turbulence: 0.30), grass: (enabled: false, layers: []), trees: (enabled: true, trunk_sway_scale: 1.0, leaf_flutter_scale: 1.0, canopy_tint: (1.0,1.0,1.0,1.0), sun_translucency: 0.35, crown_ao_strength: 0.65, lod1_distance_chunks: 2, cast_shadows: true, alpha_cutoff: 0.45), buildings: (enabled: true, wall_tint: (1.0,1.0,1.0,1.0), roof_tint: (1.0,1.0,1.0,1.0), weathering: 0.25, ground_weathering_color: (0.2,0.3,0.1,1.0), ground_weathering_height_m: 0.85, snow_coverage: 0.0, foundation_overgrowth: 1.0, window_glow_intensity: 1.5, lod1_distance_chunks: 2, cast_shadows: true))"#,
            ),
        ];
        for (label, ron_src) in missing_cases {
            assert!(
                ron::from_str::<OutdoorGeneratorConfig>(ron_src).is_err(),
                "expected missing section error for {label}"
            );
        }
    }

    #[test]
    fn test_area_definition_dungeon_wfc_ron_parse() {
        let ron_src = r#"(
            id: "test_crypt",
            name: "Test Crypt",
            is_outdoor: false,
            generator: DungeonWfc((
                seed: 7,
                grid_bounds: (4, 1, 4),
                kit_registry: [
                    (
                        id: "floor_open",
                        model_id: "crypt_floor",
                        sockets: (
                            x_pos: "open",
                            x_neg: "open",
                            z_pos: "open",
                            z_neg: "open",
                            y_pos: "air",
                            y_neg: "solid",
                        ),
                    ),
                ],
            )),
        )"#;
        let area = AreaDefinition::load_from_str(ron_src);
        assert!(area.is_ok());
    }
}
