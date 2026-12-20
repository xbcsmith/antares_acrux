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
use crate::wind::{WindFieldUniform, WindSettings};
use acrux_domain::areas::{GrassConfig, GrassLayerConfig};
use acrux_domain::procedural::GroundcoverShape;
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
    /// Linear terrain splat albedo RGB sampled at the patch root (`@location(13)`).
    pub ground_color: [f32; 3],
}

impl GrassInstanceGpu {
    /// Constructs a new [`GrassInstanceGpu`] with deterministic position-derived wind phase.
    #[must_use]
    pub fn new(
        position: [f32; 3],
        normal: [f32; 3],
        scale: f32,
        rotation_y: f32,
        ground_color: [f32; 3],
    ) -> Self {
        let phase = (position[0] * 73.0 + position[2] * 47.0).sin() * std::f32::consts::PI;
        Self {
            position,
            phase,
            normal,
            scale,
            rotation_y,
            ground_color,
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

/// Tightly packed 176-byte GPU wind, tint, emissive, distance-fade, and interactor uniform
/// uploaded to `@group(3) @binding(0)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GrassWindUniform {
    /// Shared 32-byte wind field parameters and elapsed time.
    pub wind: WindFieldUniform,
    /// Linear RGBA tint color applied across grass patches.
    pub tint_color: [f32; 4],
    /// Linear HDR RGBA emissive tint multiplied by `uv_b.y`.
    pub emissive_color: [f32; 4],
    /// Packed controls: `(fade_start_m, fade_end_m, interactor_count, bend_radius_m)`.
    pub fade_params: [f32; 4],
    /// Up to [`MAX_GRASS_INTERACTORS`] world positions `[x, y, z, radius]` that bend grass.
    pub interactors: [[f32; 4]; MAX_GRASS_INTERACTORS],
}

impl Default for GrassWindUniform {
    fn default() -> Self {
        GrassWindSettings::default().to_uniform(&WindSettings::default())
    }
}

impl GrassWindUniform {
    /// Converts a domain [`GrassConfig`] and shared [`WindSettings`] into a GPU [`GrassWindUniform`].
    #[must_use]
    pub fn from_config(config: &GrassConfig, wind: &WindSettings) -> Self {
        let mut settings = GrassWindSettings::default();
        settings.apply_grass_config(config);
        settings.to_uniform(wind)
    }
}

fn max_layer_emissive(layers: &[GrassLayerConfig]) -> [f32; 4] {
    let mut out = [0.0_f32; 4];
    for layer in layers {
        for (dst, &src) in out.iter_mut().zip(&layer.emissive_color) {
            *dst = dst.max(src.max(0.0));
        }
    }
    out
}

/// Main-world resource controlling global grass tint, emissive, fade, and trampling parameters,
/// extracted to [`RenderApp`].
#[derive(Resource, ExtractResource, Clone, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct GrassWindSettings {
    /// Authored sRGB RGBA tint multiplier applied globally to grass layers.
    ///
    /// Set to opaque white when per-layer tints are baked into mesh vertex colors.
    pub tint_color: [f32; 4],
    /// Linear HDR RGBA emissive color added scaled by per-vertex `uv_b.y`.
    pub emissive_color: [f32; 4],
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
            tint_color: [1.0, 1.0, 1.0, 1.0],
            emissive_color: max_layer_emissive(&cfg.layers),
            fade_start_m: DEFAULT_GRASS_FADE_START_M,
            fade_end_m: DEFAULT_GRASS_FADE_END_M,
            bend_radius_m: DEFAULT_GRASS_BEND_RADIUS_M,
            interactors: Vec::new(),
            enabled: cfg.enabled,
        }
    }
}

impl GrassWindSettings {
    /// Updates grass settings in-place from an area's [`GrassConfig`].
    ///
    /// Resets `tint_color` to opaque white because each layer mesh bakes its own
    /// `tint_color * mix(root_color, tip_color, t)` into `ATTRIBUTE_COLOR`, and takes
    /// the per-channel max emissive color across configured layers (non-emissive
    /// layers emit `0.0` in `ATTRIBUTE_UV_1.y` so they remain unlit by emissive tint).
    pub fn apply_grass_config(&mut self, config: &GrassConfig) {
        self.enabled = config.enabled;
        self.tint_color = [1.0, 1.0, 1.0, 1.0];
        self.emissive_color = max_layer_emissive(&config.layers);
    }

    /// Packs these settings together with shared [`WindSettings`] into a 176-byte
    /// GPU [`GrassWindUniform`].
    #[must_use]
    pub fn to_uniform(&self, wind: &WindSettings) -> GrassWindUniform {
        let mut wind_uniform = wind.to_uniform();
        if !self.enabled {
            wind_uniform.strength = 0.0;
        }
        let mut interactors = [[0.0_f32; 4]; MAX_GRASS_INTERACTORS];
        let count = self.interactors.len().min(MAX_GRASS_INTERACTORS);
        interactors[..count].copy_from_slice(&self.interactors[..count]);
        let fade_start = self.fade_start_m.max(1.0);
        let fade_end = self.fade_end_m.max(fade_start + 1.0);
        GrassWindUniform {
            wind: wind_uniform,
            tint_color: srgb_array_to_linear_vec4(self.tint_color).to_array(),
            emissive_color: self.emissive_color,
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

struct PatchBuffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    uvs_b: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    tint_lin: Vec4,
    root_lin: Vec4,
    tip_lin: Vec4,
    ground_blend: f32,
    stiffness_inv: f32,
    has_emissive: bool,
}

impl PatchBuffers {
    fn new(layer: &GrassLayerConfig, blade_count: usize) -> Self {
        let cap_verts = blade_count * 13;
        let cap_idx = blade_count * 39;
        let has_emissive = layer.emissive_color[0] > 0.0
            || layer.emissive_color[1] > 0.0
            || layer.emissive_color[2] > 0.0;
        Self {
            positions: Vec::with_capacity(cap_verts),
            normals: Vec::with_capacity(cap_verts),
            uvs: Vec::with_capacity(cap_verts),
            uvs_b: Vec::with_capacity(cap_verts),
            colors: Vec::with_capacity(cap_verts),
            indices: Vec::with_capacity(cap_idx),
            tint_lin: srgb_array_to_linear_vec4(layer.tint_color),
            root_lin: srgb_array_to_linear_vec4(layer.root_color),
            tip_lin: srgb_array_to_linear_vec4(layer.tip_color),
            ground_blend: layer.ground_color_blend.clamp(0.0, 1.0),
            stiffness_inv: 1.0 / layer.wind_stiffness.max(0.1),
            has_emissive,
        }
    }

    fn push_vertex(
        &mut self,
        pos: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        t: f32,
        tint_scale: f32,
    ) {
        let tc = t.clamp(0.0, 1.0);
        let mixed = self.root_lin.lerp(self.tip_lin, tc);
        self.positions.push(pos);
        self.normals.push(normal);
        self.uvs.push(uv);
        self.uvs_b
            .push([self.stiffness_inv, if self.has_emissive { tc } else { 0.0 }]);
        self.colors.push([
            (self.tint_lin.x * mixed.x * tint_scale).max(0.0),
            (self.tint_lin.y * mixed.y * tint_scale).max(0.0),
            (self.tint_lin.z * mixed.z * tint_scale).max(0.0),
            self.ground_blend,
        ]);
    }

    fn push_ribbon(
        &mut self,
        rot: &impl Fn([f32; 3]) -> [f32; 3],
        rot_n: &impl Fn(f32) -> [f32; 3],
        rings: &[(f32, f32, f32, f32, f32)],
        tint_scale: f32,
    ) {
        // Each ring is (half_width, y, z, t, normal_y); final ring tapers to a single tip vertex.
        let base_idx = self.positions.len() as u32;
        for (idx, &(hw, y, z, t, ny)) in rings.iter().enumerate() {
            let n = rot_n(ny);
            if idx + 1 == rings.len() {
                self.push_vertex(rot([0.0, y, z]), n, [0.5, t], t, tint_scale);
            } else {
                let inset = (1.0 - t) * 0.5;
                self.push_vertex(rot([-hw, y, z]), n, [0.5 - inset, t], t, tint_scale);
                self.push_vertex(rot([hw, y, z]), n, [0.5 + inset, t], t, tint_scale);
            }
        }
        let segs = rings.len().saturating_sub(1);
        for s in 0..segs {
            let r = base_idx + (s as u32) * 2;
            if s + 1 == segs {
                self.indices.extend_from_slice(&[r, r + 1, r + 2]);
            } else {
                self.indices
                    .extend_from_slice(&[r, r + 1, r + 2, r + 1, r + 3, r + 2]);
            }
        }
    }

    fn push_octa_bulb(
        &mut self,
        rot: &impl Fn([f32; 3]) -> [f32; 3],
        yaw_cos_sin: (f32, f32),
        center: [f32; 3],
        radius: f32,
        tint_scale: f32,
    ) {
        let (sin_y, cos_y) = yaw_cos_sin;
        let rot_up_n = |x: f32, y: f32, z: f32| -> [f32; 3] {
            Vec3::new(x * cos_y - z * sin_y, y, x * sin_y + z * cos_y)
                .normalize()
                .to_array()
        };
        let base_idx = self.positions.len() as u32;
        let [cx, cy, cz] = center;
        let verts = [
            ([cx, cy + radius * 1.15, cz], rot_up_n(0.0, 0.95, 0.3122)),
            ([cx + radius, cy, cz], rot_up_n(0.55, 0.835, 0.0)),
            ([cx, cy, cz + radius], rot_up_n(0.0, 0.835, 0.55)),
            ([cx - radius, cy, cz], rot_up_n(-0.55, 0.835, 0.0)),
            ([cx, cy, cz - radius], rot_up_n(0.0, 0.835, -0.55)),
            ([cx, cy - radius * 0.9, cz], rot_up_n(0.0, 0.88, 0.475)),
        ];
        for (p, n) in verts {
            self.push_vertex(rot(p), n, [0.5, 1.0], 1.0, tint_scale);
        }
        let top = base_idx;
        let bot = base_idx + 5;
        let ring = [base_idx + 1, base_idx + 2, base_idx + 3, base_idx + 4];
        for i in 0..4 {
            let a = ring[i];
            let b = ring[(i + 1) % 4];
            self.indices.extend_from_slice(&[top, a, b, bot, b, a]);
        }
    }

    fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.uvs_b);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Builds a multi-blade groundcover patch [`Mesh`] for GPU instancing from a [`GrassLayerConfig`].
///
/// Supports all five [`GroundcoverShape`] variants using golden-angle distribution, upward-bent
/// normals (`y` in `0.78..=0.95`), linear `tint_color * mix(root_color, tip_color, t)` in
/// `ATTRIBUTE_COLOR.rgb`, `ground_color_blend` in `ATTRIBUTE_COLOR.a`, and
/// `[1.0 / wind_stiffness.max(0.1), emissive_boost]` in `ATTRIBUTE_UV_1`.
///
/// # Examples
///
/// ```
/// use acrux_client::grass::build_grass_patch_mesh;
/// use acrux_domain::areas::GrassLayerConfig;
///
/// let layer = GrassLayerConfig::default();
/// let mesh = build_grass_patch_mesh(&layer);
/// assert_eq!(mesh.count_vertices(), layer.blades_per_patch as usize * 7);
/// assert!(mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_UV_1).is_some());
/// ```
#[must_use]
pub fn build_grass_patch_mesh(layer: &GrassLayerConfig) -> Mesh {
    let base_w = layer.blade_width.max(0.005);
    let base_h = layer.blade_height.max(0.02);
    let radius = layer.patch_radius_m.max(0.05);
    let arch_factor = layer.blade_arch.clamp(0.0, 1.5);
    let tip_taper = layer.tip_taper.clamp(0.0, 1.0);
    let blade_count = (layer.blades_per_patch as usize).clamp(1, 64);

    let mut bufs = PatchBuffers::new(layer, blade_count);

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
        let arch = h * arch_factor * (0.60 + 0.80 * arch_hash);
        let tint_scale = 0.88 + 0.24 * tint_hash;

        let (sin_y, cos_y) = yaw.sin_cos();
        let rot = |p: [f32; 3]| -> [f32; 3] {
            [
                p[0] * cos_y - p[2] * sin_y + offset_x,
                p[1],
                p[0] * sin_y + p[2] * cos_y + offset_z,
            ]
        };
        let rot_n = |ny: f32| -> [f32; 3] {
            let y = ny.clamp(0.78, 0.95);
            let z = (1.0 - y * y).max(0.0).sqrt();
            [-z * sin_y, y, z * cos_y]
        };

        match layer.shape {
            GroundcoverShape::CurvedBlade => {
                let w1 = half_w * (0.76 + 0.24 * tip_taper);
                let w2 = half_w * (0.42 + 0.58 * tip_taper);
                let rings = [
                    (half_w, 0.0, 0.0, 0.0, 0.78),
                    (w1, h * 0.34, arch * 0.14, 1.0 / 3.0, 0.84),
                    (w2, h * 0.69, arch * 0.48, 2.0 / 3.0, 0.90),
                    (0.0, h * 0.96, arch, 1.0, 0.95),
                ];
                bufs.push_ribbon(&rot, &rot_n, &rings, tint_scale);
            }
            GroundcoverShape::BroadFrond => {
                let fw = half_w * 1.65;
                let rings = [
                    (fw * 0.48, 0.0, 0.0, 0.0, 0.80),
                    (fw * 1.05, h * 0.26, arch * 0.12, 0.28, 0.84),
                    (fw * 1.15, h * 0.56, arch * 0.42, 0.58, 0.88),
                    (
                        fw * (0.52 + 0.36 * tip_taper),
                        h * 0.82,
                        arch * 0.82,
                        0.84,
                        0.92,
                    ),
                    (0.0, h * 0.92, arch * 1.18, 1.0, 0.95),
                ];
                bufs.push_ribbon(&rot, &rot_n, &rings, tint_scale);
            }
            GroundcoverShape::SpikyTuft => {
                let flare = h * 0.24;
                let sw = half_w * 1.15;
                let rings = [
                    (sw, 0.0, 0.0, 0.0, 0.79),
                    (
                        sw * (0.56 + 0.34 * tip_taper),
                        h * 0.48,
                        arch * 0.18 + flare * 0.35,
                        0.5,
                        0.87,
                    ),
                    (0.0, h * 0.96, arch * 0.40 + flare, 1.0, 0.94),
                ];
                bufs.push_ribbon(&rot, &rot_n, &rings, tint_scale);
            }
            GroundcoverShape::StalkBulb => {
                let sw = half_w * 0.52;
                let tip_y = h * 0.94;
                let tip_z = arch * 0.65;
                let rings = [
                    (sw, 0.0, 0.0, 0.0, 0.80),
                    (sw * 0.78, h * 0.32, arch * 0.10, 1.0 / 3.0, 0.85),
                    (sw * 0.58, h * 0.66, arch * 0.34, 2.0 / 3.0, 0.90),
                    (0.0, tip_y, tip_z, 0.96, 0.94),
                ];
                bufs.push_ribbon(&rot, &rot_n, &rings, tint_scale);
                let bulb_r = (base_w * 1.15).clamp(0.02, h * 0.28);
                bufs.push_octa_bulb(
                    &rot,
                    (sin_y, cos_y),
                    [0.0, tip_y + bulb_r * 0.55, tip_z],
                    bulb_r,
                    tint_scale,
                );
            }
            GroundcoverShape::TallReed => {
                let rh = h * (1.15 + 0.30 * h_hash);
                let rw = half_w * 0.82;
                let r_arch = arch * 0.78;
                let rings = [
                    (rw, 0.0, 0.0, 0.0, 0.80),
                    (rw * 0.86, rh * 0.28, r_arch * 0.08, 0.28, 0.84),
                    (rw * 0.64, rh * 0.56, r_arch * 0.26, 0.56, 0.88),
                    (
                        rw * (0.32 + 0.44 * tip_taper),
                        rh * 0.82,
                        r_arch * 0.58,
                        0.82,
                        0.92,
                    ),
                    (0.0, rh, r_arch * 0.90, 1.0, 0.95),
                ];
                bufs.push_ribbon(&rot, &rot_n, &rings, tint_scale);
            }
        }
    }

    bufs.into_mesh()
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
    fn test_build_grass_patch_mesh_all_groundcover_shapes_valid() {
        assert_eq!(std::mem::size_of::<GrassInstanceGpu>(), 48);
        assert_eq!(std::mem::offset_of!(GrassInstanceGpu, ground_color), 36);
        assert_eq!(std::mem::size_of::<GrassWindUniform>(), 176);
        assert!(GRASS_INSTANCED_SHADER_SOURCE.contains("import acrux_client::wind_common"));
        assert!(!GRASS_INSTANCED_SHADER_SOURCE.contains("select(-in.world_normal"));

        let shapes = [
            (GroundcoverShape::CurvedBlade, 7, 15, [0.0, 0.0, 0.0, 0.0]),
            (GroundcoverShape::BroadFrond, 9, 21, [0.0, 0.0, 0.0, 0.0]),
            (GroundcoverShape::SpikyTuft, 5, 9, [0.0, 0.0, 0.0, 0.0]),
            (GroundcoverShape::StalkBulb, 13, 39, [0.0, 0.8, 0.5, 1.0]),
            (GroundcoverShape::TallReed, 9, 21, [0.0, 0.0, 0.0, 0.0]),
        ];

        for (shape, verts_per_blade, idx_per_blade, emissive_color) in shapes {
            let layer = GrassLayerConfig {
                shape,
                blades_per_patch: 6,
                wind_stiffness: 2.0,
                emissive_color,
                ground_color_blend: 0.65,
                ..GrassLayerConfig::default()
            };
            let mesh = build_grass_patch_mesh(&layer);
            let vert_count = mesh.count_vertices();
            assert_eq!(vert_count, 6 * verts_per_blade, "shape: {shape:?}");

            let Some(Indices::U32(idx)) = mesh.indices() else {
                panic!("grass patch mesh must have U32 indices");
            };
            assert_eq!(idx.len(), 6 * idx_per_blade, "shape: {shape:?}");
            assert!(idx.iter().all(|&i| (i as usize) < vert_count));

            let Some(VertexAttributeValues::Float32x3(normals)) =
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
            else {
                panic!("grass patch mesh must have Float32x3 normals");
            };
            for n in normals {
                let len = Vec3::from_array(*n).length();
                assert!((len - 1.0).abs() < 1e-4, "shape: {shape:?}, len: {len}");
                assert!(n[1] >= 0.75, "shape: {shape:?}, normal.y: {}", n[1]);
            }

            let Some(VertexAttributeValues::Float32x2(uv1)) = mesh.attribute(Mesh::ATTRIBUTE_UV_1)
            else {
                panic!("grass patch mesh must have Float32x2 ATTRIBUTE_UV_1");
            };
            assert_eq!(uv1.len(), vert_count);
            assert!(uv1.iter().all(|v| (v[0] - 0.5).abs() < 1e-5));
            let has_emissive =
                emissive_color[0] > 0.0 || emissive_color[1] > 0.0 || emissive_color[2] > 0.0;
            if has_emissive {
                assert!(uv1.iter().any(|v| v[1] > 0.9));
            } else {
                assert!(uv1.iter().all(|v| v[1].abs() < 1e-6));
            }

            let Some(VertexAttributeValues::Float32x4(colors)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("grass patch mesh must have vertex colors");
            };
            assert!(colors.iter().all(|c| (c[3] - 0.65).abs() < 1e-5));
            assert!(colors[0][1] < colors[verts_per_blade - 1][1]);
        }
    }

    #[test]
    fn test_grass_wind_uniform_normalizes_direction_and_respects_enabled() {
        let wind = WindSettings {
            direction: [3.0, 4.0],
            strength: 0.22,
            speed: 2.5,
            ..WindSettings::default()
        };
        let mut cfg = GrassConfig::default();
        let u = GrassWindUniform::from_config(&cfg, &wind);
        assert!((u.wind.direction[0] - 0.6).abs() < 1e-5);
        assert!((u.wind.direction[1] - 0.8).abs() < 1e-5);
        assert!((u.wind.strength - 0.22).abs() < 1e-6);

        cfg.enabled = false;
        let disabled_wind = WindSettings {
            direction: [0.0, 0.0],
            ..wind
        };
        let disabled = GrassWindUniform::from_config(&cfg, &disabled_wind);
        assert!((disabled.wind.direction[0] - 1.0).abs() < 1e-5);
        assert!((disabled.wind.strength - 0.0).abs() < 1e-6);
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
