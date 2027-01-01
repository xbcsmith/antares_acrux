// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural model mesh/material caching, visual attachment, and live shader uniform sync.
//!
//! Bridges headless `acrux-terrain` procedural meshes ([`ProcSubMesh`]) with Bevy
//! `0.20` [`Mesh`], [`FoliageWindMaterial`], [`BuildingWeatheringMaterial`], and
//! [`StandardMaterial`] assets while honoring `.glb` overrides and headless safety.

use crate::actor_animator::BoundActorSkeleton;
use crate::actor_material::{ActorSurfaceExtension, ActorSurfaceMaterial, ActorSurfaceUniform};
use crate::area_loader::ActiveCampaign;
use crate::building_material::{
    BuildingWeatheringExtension, BuildingWeatheringMaterial, BuildingWeatheringUniform,
};
use crate::foliage_material::{
    FoliageWindExtension, FoliageWindMaterial, FoliageWindUniform, TreeSettings,
    build_leaf_atlas_image,
};
use crate::gltf_avatar::{
    AvatarRig, GlbHandleCache, GlbModelNode, SocketAttachment, attach_glb_model,
    glb_normalization_transform,
};
use crate::terrain_material::srgb_array_to_linear_vec4;
use crate::wind::{BuildingSettings, WindFieldShaderUniform, WindSettings};
use acrux_domain::models::{
    AnimationAction, ColliderSpec, EquipmentSocket, ModelAssetDef, ModelVisualSource,
};
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::{
    ActorMaterialSpec, BodyPlan, ProceduralGearSpec, ProceduralModelSpec, ProceduralSurfaceKind,
};
use acrux_domain::types::ContentId;
use acrux_terrain::procgen::{
    BodyCoverageMask, HumanoidTemplateData, ProcLod, ProcObjectMesh, ProcSubMesh,
    build_actor_rig_with_template, build_masked_biped_body_mesh, build_second_skin_gear_mesh,
    build_skinned_gear_mesh, build_static_ahmt_mesh, generate_gear_with_template,
    generate_procedural_object, load_builtin_gear_template, parse_humanoid_template,
    uses_second_skin_generator,
};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::ExtendedMaterial;
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Cached PBR scalar properties extracted from a generated [`ProcSubMesh`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcSubMeshMeta {
    /// Semantic surface role for material binding.
    pub surface: ProceduralSurfaceKind,
    /// Linear base RGBA albedo tint.
    pub base_color: [f32; 4],
    /// PBR perceptual roughness.
    pub roughness: f32,
    /// PBR metallic factor.
    pub metallic: f32,
    /// Linear HDR emissive RGBA color.
    pub emissive: [f32; 4],
}

impl ProcSubMeshMeta {
    /// Captures surface role and PBR scalar values from a generated submesh.
    #[must_use]
    pub const fn from_submesh(submesh: &ProcSubMesh) -> Self {
        Self {
            surface: submesh.surface,
            base_color: submesh.base_color,
            roughness: submesh.roughness,
            metallic: submesh.metallic,
            emissive: submesh.emissive,
        }
    }
}

/// Optional campaign root override used by tests or hosts without [`ActiveCampaign`].
#[derive(Resource, Debug, Clone)]
pub struct CampaignRootOverride(pub PathBuf);

/// On-demand cache of procedural leaf atlas, mesh handles, and area-scoped material handles.
#[derive(Resource, Default, Debug)]
pub struct ProceduralModelCache {
    /// Active campaign root directory used to resolve campaign-relative `.ahmt` assets.
    pub campaign_root: Option<PathBuf>,
    /// Shared `512x256` RGBA8 leaf cutout atlas texture handle.
    pub leaf_atlas: Option<Handle<Image>>,
    /// Shared unit circle mesh handle for grounded actor contact shadow discs.
    pub contact_shadow_mesh: Option<Handle<Mesh>>,
    /// Shared dark translucent unlit material for actor contact shadow discs.
    pub contact_shadow_material: Option<Handle<StandardMaterial>>,
    /// Cached Bevy [`Mesh`] handles keyed by `(model_id, variant_index, lod, surface)`.
    pub meshes: HashMap<(ContentId, u8, ProcLod, ProceduralSurfaceKind), Handle<Mesh>>,
    /// Cached procedural actor bone [`Mesh`] handles keyed by `(model_id, variant_index, lod, bone_idx, surface)`.
    pub actor_meshes: HashMap<(ContentId, u8, ProcLod, usize, ProceduralSurfaceKind), Handle<Mesh>>,
    /// Cached GPU-skinned procedural actor body [`Mesh`] handles keyed by `(model_id, variant_index, lod, surface)`.
    pub skinned_actor_meshes:
        HashMap<(ContentId, u8, ProcLod, ProceduralSurfaceKind), Handle<Mesh>>,
    /// Cached inverse bind pose tables keyed by `(model_id, variant_index, lod)`.
    pub inverse_bind_poses: HashMap<(ContentId, u8, ProcLod), Handle<SkinnedMeshInverseBindposes>>,
    /// Cached campaign-loaded `.ahmt` binary templates keyed by campaign-relative path.
    pub ahmt_templates: HashMap<String, Arc<HumanoidTemplateData>>,
    /// Cached per-variant submesh metadata list preventing redundant mesh regeneration.
    pub submesh_meta: HashMap<(ContentId, u8, ProcLod), Vec<ProcSubMeshMeta>>,
    /// Cached foliage wind material handles keyed by `(model_id, surface)`.
    pub foliage_materials: HashMap<(ContentId, ProceduralSurfaceKind), Handle<FoliageWindMaterial>>,
    /// Cached building weathering material handles keyed by `(model_id, surface)`.
    pub building_materials:
        HashMap<(ContentId, ProceduralSurfaceKind), Handle<BuildingWeatheringMaterial>>,
    /// Cached actor surface material handles keyed by `(model_id, surface, double_sided_cloth)`.
    pub actor_materials:
        HashMap<(ContentId, ProceduralSurfaceKind, bool), Handle<ActorSurfaceMaterial>>,
    /// Cached standard PBR material handles keyed by `(model_id, surface)`.
    pub standard_materials: HashMap<(ContentId, ProceduralSurfaceKind), Handle<StandardMaterial>>,
    /// Cached unscaled linear HDR emissive RGBA for lit building glazing surfaces,
    /// keyed by `model_id`, so live [`BuildingSettings::window_glow_intensity`]
    /// updates can rescale emissive intensity without losing the base color.
    pub glazing_base_emissive: HashMap<ContentId, [f32; 4]>,
}

impl ProceduralModelCache {
    /// Clears all cached material handle maps so area transitions rebuild materials
    /// with fresh tints, weathering, wind settings, and window glow intensity.
    ///
    /// Geometry handles ([`Self::meshes`], [`Self::actor_meshes`],
    /// [`Self::contact_shadow_mesh`]) and shared textures remain cached.
    pub fn clear_area_materials(&mut self) {
        self.foliage_materials.clear();
        self.building_materials.clear();
        self.actor_materials.clear();
        self.standard_materials.clear();
        self.glazing_base_emissive.clear();
    }

    /// Returns the shared procedural leaf cutout atlas handle, generating and inserting
    /// it into `images` on first use.
    pub fn ensure_leaf_atlas(&mut self, images: &mut Assets<Image>) -> Handle<Image> {
        if let Some(ref handle) = self.leaf_atlas {
            return handle.clone();
        }
        let handle = images.add(build_leaf_atlas_image());
        self.leaf_atlas = Some(handle.clone());
        handle
    }

    /// Returns the shared unit-radius circle mesh handle used for actor contact shadows.
    pub fn ensure_contact_shadow_mesh(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        if let Some(ref handle) = self.contact_shadow_mesh {
            return handle.clone();
        }
        let handle = meshes.add(Circle::new(1.0).mesh().resolution(24).build());
        self.contact_shadow_mesh = Some(handle.clone());
        handle
    }

    /// Returns the shared translucent dark unlit material used for actor contact shadows.
    pub fn ensure_contact_shadow_material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref handle) = self.contact_shadow_material {
            return handle.clone();
        }
        let handle = materials.add(StandardMaterial {
            base_color: Color::srgba(0.0, 0.0, 0.0, 0.36),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 1.0,
            ..default()
        });
        self.contact_shadow_material = Some(handle.clone());
        handle
    }

    /// Loads and caches a campaign-relative `.ahmt` template from `campaign_root`.
    ///
    /// Enforces campaign-relative path security via [`validate_campaign_relative_path`].
    pub fn load_campaign_ahmt(
        &mut self,
        campaign_root: &Path,
        rel_path: &str,
    ) -> Option<Arc<HumanoidTemplateData>> {
        let trimmed = rel_path.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(existing) = self.ahmt_templates.get(trimmed) {
            return Some(Arc::clone(existing));
        }
        let resolved = match validate_campaign_relative_path(campaign_root, trimmed) {
            Ok(p) => p,
            Err(err) => {
                tracing::warn!("Rejected unsafe campaign .ahmt path '{trimmed}': {err}");
                return None;
            }
        };
        let bytes = match std::fs::read(&resolved) {
            Ok(b) => b,
            Err(err) => {
                tracing::warn!(
                    "Failed to read campaign .ahmt file '{}': {err}",
                    resolved.display()
                );
                return None;
            }
        };
        match parse_humanoid_template(&bytes) {
            Ok(parsed) => {
                let arc = Arc::new(parsed);
                self.ahmt_templates
                    .insert(trimmed.to_string(), Arc::clone(&arc));
                Some(arc)
            }
            Err(err) => {
                tracing::warn!(
                    "Failed to parse campaign .ahmt file '{}': {err}",
                    resolved.display()
                );
                None
            }
        }
    }
}

/// Bundled visual asset resources and environment settings for model attachment.
#[derive(SystemParam)]
pub struct ModelVisualParams<'w> {
    /// Optional asset server (`None` in headless apps without `AssetPlugin`).
    pub asset_server: Option<Res<'w, AssetServer>>,
    /// Optional campaign root override used in tests without [`ActiveCampaign`].
    pub campaign_root_override: Option<Res<'w, CampaignRootOverride>>,
    /// Cached `.glb` scene and root GLTF handles.
    pub glb_cache: ResMut<'w, GlbHandleCache>,
    /// Cached procedural meshes, leaf atlas, and material handles.
    pub proc_cache: ResMut<'w, ProceduralModelCache>,
    /// Optional mesh asset store (`None` in headless apps).
    pub meshes: Option<ResMut<'w, Assets<Mesh>>>,
    /// Optional image asset store (`None` in headless apps).
    pub images: Option<ResMut<'w, Assets<Image>>>,
    /// Optional standard PBR material store (`None` in headless apps).
    pub standard_materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    /// Optional foliage wind material store (`None` in headless apps).
    pub foliage_materials: Option<ResMut<'w, Assets<FoliageWindMaterial>>>,
    /// Optional building weathering material store (`None` in headless apps).
    pub building_materials: Option<ResMut<'w, Assets<BuildingWeatheringMaterial>>>,
    /// Optional actor surface material store (`None` in headless apps).
    pub actor_materials: Option<ResMut<'w, Assets<ActorSurfaceMaterial>>>,
    /// Optional inverse bind pose store for GPU-skinned procedural actors (`None` in headless apps).
    pub inverse_bind_poses: Option<ResMut<'w, Assets<SkinnedMeshInverseBindposes>>>,
    /// Active area tree shading, shadow, LOD, and sway settings.
    pub tree_settings: ResMut<'w, TreeSettings>,
    /// Active area building weathering, tint, glow, shadow, and LOD settings.
    pub building_settings: ResMut<'w, BuildingSettings>,
}

impl ModelVisualParams<'_> {
    /// Resolves the active campaign root path, if available.
    #[must_use]
    pub fn campaign_root(&self) -> Option<&Path> {
        self.campaign_root_override
            .as_deref()
            .map(|r| r.0.as_path())
            .or(self.proc_cache.campaign_root.as_deref())
    }

    /// Loads and caches a campaign-relative `.ahmt` template using the active campaign root.
    pub fn load_campaign_ahmt(&mut self, rel_path: &str) -> Option<Arc<HumanoidTemplateData>> {
        let root = self.campaign_root()?.to_path_buf();
        self.proc_cache.load_campaign_ahmt(&root, rel_path)
    }
}

/// Converts a headless [`ProcSubMesh`] into a Bevy [`Mesh`].
///
/// Populates `POSITION`, `NORMAL`, `UV_0`, `UV_1` (from `wind_weights`), `COLOR`,
/// and `Indices::U32`.
///
/// # Examples
///
/// ```
/// use acrux_client::procedural_models::build_bevy_mesh_from_submesh;
/// use acrux_domain::procedural::ProceduralSurfaceKind;
/// use acrux_terrain::procgen::ProcSubMesh;
/// use bevy::prelude::Mesh;
///
/// let mut sub = ProcSubMesh::new(ProceduralSurfaceKind::PrimaryBody);
/// sub.positions.extend_from_slice(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
/// sub.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
/// sub.uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
/// sub.wind_weights.extend_from_slice(&[[0.0, 0.0], [0.5, 0.2], [1.0, 0.8]]);
/// sub.colors.extend_from_slice(&[[1.0, 1.0, 1.0, 1.0]; 3]);
/// sub.indices.extend_from_slice(&[0, 1, 2]);
///
/// let mesh = build_bevy_mesh_from_submesh(&sub);
/// assert!(mesh.attribute(Mesh::ATTRIBUTE_UV_1).is_some());
/// assert!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
/// ```
#[must_use]
pub fn build_bevy_mesh_from_submesh(submesh: &ProcSubMesh) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, submesh.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, submesh.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, submesh.uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, submesh.wind_weights.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, submesh.colors.clone());
    if submesh.is_skinned() {
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(submesh.joint_indices.clone()),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, submesh.joint_weights.clone());
    }
    mesh.insert_indices(Indices::U32(submesh.indices.clone()));
    mesh
}

fn building_surface_tint(surface: ProceduralSurfaceKind, settings: &BuildingSettings) -> Vec4 {
    match surface {
        ProceduralSurfaceKind::StructuralWall => srgb_array_to_linear_vec4(settings.wall_tint),
        ProceduralSurfaceKind::Roof => srgb_array_to_linear_vec4(settings.roof_tint),
        _ => Vec4::ONE,
    }
}

fn linear_color(rgba: [f32; 4]) -> Color {
    Color::linear_rgba(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn linear_emissive(rgba: [f32; 4], scale: f32) -> LinearRgba {
    LinearRgba::new(rgba[0] * scale, rgba[1] * scale, rgba[2] * scale, rgba[3])
}

/// Computes a deterministic 64-bit FNV-1a seed from an identifier and salt.
///
/// Identical across platforms and runs so procedural model variants remain stable.
pub(crate) fn stable_variant_seed(id: &str, salt: u64) -> u64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET_BASIS;
    for byte in id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    for byte in salt.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn build_foliage_material(
    meta: ProcSubMeshMeta,
    leaf_atlas: Option<Handle<Image>>,
    tree_settings: &TreeSettings,
) -> FoliageWindMaterial {
    if meta.surface == ProceduralSurfaceKind::Foliage {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: linear_color(meta.base_color),
                base_color_texture: leaf_atlas,
                alpha_mode: AlphaMode::Mask(tree_settings.alpha_cutoff),
                cull_mode: None,
                double_sided: false,
                perceptual_roughness: 0.85,
                reflectance: 0.20,
                emissive: LinearRgba::BLACK,
                ..default()
            },
            extension: FoliageWindExtension {
                params: FoliageWindUniform {
                    wind: WindFieldShaderUniform::default(),
                    foliage_params: Vec4::new(
                        tree_settings.trunk_sway_scale,
                        tree_settings.leaf_flutter_scale,
                        tree_settings.sun_translucency,
                        tree_settings.crown_ao_strength,
                    ),
                    canopy_tint: srgb_array_to_linear_vec4(tree_settings.canopy_tint),
                    emissive_tint: Vec4::from_array(meta.emissive),
                },
            },
        }
    } else {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: linear_color(meta.base_color),
                alpha_mode: AlphaMode::Opaque,
                perceptual_roughness: meta.roughness.clamp(0.04, 1.0),
                metallic: meta.metallic.clamp(0.0, 1.0),
                emissive: LinearRgba::BLACK,
                ..default()
            },
            extension: FoliageWindExtension {
                params: FoliageWindUniform {
                    wind: WindFieldShaderUniform::default(),
                    foliage_params: Vec4::new(tree_settings.trunk_sway_scale, 0.0, 0.0, 0.0),
                    canopy_tint: Vec4::ONE,
                    emissive_tint: Vec4::ZERO,
                },
            },
        }
    }
}

fn build_building_material(
    meta: ProcSubMeshMeta,
    building_settings: &BuildingSettings,
) -> BuildingWeatheringMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: linear_color(meta.base_color),
            perceptual_roughness: meta.roughness.clamp(0.04, 1.0),
            metallic: meta.metallic.clamp(0.0, 1.0),
            emissive: linear_emissive(meta.emissive, 1.0),
            ..default()
        },
        extension: BuildingWeatheringExtension {
            params: BuildingWeatheringUniform {
                ground_weathering_color: srgb_array_to_linear_vec4(
                    building_settings.ground_weathering_color,
                ),
                weather_params: Vec4::new(
                    building_settings.weathering,
                    building_settings.ground_weathering_height_m,
                    building_settings.snow_coverage,
                    0.0,
                ),
                surface_tint: building_surface_tint(meta.surface, building_settings),
            },
        },
    }
}

fn build_standard_material(
    meta: ProcSubMeshMeta,
    is_lit_glazing: bool,
    building_settings: &BuildingSettings,
) -> StandardMaterial {
    let emissive_scale = if meta.surface == ProceduralSurfaceKind::Glazing {
        if is_lit_glazing {
            building_settings.window_glow_intensity.max(0.0)
        } else {
            0.0
        }
    } else {
        1.0
    };
    StandardMaterial {
        base_color: linear_color(meta.base_color),
        perceptual_roughness: meta.roughness.clamp(0.04, 1.0),
        metallic: meta.metallic.clamp(0.0, 1.0),
        emissive: linear_emissive(meta.emissive, emissive_scale),
        ..default()
    }
}

fn get_or_build_cached_submeshes(
    id: &ContentId,
    spec: &ProceduralModelSpec,
    variant_index: u8,
    lod: ProcLod,
    proc_cache: &mut ProceduralModelCache,
    meshes: &mut Assets<Mesh>,
) -> Vec<(ProcSubMeshMeta, Handle<Mesh>)> {
    let meta_key = (id.clone(), variant_index, lod);
    if let Some(metas) = proc_cache.submesh_meta.get(&meta_key) {
        let mut resolved = Vec::with_capacity(metas.len());
        let mut complete = true;
        for &meta in metas {
            let mesh_key = (id.clone(), variant_index, lod, meta.surface);
            if let Some(handle) = proc_cache.meshes.get(&mesh_key) {
                resolved.push((meta, handle.clone()));
            } else {
                complete = false;
                break;
            }
        }
        if complete {
            return resolved;
        }
    }

    let generated = if let ProceduralModelSpec::Gear(gear_spec) = spec
        && let Some(ref rel_path) = gear_spec.template_path
    {
        let custom = proc_cache
            .campaign_root
            .clone()
            .and_then(|root| proc_cache.load_campaign_ahmt(&root, rel_path));
        generate_gear_with_template(gear_spec, variant_index, lod, custom.as_deref())
    } else {
        generate_procedural_object(spec, variant_index, lod)
    };
    let mut metas = Vec::new();
    let mut resolved = Vec::new();
    for submesh in &generated.submeshes {
        if submesh.indices.is_empty() {
            continue;
        }
        let meta = ProcSubMeshMeta::from_submesh(submesh);
        let handle = meshes.add(build_bevy_mesh_from_submesh(submesh));
        proc_cache.meshes.insert(
            (id.clone(), variant_index, lod, meta.surface),
            handle.clone(),
        );
        metas.push(meta);
        resolved.push((meta, handle));
    }
    proc_cache.submesh_meta.insert(meta_key, metas);
    resolved
}

/// Attaches either a `.glb` scene override or cached procedural submeshes onto `root_entity`.
///
/// Honors [`ModelAssetDef::visual_source`]: non-empty `glb_path` always takes precedence
/// over `procedural`. In headless contexts missing mesh or standard material stores,
/// procedural generation is skipped immediately and `None` is returned.
///
/// Normalization transforms from [`glb_normalization_transform`] are preserved on a
/// [`GlbModelNode`] child without shifting `bounds_min.y` to `0.0`, keeping subterranean
/// building foundation skirts seated in terrain.
pub fn attach_model_visual(
    commands: &mut Commands,
    root_entity: Entity,
    def: &ModelAssetDef,
    variant_seed: u64,
    lod: ProcLod,
    visuals: &mut ModelVisualParams<'_>,
) -> Option<Entity> {
    let source = def.visual_source()?;
    match source {
        ModelVisualSource::Glb { path, scene_index } => {
            let server = visuals.asset_server.as_deref()?;
            let scene = visuals.glb_cache.load_scene(server, path, scene_index);
            Some(attach_glb_model(commands, root_entity, def, scene))
        }
        ModelVisualSource::Ahmt { path } => {
            let template = visuals.load_campaign_ahmt(path)?;
            let generated = build_static_ahmt_mesh(&template, 1.80, lod);
            if generated.is_empty() {
                return None;
            }
            let mesh_assets = visuals.meshes.as_deref_mut()?;
            let std_mats = visuals.standard_materials.as_deref_mut()?;
            let norm_tf = glb_normalization_transform(def);
            let parent_entity = if let Some(tf) = norm_tf {
                commands
                    .spawn((
                        GlbModelNode,
                        tf,
                        Visibility::default(),
                        ChildOf(root_entity),
                    ))
                    .id()
            } else {
                root_entity
            };
            let mut first_spawned: Option<Entity> = None;
            for submesh in &generated.submeshes {
                if submesh.indices.is_empty() {
                    continue;
                }
                let meta = ProcSubMeshMeta::from_submesh(submesh);
                let mesh_key = (def.id.clone(), 0, lod, meta.surface);
                let mesh_handle = if let Some(existing) = visuals.proc_cache.meshes.get(&mesh_key) {
                    existing.clone()
                } else {
                    let handle = mesh_assets.add(build_bevy_mesh_from_submesh(submesh));
                    visuals.proc_cache.meshes.insert(mesh_key, handle.clone());
                    handle
                };
                let mat_key = (def.id.clone(), meta.surface);
                let mat_handle =
                    if let Some(existing) = visuals.proc_cache.standard_materials.get(&mat_key) {
                        existing.clone()
                    } else {
                        let handle = std_mats.add(build_standard_material(
                            meta,
                            false,
                            &visuals.building_settings,
                        ));
                        visuals
                            .proc_cache
                            .standard_materials
                            .insert(mat_key, handle.clone());
                        handle
                    };
                let child_id = commands
                    .spawn((
                        Mesh3d(mesh_handle),
                        MeshMaterial3d(mat_handle),
                        Transform::IDENTITY,
                        Visibility::default(),
                        ChildOf(parent_entity),
                    ))
                    .id();
                if first_spawned.is_none() {
                    first_spawned = Some(child_id);
                }
            }
            if norm_tf.is_some() {
                Some(parent_entity)
            } else {
                first_spawned
            }
        }
        ModelVisualSource::Procedural(spec) => {
            if visuals.standard_materials.is_none() || visuals.meshes.is_none() {
                return None;
            }
            let cast_shadows = match spec {
                ProceduralModelSpec::Tree(_) | ProceduralModelSpec::Shrub(_) => {
                    if !visuals.tree_settings.enabled {
                        return None;
                    }
                    visuals.tree_settings.cast_shadows
                }
                ProceduralModelSpec::Building(_) => {
                    if !visuals.building_settings.enabled {
                        return None;
                    }
                    visuals.building_settings.cast_shadows
                }
                ProceduralModelSpec::Boulder(_) | ProceduralModelSpec::Gear(_) => true,
                ProceduralModelSpec::Actor(_) => return None,
            };

            let variant_count = spec.variant_count();
            let variant_index = if variant_count > 1 {
                (variant_seed % u64::from(variant_count)) as u8
            } else {
                0
            };

            let submeshes = {
                let mesh_assets = visuals.meshes.as_deref_mut()?;
                get_or_build_cached_submeshes(
                    &def.id,
                    spec,
                    variant_index,
                    lod,
                    &mut visuals.proc_cache,
                    mesh_assets,
                )
            };
            if submeshes.is_empty() {
                return None;
            }

            let norm_tf = glb_normalization_transform(def);
            let parent_entity = if let Some(tf) = norm_tf {
                commands
                    .spawn((
                        GlbModelNode,
                        tf,
                        Visibility::default(),
                        ChildOf(root_entity),
                    ))
                    .id()
            } else {
                root_entity
            };

            let is_foliage_model = matches!(
                spec,
                ProceduralModelSpec::Tree(_) | ProceduralModelSpec::Shrub(_)
            );
            let is_building_model = matches!(spec, ProceduralModelSpec::Building(_));
            let window_glow = matches!(spec, ProceduralModelSpec::Building(b) if b.window_glow);

            let mut first_spawned: Option<Entity> = None;
            for (meta, mesh_handle) in submeshes {
                let mat_key = (def.id.clone(), meta.surface);
                let mut child_cmd = commands.spawn((
                    Mesh3d(mesh_handle),
                    Transform::IDENTITY,
                    Visibility::default(),
                    ChildOf(parent_entity),
                ));
                if !cast_shadows {
                    child_cmd.insert(NotShadowCaster);
                }

                if is_foliage_model {
                    let mat_handle = if let Some(ref mut mats) = visuals.foliage_materials {
                        if let Some(existing) = visuals.proc_cache.foliage_materials.get(&mat_key) {
                            Some(existing.clone())
                        } else {
                            let atlas = if meta.surface == ProceduralSurfaceKind::Foliage {
                                visuals
                                    .images
                                    .as_deref_mut()
                                    .map(|imgs| visuals.proc_cache.ensure_leaf_atlas(imgs))
                            } else {
                                None
                            };
                            let handle = mats.add(build_foliage_material(
                                meta,
                                atlas,
                                &visuals.tree_settings,
                            ));
                            visuals
                                .proc_cache
                                .foliage_materials
                                .insert(mat_key, handle.clone());
                            Some(handle)
                        }
                    } else {
                        None
                    };
                    if let Some(handle) = mat_handle {
                        child_cmd.insert(MeshMaterial3d(handle));
                    }
                } else if is_building_model
                    && matches!(
                        meta.surface,
                        ProceduralSurfaceKind::StructuralWall
                            | ProceduralSurfaceKind::Trim
                            | ProceduralSurfaceKind::Roof
                            | ProceduralSurfaceKind::Foundation
                            | ProceduralSurfaceKind::Metal
                    )
                {
                    let mat_handle = if let Some(ref mut mats) = visuals.building_materials {
                        if let Some(existing) = visuals.proc_cache.building_materials.get(&mat_key)
                        {
                            Some(existing.clone())
                        } else {
                            let handle =
                                mats.add(build_building_material(meta, &visuals.building_settings));
                            visuals
                                .proc_cache
                                .building_materials
                                .insert(mat_key, handle.clone());
                            Some(handle)
                        }
                    } else {
                        None
                    };
                    if let Some(handle) = mat_handle {
                        child_cmd.insert(MeshMaterial3d(handle));
                    }
                } else if let Some(ref mut mats) = visuals.standard_materials {
                    let mat_handle = if let Some(existing) =
                        visuals.proc_cache.standard_materials.get(&mat_key)
                    {
                        existing.clone()
                    } else {
                        let handle = mats.add(build_standard_material(
                            meta,
                            window_glow,
                            &visuals.building_settings,
                        ));
                        visuals
                            .proc_cache
                            .standard_materials
                            .insert(mat_key, handle.clone());
                        if meta.surface == ProceduralSurfaceKind::Glazing && window_glow {
                            visuals
                                .proc_cache
                                .glazing_base_emissive
                                .insert(def.id.clone(), meta.emissive);
                        }
                        handle
                    };
                    child_cmd.insert(MeshMaterial3d(mat_handle));
                }

                let child_id = child_cmd.id();
                if first_spawned.is_none() {
                    first_spawned = Some(child_id);
                }
            }

            if norm_tf.is_some() {
                Some(parent_entity)
            } else {
                first_spawned
            }
        }
    }
}

fn contact_shadow_radius(def: &ModelAssetDef) -> f32 {
    let base = match def.collider {
        ColliderSpec::Capsule { radius, .. } => radius * 1.15,
        ColliderSpec::Cylinder { radius, .. } => radius * 1.10,
        ColliderSpec::Sphere { radius } => radius,
        ColliderSpec::Cuboid { half_extents } => half_extents[0].hypot(half_extents[2]) * 0.65,
        ColliderSpec::None | ColliderSpec::Trimesh => {
            if let Some(ModelVisualSource::Procedural(spec @ ProceduralModelSpec::Actor(_))) =
                def.visual_source()
            {
                match spec.recommended_collider() {
                    ColliderSpec::Capsule { radius, .. } => radius * 1.15,
                    _ => 0.45,
                }
            } else {
                0.45
            }
        }
    };
    base.max(0.28)
}

fn spawn_contact_shadow_disc(
    commands: &mut Commands,
    root_entity: Entity,
    def: &ModelAssetDef,
    visuals: &mut ModelVisualParams<'_>,
) {
    let (Some(meshes), Some(std_mats)) = (
        visuals.meshes.as_deref_mut(),
        visuals.standard_materials.as_deref_mut(),
    ) else {
        return;
    };
    let mesh = visuals.proc_cache.ensure_contact_shadow_mesh(meshes);
    let mat = visuals.proc_cache.ensure_contact_shadow_material(std_mats);
    let radius = contact_shadow_radius(def);
    commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(mat),
        Transform {
            translation: Vec3::new(0.0, 0.02, 0.0),
            rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            scale: Vec3::splat(radius),
        },
        Visibility::default(),
        NotShadowCaster,
        ChildOf(root_entity),
    ));
}

fn build_actor_material(
    meta: ProcSubMeshMeta,
    is_cloth_sheet: bool,
    ground_weathering: f32,
    building_settings: &BuildingSettings,
) -> ActorSurfaceMaterial {
    let default_cull = StandardMaterial::default().cull_mode;
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: linear_color(meta.base_color),
            perceptual_roughness: meta.roughness.clamp(0.04, 1.0),
            metallic: meta.metallic.clamp(0.0, 1.0),
            emissive: linear_emissive(meta.emissive, 1.0),
            cull_mode: if is_cloth_sheet { None } else { default_cull },
            double_sided: false,
            ..default()
        },
        extension: ActorSurfaceExtension {
            params: ActorSurfaceUniform {
                wind: WindFieldShaderUniform::default(),
                ground_weathering_color: srgb_array_to_linear_vec4(
                    building_settings.ground_weathering_color,
                ),
                surface_params: Vec4::new(
                    ground_weathering.clamp(0.0, 1.0),
                    building_settings.ground_weathering_height_m,
                    building_settings.snow_coverage,
                    0.0,
                ),
            },
        },
    }
}

/// Attaches either a `.glb` actor scene or a procedural articulated actor skeleton
/// onto `root_entity`, never inserting [`crate::session::Occluder`].
///
/// Spawns a grounded contact shadow disc at `y = 0.02` with [`NotShadowCaster`]
/// for both `.glb` and procedural actors when mesh and standard material stores exist.
/// For procedural actors, the bone [`Entity`] hierarchy, [`AvatarRig`], and
/// [`BoundActorSkeleton`] are always spawned even headlessly so equipment sockets
/// and procedural animations operate without a renderer.
pub fn attach_actor_visual(
    commands: &mut Commands,
    root_entity: Entity,
    def: &ModelAssetDef,
    variant_seed: u64,
    lod: ProcLod,
    visuals: &mut ModelVisualParams<'_>,
) -> Option<Entity> {
    let source = def.visual_source()?;
    spawn_contact_shadow_disc(commands, root_entity, def, visuals);

    match source {
        ModelVisualSource::Glb { path, scene_index } => {
            if let Some(server) = visuals.asset_server.as_deref() {
                let gltf_handle = visuals.glb_cache.load_gltf(server, path);
                let scene = visuals.glb_cache.load_scene(server, path, scene_index);
                commands
                    .entity(root_entity)
                    .insert(AvatarRig::from_def(def, gltf_handle));
                Some(attach_glb_model(commands, root_entity, def, scene))
            } else {
                commands
                    .entity(root_entity)
                    .insert(AvatarRig::from_def(def, Handle::default()));
                None
            }
        }
        ModelVisualSource::Procedural(ProceduralModelSpec::Actor(actor_spec)) => {
            let variant_count = actor_spec.variant_count.max(1);
            let variant_index = if variant_count > 1 {
                (variant_seed % u64::from(variant_count)) as u8
            } else {
                0
            };

            let custom_template = if let BodyPlan::Biped(ref b) = actor_spec.body_plan
                && let Some(ref rel_path) = b.template_path
            {
                visuals.load_campaign_ahmt(rel_path)
            } else {
                None
            };
            let rig = build_actor_rig_with_template(
                actor_spec,
                variant_index,
                lod,
                custom_template.as_deref(),
            );
            let sockets = def.resolved_sockets();
            commands
                .entity(root_entity)
                .insert(AvatarRig::from_procedural(def, sockets));

            let norm_tf = glb_normalization_transform(def);
            let hierarchy_parent = if let Some(tf) = norm_tf {
                commands
                    .spawn((
                        GlbModelNode,
                        tf,
                        Visibility::default(),
                        ChildOf(root_entity),
                    ))
                    .id()
            } else {
                root_entity
            };

            let has_render_assets = visuals.meshes.is_some() && visuals.actor_materials.is_some();
            let mut bone_entities: Vec<Entity> = Vec::with_capacity(rig.bones.len());
            let mut bone_names: Vec<String> = Vec::with_capacity(rig.bones.len());
            let mut bones_map: BTreeMap<String, (Entity, Transform)> = BTreeMap::new();

            for (bone_idx, bone) in rig.bones.iter().enumerate() {
                let parent_entity = bone
                    .parent
                    .and_then(|idx| bone_entities.get(idx).copied())
                    .unwrap_or(hierarchy_parent);
                let rest = Transform {
                    translation: bone.rest_translation,
                    rotation: bone.rest_rotation,
                    scale: Vec3::ONE,
                };
                let bone_entity = commands
                    .spawn((
                        Name::new(bone.name.clone()),
                        rest,
                        Visibility::default(),
                        ChildOf(parent_entity),
                    ))
                    .id();
                bone_entities.push(bone_entity);
                bone_names.push(bone.name.clone());
                bones_map.insert(bone.name.clone(), (bone_entity, rest));

                if has_render_assets {
                    for submesh in &bone.mesh.submeshes {
                        if submesh.indices.is_empty() {
                            continue;
                        }
                        let meta = ProcSubMeshMeta::from_submesh(submesh);
                        let is_cloth_sheet = submesh.wind_weights.iter().any(|w| w[1] > 0.01);

                        let mesh_key = (def.id.clone(), variant_index, lod, bone_idx, meta.surface);
                        let mesh_handle = if let Some(existing) =
                            visuals.proc_cache.actor_meshes.get(&mesh_key)
                        {
                            existing.clone()
                        } else if let Some(ref mut meshes) = visuals.meshes {
                            let handle = meshes.add(build_bevy_mesh_from_submesh(submesh));
                            visuals
                                .proc_cache
                                .actor_meshes
                                .insert(mesh_key, handle.clone());
                            handle
                        } else {
                            continue;
                        };

                        let mat_key = (def.id.clone(), meta.surface, is_cloth_sheet);
                        let mat_handle = if let Some(existing) =
                            visuals.proc_cache.actor_materials.get(&mat_key)
                        {
                            existing.clone()
                        } else if let Some(ref mut actor_mats) = visuals.actor_materials {
                            let handle = actor_mats.add(build_actor_material(
                                meta,
                                is_cloth_sheet,
                                actor_spec.ground_weathering,
                                &visuals.building_settings,
                            ));
                            visuals
                                .proc_cache
                                .actor_materials
                                .insert(mat_key, handle.clone());
                            handle
                        } else {
                            continue;
                        };

                        commands.spawn((
                            Mesh3d(mesh_handle),
                            MeshMaterial3d(mat_handle),
                            Transform::IDENTITY,
                            Visibility::default(),
                            ChildOf(bone_entity),
                        ));
                    }
                }
            }

            let ibm_handle: Option<Handle<SkinnedMeshInverseBindposes>> =
                if let Some(ref mut ibm_assets) = visuals.inverse_bind_poses {
                    let ibm_key = (def.id.clone(), variant_index, lod);
                    if let Some(existing) = visuals.proc_cache.inverse_bind_poses.get(&ibm_key) {
                        Some(existing.clone())
                    } else {
                        let ibms = if !rig.inverse_bind_poses.is_empty() {
                            rig.inverse_bind_poses.clone()
                        } else {
                            compute_rest_inverse_bind_poses(&rig.bones)
                        };
                        let handle = ibm_assets.add(SkinnedMeshInverseBindposes::from(ibms));
                        visuals
                            .proc_cache
                            .inverse_bind_poses
                            .insert(ibm_key, handle.clone());
                        Some(handle)
                    }
                } else {
                    None
                };

            let mut body_mesh_entities = Vec::new();
            if has_render_assets
                && let Some(ref skinned_obj) = rig.skinned_mesh
                && let Some(ref ibm_handle) = ibm_handle
            {
                for submesh in &skinned_obj.submeshes {
                    if submesh.indices.is_empty() || !submesh.is_skinned() {
                        continue;
                    }
                    let meta = ProcSubMeshMeta::from_submesh(submesh);
                    let mesh_key = (def.id.clone(), variant_index, lod, meta.surface);
                    let mesh_handle = if let Some(existing) =
                        visuals.proc_cache.skinned_actor_meshes.get(&mesh_key)
                    {
                        existing.clone()
                    } else if let Some(ref mut meshes) = visuals.meshes {
                        let handle = meshes.add(build_bevy_mesh_from_submesh(submesh));
                        visuals
                            .proc_cache
                            .skinned_actor_meshes
                            .insert(mesh_key, handle.clone());
                        handle
                    } else {
                        continue;
                    };

                    let mat_key = (def.id.clone(), meta.surface, false);
                    let mat_handle =
                        if let Some(existing) = visuals.proc_cache.actor_materials.get(&mat_key) {
                            existing.clone()
                        } else if let Some(ref mut actor_mats) = visuals.actor_materials {
                            let handle = actor_mats.add(build_actor_material(
                                meta,
                                false,
                                actor_spec.ground_weathering,
                                &visuals.building_settings,
                            ));
                            visuals
                                .proc_cache
                                .actor_materials
                                .insert(mat_key, handle.clone());
                            handle
                        } else {
                            continue;
                        };

                    let ent = commands
                        .spawn((
                            Mesh3d(mesh_handle),
                            MeshMaterial3d(mat_handle),
                            SkinnedMesh {
                                inverse_bindposes: ibm_handle.clone(),
                                joints: bone_entities.clone(),
                            },
                            Transform::IDENTITY,
                            Visibility::default(),
                            ChildOf(hierarchy_parent),
                        ))
                        .id();
                    body_mesh_entities.push(ent);
                }
            }

            let effective_seed = acrux_terrain::procgen::MeshBuilder::derive_variant_seed(
                actor_spec.seed,
                variant_index,
            );
            commands.entity(root_entity).insert(BoundActorSkeleton {
                body_plan: actor_spec.body_plan.clone(),
                bones: bones_map,
                hierarchy_parent,
                joint_entities: bone_entities.clone(),
                joint_names: bone_names,
                inverse_bind_poses: ibm_handle,
                variant_seed: effective_seed,
                ground_weathering: actor_spec.ground_weathering,
                trim_material: actor_spec.trim.clone(),
                actor_spec: Some(actor_spec.clone()),
                body_mesh_entities,
                body_coverage: BodyCoverageMask::default(),
                head_bounds: rig.head_bounds,
                phase: 0.0,
                last_action: AnimationAction::Idle,
                one_shot_t: 0.0,
            });

            if norm_tf.is_some() {
                Some(hierarchy_parent)
            } else {
                bone_entities.first().copied()
            }
        }
        ModelVisualSource::Ahmt { .. } | ModelVisualSource::Procedural(_) => None,
    }
}

fn compute_rest_inverse_bind_poses(bones: &[acrux_terrain::BoneNodeSpec]) -> Vec<Mat4> {
    let mut world = vec![Mat4::IDENTITY; bones.len()];
    for (i, bone) in bones.iter().enumerate() {
        let local = Mat4::from_rotation_translation(bone.rest_rotation, bone.rest_translation);
        world[i] = if let Some(parent) = bone.parent
            && parent < i
        {
            world[parent] * local
        } else {
            local
        };
    }
    world.into_iter().map(|m| m.inverse()).collect()
}

/// Attaches a campaign-loaded skinned `.ahmt` armor/gear asset onto a living
/// [`BoundActorSkeleton`], deforming it to match the wearer's [`BipedSpec`] proportions
/// and binding its [`SkinnedMesh`] to the wearer's live bone entities.
///
/// Always spawns the parent [`SocketAttachment`] entity (even headlessly) so equipment
/// lifecycle tracking and unequipping work identically with or without a renderer.
pub fn attach_skinned_ahmt_gear(
    commands: &mut Commands,
    skel: &BoundActorSkeleton,
    item_def: &ModelAssetDef,
    ahmt_path: &str,
    socket: EquipmentSocket,
    visuals: &mut ModelVisualParams<'_>,
) -> Option<Entity> {
    let gear_template = visuals.load_campaign_ahmt(ahmt_path)?;
    attach_skinned_gear_from_data(
        commands,
        skel,
        item_def,
        &gear_template,
        &skel.trim_material,
        socket,
        visuals,
    )
}

/// Attaches a built-in (or campaign-overridden) skinned [`ProceduralGearSpec`]
/// garment/armor onto a living [`BoundActorSkeleton`], deforming it to match the
/// wearer's [`BipedSpec`] and tinting it with [`ProceduralGearSpec::primary`].
///
/// Tight second-skin templates (`FemaleLeatherPants`, `LeatherBoots`, `ThighHighBoots`,
/// `LeatherGloves`) derive directly from the wearer's own humanoid mesh so they fit
/// every build with 1:1 shared bone weights unless overridden via `template_path`.
pub fn attach_skinned_procedural_gear(
    commands: &mut Commands,
    skel: &BoundActorSkeleton,
    item_def: &ModelAssetDef,
    gear_spec: &ProceduralGearSpec,
    socket: EquipmentSocket,
    visuals: &mut ModelVisualParams<'_>,
) -> Option<Entity> {
    if gear_spec.template_path.is_none()
        && uses_second_skin_generator(gear_spec.template)
        && let BodyPlan::Biped(ref biped) = skel.body_plan
        && let Some(gear_obj) = build_second_skin_gear_mesh(
            gear_spec.template,
            biped,
            skel.variant_seed,
            ProcLod::Lod0,
            &skel.joint_names,
            &gear_spec.primary,
            &gear_spec.trim,
        )
    {
        return Some(spawn_skinned_gear_object(
            commands, skel, item_def, &gear_obj, socket, visuals,
        ));
    }
    let custom = gear_spec
        .template_path
        .as_deref()
        .and_then(|p| visuals.load_campaign_ahmt(p));
    let template = custom
        .as_deref()
        .or_else(|| load_builtin_gear_template(gear_spec.template))?;
    attach_skinned_gear_from_data(
        commands,
        skel,
        item_def,
        template,
        &gear_spec.primary,
        socket,
        visuals,
    )
}

/// Rebuilds an actor's skinned base body submeshes whenever [`BodyCoverageMask`]
/// changes so bare-body triangles hidden under tight armor/boots/pants/gloves are
/// culled and waist/ankle relief bumps are suppressed without respawning the skeleton.
pub fn refresh_actor_body_coverage(
    commands: &mut Commands,
    skel: &mut BoundActorSkeleton,
    new_mask: BodyCoverageMask,
    visuals: &mut ModelVisualParams<'_>,
) {
    if skel.body_coverage == new_mask {
        return;
    }
    skel.body_coverage = new_mask;

    let Some(ref actor_spec) = skel.actor_spec else {
        return;
    };
    let BodyPlan::Biped(ref biped) = skel.body_plan else {
        return;
    };
    let Some(ref ibm_handle) = skel.inverse_bind_poses else {
        return;
    };
    if visuals.meshes.is_none() || visuals.actor_materials.is_none() {
        return;
    }
    let Some(body_obj) = build_masked_biped_body_mesh(
        actor_spec,
        biped,
        skel.variant_seed,
        ProcLod::Lod0,
        &skel.joint_names,
        new_mask,
    ) else {
        return;
    };

    for old in skel.body_mesh_entities.drain(..) {
        commands.entity(old).try_despawn();
    }
    for submesh in &body_obj.submeshes {
        if submesh.indices.is_empty() || !submesh.is_skinned() {
            continue;
        }
        let meta = ProcSubMeshMeta::from_submesh(submesh);
        let Some(ref mut meshes) = visuals.meshes else {
            continue;
        };
        let mesh_handle = meshes.add(build_bevy_mesh_from_submesh(submesh));
        let Some(ref mut actor_mats) = visuals.actor_materials else {
            continue;
        };
        let mat_handle = actor_mats.add(build_actor_material(
            meta,
            false,
            skel.ground_weathering,
            &visuals.building_settings,
        ));
        let ent = commands
            .spawn((
                Mesh3d(mesh_handle),
                MeshMaterial3d(mat_handle),
                SkinnedMesh {
                    inverse_bindposes: ibm_handle.clone(),
                    joints: skel.joint_entities.clone(),
                },
                Transform::IDENTITY,
                Visibility::default(),
                ChildOf(skel.hierarchy_parent),
            ))
            .id();
        skel.body_mesh_entities.push(ent);
    }
}

fn attach_skinned_gear_from_data(
    commands: &mut Commands,
    skel: &BoundActorSkeleton,
    item_def: &ModelAssetDef,
    gear_template: &HumanoidTemplateData,
    material: &ActorMaterialSpec,
    socket: EquipmentSocket,
    visuals: &mut ModelVisualParams<'_>,
) -> Option<Entity> {
    let BodyPlan::Biped(ref biped) = skel.body_plan else {
        return None;
    };
    let gear_obj = build_skinned_gear_mesh(
        gear_template,
        biped,
        skel.variant_seed,
        ProcLod::Lod0,
        &skel.joint_names,
        material,
    );
    Some(spawn_skinned_gear_object(
        commands, skel, item_def, &gear_obj, socket, visuals,
    ))
}

fn spawn_skinned_gear_object(
    commands: &mut Commands,
    skel: &BoundActorSkeleton,
    item_def: &ModelAssetDef,
    gear_obj: &ProcObjectMesh,
    socket: EquipmentSocket,
    visuals: &mut ModelVisualParams<'_>,
) -> Entity {
    let attachment_entity = commands
        .spawn((
            SocketAttachment {
                socket,
                model_id: item_def.id.clone(),
            },
            Transform::IDENTITY,
            Visibility::default(),
            ChildOf(skel.hierarchy_parent),
        ))
        .id();

    let Some(ref ibm_handle) = skel.inverse_bind_poses else {
        return attachment_entity;
    };
    if visuals.meshes.is_none() || visuals.actor_materials.is_none() {
        return attachment_entity;
    }

    for submesh in &gear_obj.submeshes {
        if submesh.indices.is_empty() || !submesh.is_skinned() {
            continue;
        }
        let meta = ProcSubMeshMeta::from_submesh(submesh);
        let Some(ref mut meshes) = visuals.meshes else {
            continue;
        };
        let mesh_handle = meshes.add(build_bevy_mesh_from_submesh(submesh));
        let Some(ref mut actor_mats) = visuals.actor_materials else {
            continue;
        };
        let mat_handle = actor_mats.add(build_actor_material(
            meta,
            false,
            skel.ground_weathering,
            &visuals.building_settings,
        ));
        commands.spawn((
            Mesh3d(mesh_handle),
            MeshMaterial3d(mat_handle),
            SkinnedMesh {
                inverse_bindposes: ibm_handle.clone(),
                joints: skel.joint_entities.clone(),
            },
            Transform::IDENTITY,
            Visibility::default(),
            ChildOf(attachment_entity),
        ));
    }

    attachment_entity
}

/// Synchronizes live [`WindSettings`], [`TreeSettings`], and [`BuildingSettings`] into
/// cached procedural material uniforms whenever those resources or the cache change.
pub fn sync_procedural_materials(
    wind: Res<WindSettings>,
    tree_settings: Res<TreeSettings>,
    building_settings: Res<BuildingSettings>,
    proc_cache: Res<ProceduralModelCache>,
    mut foliage_materials: Option<ResMut<Assets<FoliageWindMaterial>>>,
    mut building_materials: Option<ResMut<Assets<BuildingWeatheringMaterial>>>,
    mut standard_materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    if (wind.is_changed() || tree_settings.is_changed() || proc_cache.is_changed())
        && let Some(ref mut mats) = foliage_materials
    {
        let wind_uniform = WindFieldShaderUniform::from_field(wind.to_uniform());
        let canopy_tint = srgb_array_to_linear_vec4(tree_settings.canopy_tint);
        for ((_, surface), handle) in &proc_cache.foliage_materials {
            let Some(mut mat) = mats.get_mut(handle) else {
                continue;
            };
            mat.extension.params.wind = wind_uniform;
            if *surface == ProceduralSurfaceKind::Foliage {
                mat.base.alpha_mode = AlphaMode::Mask(tree_settings.alpha_cutoff);
                mat.extension.params.foliage_params = Vec4::new(
                    tree_settings.trunk_sway_scale,
                    tree_settings.leaf_flutter_scale,
                    tree_settings.sun_translucency,
                    tree_settings.crown_ao_strength,
                );
                mat.extension.params.canopy_tint = canopy_tint;
            } else {
                mat.base.alpha_mode = AlphaMode::Opaque;
                mat.extension.params.foliage_params =
                    Vec4::new(tree_settings.trunk_sway_scale, 0.0, 0.0, 0.0);
                mat.extension.params.canopy_tint = Vec4::ONE;
            }
        }
    }

    if building_settings.is_changed() || proc_cache.is_changed() {
        if let Some(ref mut mats) = building_materials {
            let ground_color = srgb_array_to_linear_vec4(building_settings.ground_weathering_color);
            let weather_params = Vec4::new(
                building_settings.weathering,
                building_settings.ground_weathering_height_m,
                building_settings.snow_coverage,
                0.0,
            );
            for ((_, surface), handle) in &proc_cache.building_materials {
                let Some(mut mat) = mats.get_mut(handle) else {
                    continue;
                };
                mat.extension.params.ground_weathering_color = ground_color;
                mat.extension.params.weather_params = weather_params;
                mat.extension.params.surface_tint =
                    building_surface_tint(*surface, &building_settings);
            }
        }
        if let Some(ref mut std_mats) = standard_materials {
            let glow = building_settings.window_glow_intensity.max(0.0);
            for (model_id, base_emissive) in &proc_cache.glazing_base_emissive {
                let key = (model_id.clone(), ProceduralSurfaceKind::Glazing);
                let Some(handle) = proc_cache.standard_materials.get(&key) else {
                    continue;
                };
                let Some(mut mat) = std_mats.get_mut(handle) else {
                    continue;
                };
                mat.emissive = linear_emissive(*base_emissive, glow);
            }
        }
    }
}

/// Plugin initializing [`ProceduralModelCache`] and registering [`sync_procedural_materials`].
///
/// Safe to add in headless [`MinimalPlugins`] applications.
pub struct ProceduralModelPlugin;

impl Plugin for ProceduralModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProceduralModelCache>();
        app.add_systems(PreUpdate, sync_campaign_asset_root);
        app.add_systems(Update, sync_procedural_materials);
    }
}

/// Copies the active campaign's root directory into [`ProceduralModelCache`] so
/// systems using [`ModelVisualParams`] can load campaign-relative `.ahmt` files
/// without aliasing mutable [`ActiveCampaign`] access.
pub fn sync_campaign_asset_root(
    campaign: Option<Res<ActiveCampaign>>,
    mut cache: ResMut<ProceduralModelCache>,
) {
    if let Some(campaign) = campaign
        && cache.campaign_root.as_deref() != Some(campaign.database.campaign_root.as_path())
    {
        cache.campaign_root = Some(campaign.database.campaign_root.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::models::{AnimationClips, ColliderSpec, ModelSockets};
    use acrux_domain::procedural::ProceduralTreeSpec;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::world_serialization::WorldAssetRoot;

    fn sample_tree_def(id_str: &str, glb_path: &str) -> ModelAssetDef {
        let Ok(id) = ContentId::new(id_str) else {
            panic!("valid model id");
        };
        ModelAssetDef {
            id,
            glb_path: glb_path.to_string(),
            ahmt_path: String::new(),
            procedural: Some(ProceduralModelSpec::Tree(ProceduralTreeSpec::default())),
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::None,
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        }
    }

    #[test]
    fn test_attach_model_visual_glb_override_double_sided_off_and_headless_safety() {
        // 1. Headless app without Assets<Mesh>/Assets<StandardMaterial> skips procedural safely.
        let mut headless = App::new();
        headless.add_plugins((MinimalPlugins, ProceduralModelPlugin));
        headless.init_resource::<GlbHandleCache>();
        headless.init_resource::<TreeSettings>();
        headless.init_resource::<BuildingSettings>();
        headless.init_resource::<WindSettings>();

        let proc_def = sample_tree_def("proc_oak", "");
        let headless_root = headless.world_mut().spawn_empty().id();
        let headless_out = headless.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_model_visual(
                    &mut commands,
                    headless_root,
                    &proc_def,
                    7,
                    ProcLod::Lod0,
                    &mut visuals,
                )
            },
        );
        assert_eq!(headless_out.ok().flatten(), None);

        // 2. Verify Foliage material builder disables double_sided and cull_mode.
        let leaf_meta = ProcSubMeshMeta {
            surface: ProceduralSurfaceKind::Foliage,
            base_color: [1.0, 1.0, 1.0, 1.0],
            roughness: 0.85,
            metallic: 0.0,
            emissive: [0.0; 4],
        };
        let tree_settings = TreeSettings::default();
        let leaf_mat = build_foliage_material(leaf_meta, None, &tree_settings);
        assert!(leaf_mat.base.cull_mode.is_none());
        assert!(!leaf_mat.base.double_sided);
        assert!(matches!(
            leaf_mat.base.alpha_mode,
            AlphaMode::Mask(cutoff) if (cutoff - tree_settings.alpha_cutoff).abs() < 1e-6
        ));

        // 3. Mock render asset stores: verify .glb override precedence and procedural leaf material.
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ProceduralModelPlugin,
        ));
        app.init_resource::<GlbHandleCache>();
        app.init_resource::<TreeSettings>();
        app.init_resource::<BuildingSettings>();
        app.init_resource::<WindSettings>();
        app.init_asset::<WorldAsset>();
        app.init_asset::<Mesh>();
        app.init_asset::<Image>();
        app.init_asset::<StandardMaterial>();
        app.init_asset::<FoliageWindMaterial>();
        app.init_asset::<BuildingWeatheringMaterial>();

        let glb_def = sample_tree_def("override_oak", "assets/models/oak.glb");
        let glb_root = app.world_mut().spawn_empty().id();
        let glb_out = app.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_model_visual(
                    &mut commands,
                    glb_root,
                    &glb_def,
                    3,
                    ProcLod::Lod0,
                    &mut visuals,
                )
            },
        );
        assert_eq!(glb_out.ok().flatten(), Some(glb_root));
        assert!(app.world().get::<WorldAssetRoot>(glb_root).is_some());
        assert!(
            app.world()
                .resource::<ProceduralModelCache>()
                .meshes
                .is_empty(),
            ".glb override must not generate procedural meshes"
        );

        let proc_def2 = sample_tree_def("proc_oak_render", "");
        let proc_root = app.world_mut().spawn_empty().id();
        let proc_out = app
            .world_mut()
            .run_system_once(
                move |mut commands: Commands, mut visuals: ModelVisualParams| {
                    attach_model_visual(
                        &mut commands,
                        proc_root,
                        &proc_def2,
                        5,
                        ProcLod::Lod0,
                        &mut visuals,
                    )
                },
            )
            .ok()
            .flatten();

        if proc_out.is_some() {
            let cache = app.world().resource::<ProceduralModelCache>();
            let mats = app.world().resource::<Assets<FoliageWindMaterial>>();
            for ((_, surface), handle) in &cache.foliage_materials {
                if *surface == ProceduralSurfaceKind::Foliage {
                    let Some(mat) = mats.get(handle) else {
                        panic!("cached foliage material must exist in Assets");
                    };
                    assert!(mat.base.cull_mode.is_none());
                    assert!(!mat.base.double_sided);
                }
            }
        }
    }

    #[test]
    fn test_building_material_synthesis_and_live_sync() {
        let wall_tint = [0.8, 0.7, 0.6, 1.0];
        let roof_tint = [0.3, 0.4, 0.5, 1.0];
        let ground_color = [0.1, 0.25, 0.08, 1.0];
        let settings = BuildingSettings {
            enabled: true,
            wall_tint,
            roof_tint,
            weathering: 0.65,
            ground_weathering_color: ground_color,
            ground_weathering_height_m: 1.25,
            snow_coverage: 0.4,
            foundation_overgrowth: 1.0,
            window_glow_intensity: 2.0,
            lod1_distance_chunks: 3,
            cast_shadows: true,
        };

        let tint_cases = [
            (
                ProceduralSurfaceKind::StructuralWall,
                srgb_array_to_linear_vec4(wall_tint),
            ),
            (
                ProceduralSurfaceKind::Roof,
                srgb_array_to_linear_vec4(roof_tint),
            ),
            (ProceduralSurfaceKind::Trim, Vec4::ONE),
            (ProceduralSurfaceKind::Foundation, Vec4::ONE),
            (ProceduralSurfaceKind::Metal, Vec4::ONE),
        ];
        for (surface, expected_tint) in tint_cases {
            let meta = ProcSubMeshMeta {
                surface,
                base_color: [0.5, 0.5, 0.5, 1.0],
                roughness: 0.42,
                metallic: 0.8,
                emissive: [0.0; 4],
            };
            let mat = build_building_material(meta, &settings);
            assert!((mat.base.perceptual_roughness - 0.42).abs() < 1e-6);
            assert!((mat.base.metallic - 0.8).abs() < 1e-6);
            assert_eq!(mat.extension.params.surface_tint, expected_tint);
            assert_eq!(
                mat.extension.params.ground_weathering_color,
                srgb_array_to_linear_vec4(ground_color)
            );
            assert_eq!(
                mat.extension.params.weather_params,
                Vec4::new(0.65, 1.25, 0.4, 0.0)
            );
        }

        let glazing_meta = ProcSubMeshMeta {
            surface: ProceduralSurfaceKind::Glazing,
            base_color: [0.2, 0.3, 0.4, 1.0],
            roughness: 0.12,
            metallic: 0.1,
            emissive: [1.0, 0.5, 0.25, 1.0],
        };
        let lit = build_standard_material(glazing_meta, true, &settings);
        let unlit = build_standard_material(glazing_meta, false, &settings);
        assert_eq!(lit.emissive, LinearRgba::new(2.0, 1.0, 0.5, 1.0));
        assert_eq!(unlit.emissive, LinearRgba::new(0.0, 0.0, 0.0, 1.0));

        // Live uniform sync updates building weathering AND glazing emissive across zero -> non-zero.
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ProceduralModelPlugin,
        ));
        app.init_resource::<WindSettings>();
        app.init_resource::<TreeSettings>();
        app.insert_resource(settings.clone());
        app.init_asset::<StandardMaterial>();
        app.init_asset::<FoliageWindMaterial>();
        app.init_asset::<BuildingWeatheringMaterial>();

        let Ok(lit_id) = ContentId::new("lit_hall") else {
            panic!("valid id");
        };
        let Ok(unlit_id) = ContentId::new("unlit_hall") else {
            panic!("valid id");
        };
        let wall_handle = app
            .world_mut()
            .resource_mut::<Assets<BuildingWeatheringMaterial>>()
            .add(build_building_material(
                ProcSubMeshMeta {
                    surface: ProceduralSurfaceKind::StructuralWall,
                    base_color: [0.5, 0.5, 0.5, 1.0],
                    roughness: 0.8,
                    metallic: 0.0,
                    emissive: [0.0; 4],
                },
                &settings,
            ));
        let lit_handle = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(lit);
        let unlit_handle = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(unlit);
        {
            let mut cache = app.world_mut().resource_mut::<ProceduralModelCache>();
            cache.building_materials.insert(
                (lit_id.clone(), ProceduralSurfaceKind::StructuralWall),
                wall_handle.clone(),
            );
            cache.standard_materials.insert(
                (lit_id.clone(), ProceduralSurfaceKind::Glazing),
                lit_handle.clone(),
            );
            cache
                .glazing_base_emissive
                .insert(lit_id.clone(), glazing_meta.emissive);
            cache.standard_materials.insert(
                (unlit_id.clone(), ProceduralSurfaceKind::Glazing),
                unlit_handle.clone(),
            );
        }

        // First drop glow to 0.0 and adjust weathering/snow.
        {
            let mut bs = app.world_mut().resource_mut::<BuildingSettings>();
            bs.window_glow_intensity = 0.0;
            bs.weathering = 0.9;
            bs.snow_coverage = 0.75;
            bs.wall_tint = [0.2, 0.2, 0.2, 1.0];
        }
        app.update();
        {
            let b_mats = app.world().resource::<Assets<BuildingWeatheringMaterial>>();
            let Some(wall) = b_mats.get(&wall_handle) else {
                panic!("wall material missing");
            };
            assert_eq!(
                wall.extension.params.weather_params,
                Vec4::new(0.9, 1.25, 0.75, 0.0)
            );
            assert_eq!(
                wall.extension.params.surface_tint,
                srgb_array_to_linear_vec4([0.2, 0.2, 0.2, 1.0])
            );
            let s_mats = app.world().resource::<Assets<StandardMaterial>>();
            let Some(lit_mat) = s_mats.get(&lit_handle) else {
                panic!("lit glazing missing");
            };
            assert_eq!(lit_mat.emissive, LinearRgba::new(0.0, 0.0, 0.0, 1.0));
        }

        // Raise glow back to 3.0; base emissive must be restored from cache, unlit stays dark.
        app.world_mut()
            .resource_mut::<BuildingSettings>()
            .window_glow_intensity = 3.0;
        app.update();
        let s_mats = app.world().resource::<Assets<StandardMaterial>>();
        let Some(lit_mat) = s_mats.get(&lit_handle) else {
            panic!("lit glazing missing");
        };
        let Some(unlit_mat) = s_mats.get(&unlit_handle) else {
            panic!("unlit glazing missing");
        };
        assert_eq!(lit_mat.emissive, LinearRgba::new(3.0, 1.5, 0.75, 1.0));
        assert_eq!(unlit_mat.emissive, LinearRgba::new(0.0, 0.0, 0.0, 1.0));

        // Deterministic FNV-1a seed stability.
        assert_eq!(
            stable_variant_seed("gatehouse", 1),
            stable_variant_seed("gatehouse", 1)
        );
        assert_ne!(
            stable_variant_seed("gatehouse", 0),
            stable_variant_seed("gatehouse", 1)
        );
        assert_ne!(
            stable_variant_seed("gatehouse", 0),
            stable_variant_seed("barracks", 0)
        );
    }

    #[test]
    fn test_attach_actor_visual_with_skinned_template_spawns_skinned_mesh_and_joints() {
        use acrux_domain::procedural::{
            BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec,
        };

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            crate::gltf_avatar::GltfAvatarPlugin,
            ProceduralModelPlugin,
        ));
        app.init_resource::<WindSettings>();
        app.init_asset::<Mesh>();
        app.init_asset::<StandardMaterial>();
        app.init_asset::<ActorSurfaceMaterial>();
        app.init_asset::<SkinnedMeshInverseBindposes>();

        let Ok(id) = ContentId::new("female_ranger") else {
            panic!("valid id");
        };
        let def = ModelAssetDef {
            id: id.clone(),
            glb_path: String::new(),
            ahmt_path: String::new(),
            procedural: Some(ProceduralModelSpec::Actor(ProceduralActorSpec {
                body_plan: BodyPlan::Biped(BipedSpec {
                    template: HumanoidTemplate::FemaleRegular,
                    height_m: 1.76,
                    ..BipedSpec::default()
                }),
                ..ProceduralActorSpec::default()
            })),
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::Capsule {
                radius: 0.35,
                height: 1.06,
            },
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        };

        let root = app
            .world_mut()
            .spawn((Transform::default(), Visibility::default()))
            .id();
        let attached = app.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_actor_visual(&mut commands, root, &def, 0, ProcLod::Lod0, &mut visuals)
            },
        );
        assert!(attached.ok().flatten().is_some());
        app.update();

        let mut skinned_count = 0_usize;
        let mut q = app.world_mut().query::<(&Mesh3d, &SkinnedMesh)>();
        let mesh_handles: Vec<(Handle<Mesh>, usize)> = q
            .iter(app.world())
            .map(|(m, s)| (m.0.clone(), s.joints.len()))
            .collect();
        let meshes = app.world().resource::<Assets<Mesh>>();
        for (handle, joint_len) in mesh_handles {
            assert_eq!(joint_len, 19);
            let Some(mesh) = meshes.get(&handle) else {
                panic!("skinned mesh handle must resolve");
            };
            assert!(mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX).is_some());
            assert!(mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT).is_some());
            skinned_count += 1;
        }
        assert_eq!(
            skinned_count, 3,
            "expected Primary, Secondary, and Trim skinned submeshes"
        );

        let cache = app.world().resource::<ProceduralModelCache>();
        assert_eq!(cache.skinned_actor_meshes.len(), 3);
        assert_eq!(cache.inverse_bind_poses.len(), 1);
    }

    #[test]
    fn test_campaign_ahmt_body_and_skinned_armor_equipment_lifecycle() {
        use crate::gltf_avatar::{AvatarEquipment, ModelDatabaseResource, SocketAttachment};
        use acrux_domain::models::{EquipmentSocket, ModelDatabase};
        use acrux_domain::procedural::{BipedSpec, BodyPlan, ProceduralActorSpec};
        use std::path::PathBuf;

        let Ok(tmp) = tempfile::tempdir() else {
            panic!("failed to create tempdir");
        };
        let models_dir = tmp.path().join("assets").join("models");
        if let Err(err) = std::fs::create_dir_all(&models_dir) {
            panic!("failed to create models dir: {err}");
        }
        let sample_ahmt = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("acrux-terrain")
            .join("assets")
            .join("humanoid_templates")
            .join("female_regular.ahmt");
        let Ok(ahmt_bytes) = std::fs::read(&sample_ahmt) else {
            panic!("failed to read sample ahmt at {}", sample_ahmt.display());
        };
        if let Err(err) = std::fs::write(models_dir.join("custom_body.ahmt"), &ahmt_bytes) {
            panic!("failed to write custom_body.ahmt: {err}");
        }
        if let Err(err) = std::fs::write(models_dir.join("plate_cuirass.ahmt"), &ahmt_bytes) {
            panic!("failed to write plate_cuirass.ahmt: {err}");
        }

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            crate::gltf_avatar::GltfAvatarPlugin,
            ProceduralModelPlugin,
        ));
        app.init_resource::<WindSettings>();
        app.insert_resource(CampaignRootOverride(tmp.path().to_path_buf()));
        app.init_asset::<Mesh>();
        app.init_asset::<StandardMaterial>();
        app.init_asset::<ActorSurfaceMaterial>();
        app.init_asset::<SkinnedMeshInverseBindposes>();

        let Ok(actor_id) = ContentId::new("custom_hero") else {
            panic!("valid id");
        };
        let Ok(armor_id) = ContentId::new("plate_cuirass") else {
            panic!("valid id");
        };
        let actor_def = ModelAssetDef {
            id: actor_id.clone(),
            glb_path: String::new(),
            ahmt_path: String::new(),
            procedural: Some(ProceduralModelSpec::Actor(ProceduralActorSpec {
                body_plan: BodyPlan::Biped(BipedSpec {
                    template_path: Some("assets/models/custom_body.ahmt".to_string()),
                    height_m: 1.82,
                    ..BipedSpec::default()
                }),
                ..ProceduralActorSpec::default()
            })),
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::Capsule {
                radius: 0.35,
                height: 1.12,
            },
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        };
        let armor_def = ModelAssetDef {
            id: armor_id.clone(),
            glb_path: String::new(),
            ahmt_path: "assets/models/plate_cuirass.ahmt".to_string(),
            procedural: None,
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::None,
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        };

        let mut db = ModelDatabase::new();
        assert!(db.insert(actor_def.clone()).is_ok());
        assert!(db.insert(armor_def).is_ok());
        app.insert_resource(ModelDatabaseResource(db));

        let root = app
            .world_mut()
            .spawn((
                Transform::default(),
                Visibility::default(),
                AvatarEquipment::default(),
            ))
            .id();
        let attached = app.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_actor_visual(
                    &mut commands,
                    root,
                    &actor_def,
                    0,
                    ProcLod::Lod0,
                    &mut visuals,
                )
            },
        );
        assert!(attached.ok().flatten().is_some());
        app.update();

        let body_skinned = app
            .world_mut()
            .query::<&SkinnedMesh>()
            .iter(app.world())
            .count();
        assert_eq!(
            body_skinned, 3,
            "custom .ahmt body should spawn 3 skinned submeshes"
        );

        // Equip the campaign .ahmt armor into the chest slot.
        if let Some(mut eq) = app.world_mut().get_mut::<AvatarEquipment>(root) {
            eq.equipped.insert(EquipmentSocket::Chest, armor_id.clone());
        }
        app.update();

        let attachments: Vec<(EquipmentSocket, ContentId)> = app
            .world_mut()
            .query::<&SocketAttachment>()
            .iter(app.world())
            .map(|att| (att.socket.clone(), att.model_id.clone()))
            .collect();
        assert_eq!(attachments, vec![(EquipmentSocket::Chest, armor_id)]);

        let total_skinned: Vec<usize> = app
            .world_mut()
            .query::<&SkinnedMesh>()
            .iter(app.world())
            .map(|skinned| skinned.joints.len())
            .collect();
        assert_eq!(
            total_skinned,
            vec![19; 4],
            "body (3) + equipped .ahmt armor (1) should all bind to the 19 live skeleton joints"
        );

        // Unequip the armor and confirm only the armor attachments despawn.
        if let Some(mut eq) = app.world_mut().get_mut::<AvatarEquipment>(root) {
            eq.equipped.remove(&EquipmentSocket::Chest);
        }
        app.update();

        let remaining_attachments = app
            .world_mut()
            .query::<&SocketAttachment>()
            .iter(app.world())
            .count();
        assert_eq!(remaining_attachments, 0);
        let remaining_skinned = app
            .world_mut()
            .query::<&SkinnedMesh>()
            .iter(app.world())
            .count();
        assert_eq!(
            remaining_skinned, 3,
            "body skinned submeshes must remain after unequipping armor"
        );
    }
}
