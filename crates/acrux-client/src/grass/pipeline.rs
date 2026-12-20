// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Render-world GPU pipeline, bind groups, and draw commands for instanced grass.

use super::{
    GRASS_INSTANCE_ATTR_OFFSET, GRASS_INSTANCE_STRIDE, GRASS_INSTANCED_SHADER_HANDLE,
    GrassInstanceBatch, GrassWindSettings, GrassWindUniform,
};
use crate::wind::WindSettings;
use bevy::core_pipeline::core_3d::{Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey};
use bevy::ecs::query::ROQueryItem;
use bevy::ecs::system::SystemParamItem;
use bevy::ecs::system::lifetimeless::{Read, SRes};
use bevy::mesh::{MeshVertexBufferLayoutRef, VertexBufferLayout};
use bevy::pbr::{
    MeshPipeline, MeshPipelineKey, RenderMeshInstances, SetMeshBindGroup, SetMeshViewBindGroup,
    SetMeshViewBindingArrayBindGroup, ViewKeyCache,
};
use bevy::prelude::*;
use bevy::render::mesh::allocator::{MeshAllocator, MeshSlabs};
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    BinnedRenderPhaseType, DrawFunctions, InputUniformIndex, PhaseItem, RenderCommand,
    RenderCommandResult, SetItemPipeline, TrackedRenderPass, ViewBinnedRenderPhases,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType,
    Buffer, BufferBindingType, BufferInitDescriptor, BufferUsages, PipelineCache,
    RenderPipelineDescriptor, ShaderStages, SpecializedMeshPipeline, SpecializedMeshPipelineError,
    SpecializedMeshPipelines, VertexAttribute, VertexFormat, VertexStepMode,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
use std::num::NonZeroU64;

/// Render-world component storing the uploaded GPU vertex buffer for one grass batch.
#[derive(Component)]
pub struct GrassInstanceBuffer {
    /// GPU vertex buffer containing packed [`super::GrassInstanceGpu`] structs.
    pub buffer: Buffer,
    /// Number of instances to render in the draw call.
    pub count: u32,
    /// Identity address of the source [`GrassInstanceBatch`] slice to avoid per-frame re-uploads.
    pub source_ptr: usize,
}

/// Render-world resource caching the `@group(3)` bind group for grass wind uniforms.
#[derive(Resource, Default)]
pub struct GrassWindBindGroupResource {
    /// Active GPU bind group, or `None` before the first prepare pass.
    pub bind_group: Option<BindGroup>,
}

/// Custom [`SpecializedMeshPipeline`] for GPU-instanced wind-swaying grass.
#[derive(Resource)]
pub struct GrassInstancedPipeline {
    /// Base Bevy [`MeshPipeline`] supplying bind group layouts 0..=2 and vertex buffer 0.
    pub mesh_pipeline: MeshPipeline,
    /// Layout descriptor for `@group(3)` wind uniform buffer.
    pub wind_layout_descriptor: BindGroupLayoutDescriptor,
    /// Handle to the embedded instanced grass shader.
    pub shader: Handle<Shader>,
}

fn wind_bind_group_layout_entries() -> [BindGroupLayoutEntry; 1] {
    [BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX_FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(std::mem::size_of::<GrassWindUniform>() as u64),
        },
        count: None,
    }]
}

impl SpecializedMeshPipeline for GrassInstancedPipeline {
    type Key = MeshPipelineKey;

    fn specialize(
        &self,
        key: Self::Key,
        layout: &MeshVertexBufferLayoutRef,
    ) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let mut descriptor = self.mesh_pipeline.specialize(key, layout)?;
        descriptor.label = Some("acrux_grass_instanced_pipeline".into());
        descriptor.vertex.shader = self.shader.clone();
        if let Some(ref mut fragment) = descriptor.fragment {
            fragment.shader = self.shader.clone();
        }
        descriptor.primitive.cull_mode = None;

        descriptor.vertex.buffers.push(VertexBufferLayout {
            array_stride: GRASS_INSTANCE_STRIDE,
            step_mode: VertexStepMode::Instance,
            attributes: vec![
                VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET,
                },
                VertexAttribute {
                    format: VertexFormat::Float32,
                    offset: 12,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET + 1,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 16,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET + 2,
                },
                VertexAttribute {
                    format: VertexFormat::Float32,
                    offset: 28,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET + 3,
                },
                VertexAttribute {
                    format: VertexFormat::Float32,
                    offset: 32,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET + 4,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 36,
                    shader_location: GRASS_INSTANCE_ATTR_OFFSET + 5,
                },
            ],
        });

        descriptor.layout.push(self.wind_layout_descriptor.clone());
        Ok(descriptor)
    }
}

/// Render command binding [`GrassWindBindGroupResource`] to bind group slot `I`.
pub struct SetGrassWindBindGroup<const I: usize>;

impl<const I: usize, P: PhaseItem> RenderCommand<P> for SetGrassWindBindGroup<I> {
    type Param = SRes<GrassWindBindGroupResource>;
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        _item: &P,
        _view: ROQueryItem<'w, '_, ()>,
        _entity: Option<ROQueryItem<'w, '_, ()>>,
        wind_bg: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(ref bind_group) = wind_bg.into_inner().bind_group else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(I, bind_group, &[]);
        RenderCommandResult::Success
    }
}

/// Final draw command issuing an instanced `draw_indexed` call for a grass batch.
pub struct DrawGrassInstancedInner;

impl<P: PhaseItem> RenderCommand<P> for DrawGrassInstancedInner {
    type Param = (
        SRes<RenderAssets<RenderMesh>>,
        SRes<RenderMeshInstances>,
        SRes<MeshAllocator>,
    );
    type ViewQuery = ();
    type ItemQuery = Read<GrassInstanceBuffer>;

    fn render<'w>(
        item: &P,
        _view: ROQueryItem<'w, '_, ()>,
        instance_buffer: Option<ROQueryItem<'w, '_, Read<GrassInstanceBuffer>>>,
        (meshes, render_mesh_instances, mesh_allocator): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let mesh_allocator = mesh_allocator.into_inner();
        let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(item.main_entity())
        else {
            return RenderCommandResult::Skip;
        };
        let Some(gpu_mesh) = meshes.into_inner().get(mesh_instance.mesh_asset_id()) else {
            return RenderCommandResult::Skip;
        };
        let Some(instance_buffer) = instance_buffer else {
            return RenderCommandResult::Skip;
        };
        if instance_buffer.count == 0 {
            return RenderCommandResult::Skip;
        }
        let Some(vertex_slice) = mesh_allocator.mesh_vertex_slice(&mesh_instance.mesh_asset_id())
        else {
            return RenderCommandResult::Skip;
        };

        pass.set_vertex_buffer(0, vertex_slice.buffer.slice(..));
        pass.set_vertex_buffer(1, instance_buffer.buffer.slice(..));

        match &gpu_mesh.buffer_info {
            RenderMeshBufferInfo::Indexed {
                index_format,
                count,
            } => {
                let Some(index_slice) =
                    mesh_allocator.mesh_index_slice(&mesh_instance.mesh_asset_id())
                else {
                    return RenderCommandResult::Skip;
                };
                pass.set_index_buffer(index_slice.buffer.slice(..), *index_format);
                pass.draw_indexed(
                    index_slice.range.start..(index_slice.range.start + count),
                    vertex_slice.range.start as i32,
                    0..instance_buffer.count,
                );
            }
            RenderMeshBufferInfo::NonIndexed => {
                pass.draw(vertex_slice.range.clone(), 0..instance_buffer.count);
            }
        }

        RenderCommandResult::Success
    }
}

/// Complete [`RenderCommand`] tuple for drawing instanced grass in the [`Opaque3d`] phase.
pub type DrawGrassInstanced = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    SetMeshBindGroup<2>,
    SetGrassWindBindGroup<3>,
    DrawGrassInstancedInner,
);

/// Initializes [`GrassInstancedPipeline`] during [`bevy::render::RenderStartup`].
pub fn init_grass_instanced_pipeline(mut commands: Commands, mesh_pipeline: Res<MeshPipeline>) {
    let wind_layout_descriptor = BindGroupLayoutDescriptor::new(
        "acrux_grass_wind_bind_group_layout",
        &wind_bind_group_layout_entries(),
    );
    commands.insert_resource(GrassInstancedPipeline {
        mesh_pipeline: mesh_pipeline.clone(),
        wind_layout_descriptor,
        shader: GRASS_INSTANCED_SHADER_HANDLE,
    });
}

/// Uploads [`GrassInstanceBatch`] slices into per-entity GPU vertex buffers once per batch.
pub fn prepare_grass_instance_buffers(
    mut commands: Commands,
    query: Query<(Entity, &GrassInstanceBatch, Option<&GrassInstanceBuffer>)>,
    render_device: Res<RenderDevice>,
) {
    for (entity, batch, existing) in &query {
        if batch.instances.is_empty() {
            continue;
        }
        let source_ptr = batch.data_ptr();
        if let Some(buf) = existing
            && buf.source_ptr == source_ptr
        {
            continue;
        }
        let buffer = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("acrux_grass_instance_buffer"),
            contents: bytemuck::cast_slice(&batch.instances),
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        });
        commands.entity(entity).insert(GrassInstanceBuffer {
            buffer,
            count: batch.instances.len() as u32,
            source_ptr,
        });
    }
}

/// Updates [`GrassWindBindGroupResource`] from the extracted [`GrassWindSettings`]
/// and shared [`WindSettings`].
pub fn prepare_grass_wind_bind_group(
    mut wind_bg: ResMut<GrassWindBindGroupResource>,
    pipeline: Option<Res<GrassInstancedPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    grass_wind_settings: Option<Res<GrassWindSettings>>,
    wind_settings: Option<Res<WindSettings>>,
    render_device: Res<RenderDevice>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };

    let default_wind = WindSettings::default();
    let wind = wind_settings.as_deref().unwrap_or(&default_wind);
    let uniform = grass_wind_settings
        .as_deref()
        .map(|g| g.to_uniform(wind))
        .unwrap_or_else(|| GrassWindSettings::default().to_uniform(wind));

    let wind_buffer = render_device.create_buffer_with_data(&BufferInitDescriptor {
        label: Some("acrux_grass_wind_uniform_buffer"),
        contents: bytemuck::bytes_of(&uniform),
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    });

    let layout = pipeline_cache.get_bind_group_layout(&pipeline.wind_layout_descriptor);
    let bind_group = render_device.create_bind_group(
        "acrux_grass_wind_bind_group",
        &layout,
        &[BindGroupEntry {
            binding: 0,
            resource: wind_buffer.as_entire_binding(),
        }],
    );
    wind_bg.bind_group = Some(bind_group);
}

/// Queues each [`GrassInstanceBatch`] into the [`Opaque3d`] binned render phase.
#[allow(clippy::too_many_arguments)]
pub fn queue_grass_instanced(
    opaque_draw_functions: Res<DrawFunctions<Opaque3d>>,
    pipeline: Option<Res<GrassInstancedPipeline>>,
    mut pipelines: ResMut<SpecializedMeshPipelines<GrassInstancedPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    meshes: Res<RenderAssets<RenderMesh>>,
    render_mesh_instances: Res<RenderMeshInstances>,
    batches: Query<(Entity, &MainEntity), With<GrassInstanceBatch>>,
    mut opaque_render_phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    views: Query<&ExtractedView>,
    view_key_cache: Res<ViewKeyCache>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };

    let draw_function = opaque_draw_functions.read().id::<DrawGrassInstanced>();

    for view in &views {
        let Some(opaque_phase) = opaque_render_phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let Some(&view_key) = view_key_cache.get(&view.retained_view_entity) else {
            continue;
        };

        for (entity, main_entity) in &batches {
            let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(*main_entity)
            else {
                continue;
            };
            let Some(gpu_mesh) = meshes.get(mesh_instance.mesh_asset_id()) else {
                continue;
            };

            let pipeline_key = view_key
                | MeshPipelineKey::from_primitive_topology_and_strip_index(
                    gpu_mesh.primitive_topology(),
                    gpu_mesh.index_format(),
                );

            let Ok(pipeline_id) =
                pipelines.specialize(&pipeline_cache, &pipeline, pipeline_key, &gpu_mesh.layout)
            else {
                continue;
            };

            opaque_phase.add(
                Opaque3dBatchSetKey {
                    pipeline: pipeline_id,
                    draw_function,
                    material_bind_group_index: None,
                    lightmap_slab: None,
                    slabs: MeshSlabs::default(),
                },
                Opaque3dBinKey {
                    asset_id: mesh_instance.mesh_asset_id().untyped(),
                },
                (entity, *main_entity),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::NonMesh,
            );
        }
    }
}
