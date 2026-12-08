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

/// Marker resource inserted in the main world only when [`RenderApp`] is present.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct GrassRenderWorldAvailable;

/// Tightly packed 48-byte per-instance GPU record uploaded to vertex buffer slot 1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GrassInstanceGpu {
    /// World-space root position of this grass blade (`@location(8)`).
    pub position: [f32; 3],
    /// Staggered wind oscillation phase offset in radians (`@location(9)`).
    pub phase: f32,
    /// Terrain surface normal at the blade root (`@location(10)`).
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

/// Main-world and render-world component holding a batch of GPU grass blade instances.
#[derive(Component, Clone, Debug, Default)]
pub struct GrassInstanceBatch {
    /// Per-blade instance records drawn in a single instanced draw call.
    pub instances: Vec<GrassInstanceGpu>,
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

/// Tightly packed 32-byte GPU wind and tint uniform uploaded to `@group(3) @binding(0)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GrassWindUniform {
    /// Normalized XZ wind direction vector.
    pub direction: [f32; 2],
    /// Peak blade tip displacement in meters.
    pub strength: f32,
    /// Wind oscillation frequency multiplier.
    pub speed: f32,
    /// Base RGBA tint color applied across blades.
    pub tint_color: [f32; 4],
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
        Self {
            direction: norm.to_array(),
            strength: if config.enabled {
                config.wind_strength.max(0.0)
            } else {
                0.0
            },
            speed: config.wind_speed.max(0.0),
            tint_color: config.tint_color,
        }
    }
}

/// Main-world resource controlling global grass wind parameters, extracted to [`RenderApp`].
#[derive(Resource, ExtractResource, Clone, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct GrassWindSettings {
    /// Normalized XZ wind direction.
    pub direction: [f32; 2],
    /// Wind sway amplitude in meters.
    pub strength: f32,
    /// Wind oscillation speed multiplier.
    pub speed: f32,
    /// Base RGBA tint color for grass blades.
    pub tint_color: [f32; 4],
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

    /// Packs these settings into a 32-byte GPU [`GrassWindUniform`].
    #[must_use]
    pub fn to_uniform(&self) -> GrassWindUniform {
        let dir = Vec2::from_array(self.direction);
        let norm = if dir.length_squared() > 1e-6 {
            dir.normalize()
        } else {
            Vec2::X
        };
        GrassWindUniform {
            direction: norm.to_array(),
            strength: if self.enabled {
                self.strength.max(0.0)
            } else {
                0.0
            },
            speed: self.speed.max(0.0),
            tint_color: self.tint_color,
        }
    }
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
        assert_eq!(std::mem::size_of::<GrassWindUniform>(), 32);
        assert!(std::mem::align_of::<GrassWindUniform>() >= 4);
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
