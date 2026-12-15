// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! GPU-instanced wind-swaying grass pipeline and mesh builder for Bevy 0.20.1.
//!
//! Renders thousands of tapered grass blades per terrain chunk in a single
//! indexed draw call per [`GrassInstanceBatch`]. All [`RenderApp`] setup is
//! gated so [`GrassInstancingPlugin`] runs cleanly in headless [`MinimalPlugins`]
//! unit tests.

mod pipeline;

pub use pipeline::{
    DrawGrassInstanced, DrawGrassInstancedInner, GrassInstanceBuffer, GrassInstancedPipeline,
    GrassWindBindGroupResource, SetGrassWindBindGroup, init_grass_instanced_pipeline,
    prepare_grass_instance_buffers, prepare_grass_wind_bind_group, queue_grass_instanced,
};

use crate::session::GameSession;
use crate::terrain_material::srgb_array_to_linear_vec4;
use acrux_domain::areas::GrassConfig;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::core_pipeline::core_3d::Opaque3d;
use bevy::ecs::query::ROQueryItem;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::MeshPipelineSystems;
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_phase::AddRenderCommand;
use bevy::render::render_resource::SpecializedMeshPipelines;
use bevy::render::sync_component::SyncComponent;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;

/// Embedded handle for `assets/shaders/grass_instanced.wgsl`.
pub const GRASS_INSTANCED_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("4a27d8e1-9c3b-4d62-b15a-8e09142c7f33");

/// Embedded WESL virtual asset path for [`GRASS_INSTANCED_SHADER_HANDLE`].
pub const GRASS_INSTANCED_SHADER_PATH: &str = "embedded://acrux_client/grass_instanced.wesl";

/// Raw instanced grass shader source embedded at compile time.
pub const GRASS_INSTANCED_SHADER_SOURCE: &str =
    include_str!("../assets/shaders/grass_instanced.wgsl");

/// Starting shader `@location` for per-instance grass attributes (avoids standard 0..=7).
pub const GRASS_INSTANCE_ATTR_OFFSET: u32 = 8;

/// Byte stride of one [`GrassInstanceGpu`] record in the GPU vertex buffer.
pub const GRASS_INSTANCE_STRIDE: u64 = std::mem::size_of::<GrassInstanceGpu>() as u64;

/// Number of curved blades combined into one instanced grass patch mesh.
pub const GRASS_PATCH_BLADE_COUNT: usize = 15;

/// Default radius in meters of one multi-blade grass patch.
pub const DEFAULT_GRASS_PATCH_RADIUS_M: f32 = 0.34;

/// Maximum number of world interactors (party members) that bend nearby grass.
pub const MAX_GRASS_INTERACTORS: usize = 6;

/// Default distance in meters where grass starts smoothly scaling down.
pub const DEFAULT_GRASS_FADE_START_M: f32 = 42.0;

/// Default distance in meters where grass finishes fading out.
pub const DEFAULT_GRASS_FADE_END_M: f32 = 60.0;

/// Default horizontal bend radius in meters around each party member.
pub const DEFAULT_GRASS_BEND_RADIUS_M: f32 = 1.05;

/// Marker resource inserted in the main world only when [`RenderApp`] is present.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct GrassRenderWorldAvailable;

/// Tightly packed 48-byte per-instance GPU record uploaded to vertex buffer slot 1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GrassInstanceGpu {
    /// World-space root position of this grass patch (`@location(8)`).
    pub position: [f32; 3],
    /// Staggered wind oscillation phase offset in radians (`@location(9)`).
    pub phase: f32,
    /// Terrain surface normal at the patch root (`@location(10)`).
    pub normal: [f32; 3],
    /// Uniform scale multiplier (`@location(11)`).
    pub scale: f32,
    /// Y-axis yaw rotation in radians (`@location(12)`).
    pub rotation_y: f32,
    /// 12-byte padding to reach 16-byte aligned 48-byte stride.
    pub _pad: [f32; 3],
}

impl GrassInstanceGpu {
    /// Constructs a new [`GrassInstanceGpu`] with deterministic position-derived wind phase.
    #[must_use]
    pub fn new(position: [f32; 3], normal: [f32; 3], scale: f32, rotation_y: f32) -> Self {
        let phase = (position[0] * 73.0 + position[2] * 47.0).sin() * std::f32::consts::PI;
        Self {
            position,
            phase,
            normal,
            scale,
            rotation_y,
            _pad: [0.0; 3],
        }
    }
}

/// Main-world and render-world component holding a shared batch of GPU grass patch instances.
///
/// Backed by an [`Arc`] so per-frame extraction into [`RenderApp`] is `O(1)` and
/// GPU vertex buffers are uploaded once per chunk instead of every frame.
#[derive(Component, Clone, Debug, Default)]
pub struct GrassInstanceBatch {
    /// Per-patch instance records drawn in a single instanced draw call.
    pub instances: Arc<Vec<GrassInstanceGpu>>,
}

impl GrassInstanceBatch {
    /// Wraps an owned vector of [`GrassInstanceGpu`] records in a shared batch.
    #[must_use]
    pub fn new(instances: Vec<GrassInstanceGpu>) -> Self {
        Self {
            instances: Arc::new(instances),
        }
    }

    /// Returns a stable identity address for change detection when uploading to GPU.
    #[must_use]
    pub fn data_ptr(&self) -> usize {
        Arc::as_ptr(&self.instances) as usize
    }
}

impl ExtractComponent<RenderApp> for GrassInstanceBatch {
    type QueryData = &'static GrassInstanceBatch;
    type QueryFilter = ();
    type Out = GrassInstanceBatch;

    fn extract_component(item: ROQueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(item.clone())
    }
}

impl SyncComponent<RenderApp> for GrassInstanceBatch {
    type Target = Self;
}

/// Tightly packed 144-byte GPU wind, tint, distance-fade, and interactor uniform
/// uploaded to `@group(3) @binding(0)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GrassWindUniform {
    /// Normalized XZ wind direction vector.
    pub direction: [f32; 2],
    /// Peak blade tip displacement in meters.
    pub strength: f32,
    /// Wind oscillation frequency multiplier.
    pub speed: f32,
    /// Linear RGBA tint color applied across grass patches.
    pub tint_color: [f32; 4],
    /// Packed controls: `(fade_start_m, fade_end_m, interactor_count, bend_radius_m)`.
    pub fade_params: [f32; 4],
    /// Up to [`MAX_GRASS_INTERACTORS`] world positions `[x, y, z, radius]` that bend grass.
    pub interactors: [[f32; 4]; MAX_GRASS_INTERACTORS],
}

impl Default for GrassWindUniform {
    fn default() -> Self {
        Self::from_config(&GrassConfig::default(), [0.8, 0.6])
    }
}

impl GrassWindUniform {
    /// Converts a domain [`GrassConfig`] and horizontal direction into a GPU [`GrassWindUniform`].
    #[must_use]
    pub fn from_config(config: &GrassConfig, direction: [f32; 2]) -> Self {
        let dir_vec = Vec2::from_array(direction);
        let norm = if dir_vec.length_squared() > 1e-6 {
            dir_vec.normalize()
        } else {
            Vec2::X
        };
        let linear_tint = srgb_array_to_linear_vec4(config.tint_color).to_array();
        Self {
            direction: norm.to_array(),
            strength: if config.enabled {
                config.wind_strength.max(0.0)
            } else {
                0.0
            },
            speed: config.wind_speed.max(0.0),
            tint_color: linear_tint,
            fade_params: [
                DEFAULT_GRASS_FADE_START_M,
                DEFAULT_GRASS_FADE_END_M,
                0.0,
                DEFAULT_GRASS_BEND_RADIUS_M,
            ],
            interactors: [[0.0; 4]; MAX_GRASS_INTERACTORS],
        }
    }
}

/// Main-world resource controlling global grass wind, fade, and trampling parameters,
/// extracted to [`RenderApp`].
#[derive(Resource, ExtractResource, Clone, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct GrassWindSettings {
    /// Normalized XZ wind direction.
    pub direction: [f32; 2],
    /// Wind sway amplitude in meters.
    pub strength: f32,
    /// Wind oscillation speed multiplier.
    pub speed: f32,
    /// Authored sRGB RGBA tint color for grass blades.
    pub tint_color: [f32; 4],
    /// Distance in meters where grass starts scaling down.
    pub fade_start_m: f32,
    /// Distance in meters where grass finishes fading out.
    pub fade_end_m: f32,
    /// Horizontal bend radius in meters around each interactor.
    pub bend_radius_m: f32,
    /// Active world-space interactor positions `[x, y, z, radius]`.
    pub interactors: Vec<[f32; 4]>,
    /// Whether grass rendering and wind displacement are enabled.
    pub enabled: bool,
}

impl Default for GrassWindSettings {
    fn default() -> Self {
        let cfg = GrassConfig::default();
        Self {
            direction: [0.8, 0.6],
            strength: cfg.wind_strength,
            speed: cfg.wind_speed,
            tint_color: cfg.tint_color,
            fade_start_m: DEFAULT_GRASS_FADE_START_M,
            fade_end_m: DEFAULT_GRASS_FADE_END_M,
            bend_radius_m: DEFAULT_GRASS_BEND_RADIUS_M,
            interactors: Vec::new(),
            enabled: cfg.enabled,
        }
    }
}

impl GrassWindSettings {
    /// Updates wind settings in-place from an area's [`GrassConfig`].
    pub fn apply_grass_config(&mut self, config: &GrassConfig) {
        self.enabled = config.enabled;
        self.strength = config.wind_strength.max(0.0);
        self.speed = config.wind_speed.max(0.0);
        self.tint_color = config.tint_color;
    }

    /// Packs these settings into a 144-byte GPU [`GrassWindUniform`].
    #[must_use]
    pub fn to_uniform(&self) -> GrassWindUniform {
        let dir = Vec2::from_array(self.direction);
        let norm = if dir.length_squared() > 1e-6 {
            dir.normalize()
        } else {
            Vec2::X
        };
        let mut interactors = [[0.0_f32; 4]; MAX_GRASS_INTERACTORS];
        let count = self.interactors.len().min(MAX_GRASS_INTERACTORS);
        interactors[..count].copy_from_slice(&self.interactors[..count]);
        let fade_start = self.fade_start_m.max(1.0);
        let fade_end = self.fade_end_m.max(fade_start + 1.0);
        GrassWindUniform {
            direction: norm.to_array(),
            strength: if self.enabled {
                self.strength.max(0.0)
            } else {
                0.0
            },
            speed: self.speed.max(0.0),
            tint_color: srgb_array_to_linear_vec4(self.tint_color).to_array(),
            fade_params: [
                fade_start,
                fade_end,
                count as f32,
                self.bend_radius_m.max(0.1),
            ],
            interactors,
        }
    }
}

/// Syncs active party member positions into [`GrassWindSettings::interactors`] so walking
/// through meadows bends nearby grass blades aside.
pub fn sync_grass_interactors(
    session: Option<Res<GameSession>>,
    mut wind: ResMut<GrassWindSettings>,
) {
    let radius = wind.bend_radius_m.max(0.1);
    wind.interactors.clear();
    if let Some(session) = session
        && let Some(party) = session.0.party()
    {
        for member in party.members().iter().take(MAX_GRASS_INTERACTORS) {
            let p = member.position;
            wind.interactors.push([p.x(), p.y(), p.z(), radius]);
        }
    }
}

/// Builds a dense multi-blade curved grass patch [`Mesh`] for GPU instancing.
///
/// Packs [`GRASS_PATCH_BLADE_COUNT`] tapered 3-segment curved blades inside a disc of
/// `patch_radius` meters using golden-angle distribution, varied height/arch/yaw, and
/// strong root-to-tip ambient occlusion in vertex colors so adjacent patches interlock
/// into a continuous lush meadow carpet.
///
/// # Examples
///
/// ```
/// use acrux_client::grass::{GRASS_PATCH_BLADE_COUNT, build_grass_patch_mesh};
///
/// let mesh = build_grass_patch_mesh(0.045, 0.38, 0.34);
/// assert_eq!(mesh.count_vertices(), GRASS_PATCH_BLADE_COUNT * 7);
/// ```
#[must_use]
pub fn build_grass_patch_mesh(blade_width: f32, blade_height: f32, patch_radius: f32) -> Mesh {
    let base_w = blade_width.max(0.005);
    let base_h = blade_height.max(0.02);
    let radius = patch_radius.max(0.05);

    let blade_count = GRASS_PATCH_BLADE_COUNT;
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(blade_count * 7);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(blade_count * 7);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(blade_count * 7);
    let mut colors: Vec<[f32; 4]> = Vec::with_capacity(blade_count * 7);
    let mut indices: Vec<u32> = Vec::with_capacity(blade_count * 15);

    // Golden angle keeps blades evenly distributed with no visible grid lines.
    const GOLDEN_ANGLE: f32 = 2.399_963_2;

    for i in 0..blade_count {
        let fi = i as f32;
        let frac = (fi + 0.5) / blade_count as f32;
        let r = radius * frac.sqrt();
        let theta = fi * GOLDEN_ANGLE;
        let offset_x = r * theta.cos();
        let offset_z = r * theta.sin();

        // Deterministic per-blade variation for natural silhouette and hue breakup.
        let h_hash = ((fi * 12.9898 + 4.1414).sin() * 43_758.547).fract().abs();
        let w_hash = ((fi * 78.233 + 1.618).sin() * 29_137.13).fract().abs();
        let yaw_hash = ((fi * 39.346 + 9.213).sin() * 17_431.71).fract().abs();
        let arch_hash = ((fi * 53.171 + 2.731).sin() * 31_991.37).fract().abs();
        let tint_hash = ((fi * 91.113 + 7.389).sin() * 19_417.89).fract().abs();

        let h = base_h * (0.72 + 0.56 * h_hash);
        let half_w = 0.5 * base_w * (0.82 + 0.36 * w_hash);
        let yaw = yaw_hash * std::f32::consts::TAU;
        let arch = h * (0.18 + 0.24 * arch_hash);
        let tint_scale = 0.88 + 0.24 * tint_hash;

        let (sin_y, cos_y) = yaw.sin_cos();
        let rot = |p: [f32; 3]| -> [f32; 3] {
            [
                p[0] * cos_y - p[2] * sin_y + offset_x,
                p[1],
                p[0] * sin_y + p[2] * cos_y + offset_z,
            ]
        };
        let rot_n = |n: Vec3| -> [f32; 3] {
            Vec3::new(n.x * cos_y - n.z * sin_y, n.y, n.x * sin_y + n.z * cos_y)
                .normalize()
                .to_array()
        };

        let y1 = h * 0.34;
        let y2 = h * 0.69;
        let y3 = h * 0.96;
        let z1 = arch * 0.14;
        let z2 = arch * 0.48;
        let z3 = arch;

        let base_idx = positions.len() as u32;
        positions.extend_from_slice(&[
            rot([-half_w, 0.0, 0.0]),
            rot([half_w, 0.0, 0.0]),
            rot([-half_w * 0.78, y1, z1]),
            rot([half_w * 0.78, y1, z1]),
            rot([-half_w * 0.44, y2, z2]),
            rot([half_w * 0.44, y2, z2]),
            rot([0.0, y3, z3]),
        ]);

        let n_base = rot_n(Vec3::new(0.0, 0.35, 0.94));
        let n_mid = rot_n(Vec3::new(0.0, 0.52, 0.85));
        let n_upper = rot_n(Vec3::new(0.0, 0.70, 0.71));
        let n_tip = rot_n(Vec3::new(0.0, 0.84, 0.54));
        normals.extend_from_slice(&[n_base, n_base, n_mid, n_mid, n_upper, n_upper, n_tip]);

        uvs.extend_from_slice(&[
            [0.0, 0.0],
            [1.0, 0.0],
            [0.12, 1.0 / 3.0],
            [0.88, 1.0 / 3.0],
            [0.29, 2.0 / 3.0],
            [0.71, 2.0 / 3.0],
            [0.5, 1.0],
        ]);

        // Deep root AO transitioning to warm sunlit tips.
        let shade = |r: f32, g: f32, b: f32| -> [f32; 4] {
            [r * tint_scale, g * tint_scale, b * tint_scale, 1.0]
        };
        let c0 = shade(0.18, 0.24, 0.15);
        let c1 = shade(0.44, 0.54, 0.38);
        let c2 = shade(0.76, 0.86, 0.68);
        let c3 = shade(1.00, 1.06, 0.88);
        colors.extend_from_slice(&[c0, c0, c1, c1, c2, c2, c3]);

        indices.extend_from_slice(&[
            base_idx,
            base_idx + 1,
            base_idx + 2,
            base_idx + 1,
            base_idx + 3,
            base_idx + 2,
            base_idx + 2,
            base_idx + 3,
            base_idx + 4,
            base_idx + 3,
            base_idx + 5,
            base_idx + 4,
            base_idx + 4,
            base_idx + 5,
            base_idx + 6,
        ]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds a pure tapered 3-segment grass blade [`Mesh`] with vertical UVs `v in [0.0, 1.0]`.
///
/// The root sits at `y = 0.0` (`v = 0.0`) and tapers to a pointed tip at `y = height`
/// (`v = 1.0`) with a subtle forward bend so vertex wind sway scales naturally by `uv.y * uv.y`.
#[must_use]
pub fn build_grass_blade_mesh(width: f32, height: f32) -> Mesh {
    let w = width.max(0.005);
    let h = height.max(0.02);
    let half_w = w * 0.5;
    let y1 = h / 3.0;
    let y2 = (2.0 * h) / 3.0;

    let positions: Vec<[f32; 3]> = vec![
        [-half_w, 0.0, 0.0],
        [half_w, 0.0, 0.0],
        [-half_w * 0.76, y1, h * 0.015],
        [half_w * 0.76, y1, h * 0.015],
        [-half_w * 0.42, y2, h * 0.05],
        [half_w * 0.42, y2, h * 0.05],
        [0.0, h, h * 0.10],
    ];

    let n_base = Vec3::new(0.0, 0.25, 1.0).normalize().to_array();
    let n_mid = Vec3::new(0.0, 0.42, 1.0).normalize().to_array();
    let n_upper = Vec3::new(0.0, 0.58, 1.0).normalize().to_array();
    let n_tip = Vec3::new(0.0, 0.75, 1.0).normalize().to_array();
    let normals: Vec<[f32; 3]> = vec![n_base, n_base, n_mid, n_mid, n_upper, n_upper, n_tip];

    let uvs: Vec<[f32; 2]> = vec![
        [0.0, 0.0],
        [1.0, 0.0],
        [0.12, 1.0 / 3.0],
        [0.88, 1.0 / 3.0],
        [0.29, 2.0 / 3.0],
        [0.71, 2.0 / 3.0],
        [0.5, 1.0],
    ];

    let colors: Vec<[f32; 4]> = vec![
        [0.62, 0.70, 0.55, 1.0],
        [0.62, 0.70, 0.55, 1.0],
        [0.78, 0.85, 0.72, 1.0],
        [0.78, 0.85, 0.72, 1.0],
        [0.92, 0.96, 0.88, 1.0],
        [0.92, 0.96, 0.88, 1.0],
        [1.0, 1.0, 0.96, 1.0],
    ];

    let indices: Vec<u32> = vec![0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4, 4, 5, 6];

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds the embedded [`Shader`] asset for [`GRASS_INSTANCED_SHADER_HANDLE`].
#[must_use]
pub fn create_grass_instanced_shader() -> Shader {
    Shader::from_wesl(GRASS_INSTANCED_SHADER_SOURCE, GRASS_INSTANCED_SHADER_PATH)
}

/// Plugin registering GPU-instanced grass rendering and wind uniform resources.
///
/// Safe under headless [`MinimalPlugins`] tests because all [`RenderApp`] hooks
/// are gated on `app.get_sub_app(RenderApp).is_some()`.
pub struct GrassInstancingPlugin;

impl Plugin for GrassInstancingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GrassWindSettings>();
        app.add_systems(Update, sync_grass_interactors);

        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>()
            && let Err(err) = shaders.insert(
                &GRASS_INSTANCED_SHADER_HANDLE,
                create_grass_instanced_shader(),
            )
        {
            tracing::warn!("Failed to register embedded grass_instanced shader: {err}");
        }

        if app.get_sub_app(RenderApp).is_some() {
            app.init_resource::<GrassRenderWorldAvailable>();
            app.add_plugins((
                ExtractComponentPlugin::<GrassInstanceBatch>::default(),
                ExtractResourcePlugin::<GrassWindSettings>::default(),
            ));

            if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
                render_app
                    .add_render_command::<Opaque3d, DrawGrassInstanced>()
                    .init_resource::<SpecializedMeshPipelines<GrassInstancedPipeline>>()
                    .init_resource::<GrassWindBindGroupResource>()
                    .add_systems(
                        RenderStartup,
                        init_grass_instanced_pipeline.after(MeshPipelineSystems),
                    )
                    .add_systems(
                        Render,
                        (
                            prepare_grass_instance_buffers.in_set(RenderSystems::PrepareResources),
                            prepare_grass_wind_bind_group.in_set(RenderSystems::PrepareBindGroups),
                            queue_grass_instanced.in_set(RenderSystems::QueueMeshes),
                        ),
                    );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn test_grass_gpu_struct_sizes_and_alignment() {
        assert_eq!(std::mem::size_of::<GrassInstanceGpu>(), 48);
        assert!(std::mem::align_of::<GrassInstanceGpu>() >= 4);
        assert_eq!(std::mem::size_of::<GrassWindUniform>(), 144);
        assert!(std::mem::align_of::<GrassWindUniform>() >= 4);
    }

    #[test]
    fn test_build_grass_patch_mesh_packs_multi_blade_geometry_with_root_ao() {
        let mesh = build_grass_patch_mesh(0.045, 0.38, 0.34);
        assert_eq!(mesh.count_vertices(), GRASS_PATCH_BLADE_COUNT * 7);
        let Some(Indices::U32(idx)) = mesh.indices() else {
            panic!("grass patch mesh must have U32 indices");
        };
        assert_eq!(idx.len(), GRASS_PATCH_BLADE_COUNT * 15);

        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("grass patch mesh must have vertex colors");
        };
        // Root vertex (0) is darker than tip vertex (6) for turf ambient occlusion.
        assert!(colors[0][1] < colors[6][1]);
    }

    #[test]
    fn test_grass_wind_uniform_normalizes_direction_and_respects_enabled() {
        let mut cfg = GrassConfig {
            wind_strength: 0.22,
            wind_speed: 2.5,
            ..GrassConfig::default()
        };
        let u = GrassWindUniform::from_config(&cfg, [3.0, 4.0]);
        assert!((u.direction[0] - 0.6).abs() < 1e-5);
        assert!((u.direction[1] - 0.8).abs() < 1e-5);
        assert!((u.strength - 0.22).abs() < 1e-6);

        cfg.enabled = false;
        let disabled = GrassWindUniform::from_config(&cfg, [0.0, 0.0]);
        assert!((disabled.direction[0] - 1.0).abs() < 1e-5);
        assert!((disabled.strength - 0.0).abs() < 1e-6);
    }

    #[test]
    fn test_build_grass_blade_mesh_has_three_segments_and_unit_v_range() {
        let mesh = build_grass_blade_mesh(0.08, 0.5);
        assert_eq!(mesh.count_vertices(), 7);
        let Some(Indices::U32(idx)) = mesh.indices() else {
            panic!("grass blade mesh must have U32 indices");
        };
        assert_eq!(idx.len(), 15);

        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("grass blade mesh must have Float32x2 UVs");
        };
        let min_v = uvs.iter().map(|uv| uv[1]).fold(f32::INFINITY, f32::min);
        let max_v = uvs.iter().map(|uv| uv[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((min_v - 0.0).abs() < 1e-6);
        assert!((max_v - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_grass_shader_parses_wesl_imports() {
        let shader = create_grass_instanced_shader();
        assert!(
            !shader.imports.is_empty(),
            "WESL parser must extract bevy_pbr imports from grass_instanced.wgsl"
        );
    }

    #[test]
    fn test_grass_instancing_plugin_headless_minimal_plugins_safe() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(GrassInstancingPlugin);
        app.update();

        assert!(app.world().get_resource::<GrassWindSettings>().is_some());
        assert!(
            app.world()
                .get_resource::<GrassRenderWorldAvailable>()
                .is_none()
        );
    }
}
