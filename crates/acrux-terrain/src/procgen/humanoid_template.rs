// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Embedded skinned humanoid template loader and parametric biped deformer.
//!
//! Reads compact `.ahmt` binary templates baked by `scripts/bake_humanoid_template.py`,
//! deforms bind-pose vertices and canonical bones to match [`BipedSpec`] proportions,
//! recomputes smooth normals and inverse bind matrices, and splits anatomical material
//! zones into [`ProceduralSurfaceKind`] submeshes.

use crate::procgen::builder::{BoneNodeSpec, ProcLod, ProcObjectMesh, ProcSubMesh, value_noise_3d};
use acrux_domain::procedural::{
    ActorAttachment, ActorMaterialSpec, BipedSpec, GearTemplate, HumanoidTemplate, MaterialSlot,
    ProceduralActorSpec, ProceduralSurfaceKind,
};
use bevy_math::{Mat4, Quat, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::TAU;
use std::sync::OnceLock;
use thiserror::Error;

/// Body regions covered by equipped skinned armor or garments.
///
/// Used by [`build_masked_biped_body_mesh`] to cull hidden bare-body triangles
/// and suppress base-body ankle/waist relief bumps so form-fitting armor can sit
/// 2–5 mm off the body without poke-through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BodyCoverageMask {
    /// Hide core torso triangles covered by a fitted chest tunic or armor.
    pub hide_torso: bool,
    /// Hide upper/forearm sleeve triangles covered by a sleeved tunic or robe.
    pub hide_arms: bool,
    /// Hide hip/thigh/calf triangles covered by fitted pants.
    pub hide_legs: bool,
    /// Hide foot and lower-shin triangles covered by fitted boots.
    pub hide_feet: bool,
    /// Hide hand and distal wrist triangles covered by fitted gloves.
    pub hide_hands: bool,
    /// Suppress base-body waist trim bulge when a belt or tunic is worn.
    pub suppress_waist_relief: bool,
    /// Suppress base-body ankle trim bulge when boots or pants are worn.
    pub suppress_boot_relief: bool,
}

const AHMT_MAGIC: &[u8; 4] = b"AHMT";
const AHMT_VERSION: u32 = 1;

const ZONE_SKIN: u8 = 0;
const ZONE_UPPER_OUTFIT: u8 = 1;
const ZONE_LOWER_OUTFIT: u8 = 2;
const ZONE_BOOTS_TRIM: u8 = 3;

const LOWER_OUTFIT_SHADE: f32 = 0.80;

const FEMALE_REGULAR_BYTES: &[u8] =
    include_bytes!("../../assets/humanoid_templates/female_regular.ahmt");
const FEMALE_THIN_BYTES: &[u8] = include_bytes!("../../assets/humanoid_templates/female_thin.ahmt");
const FEMALE_BRUTE_BYTES: &[u8] =
    include_bytes!("../../assets/humanoid_templates/female_brute.ahmt");
const FEMALE_SHORT_BYTES: &[u8] =
    include_bytes!("../../assets/humanoid_templates/female_short.ahmt");
const FEMALE_STOUT_BYTES: &[u8] =
    include_bytes!("../../assets/humanoid_templates/female_stout.ahmt");
const MALE_REGULAR_BYTES: &[u8] =
    include_bytes!("../../assets/humanoid_templates/male_regular.ahmt");
const MALE_THIN_BYTES: &[u8] = include_bytes!("../../assets/humanoid_templates/male_thin.ahmt");
const MALE_BRUTE_BYTES: &[u8] = include_bytes!("../../assets/humanoid_templates/male_brute.ahmt");
const MALE_SHORT_BYTES: &[u8] = include_bytes!("../../assets/humanoid_templates/male_short.ahmt");
const MALE_STOUT_BYTES: &[u8] = include_bytes!("../../assets/humanoid_templates/male_stout.ahmt");

static FEMALE_REGULAR_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_THIN_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_BRUTE_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_SHORT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_STOUT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MALE_REGULAR_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MALE_THIN_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MALE_BRUTE_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MALE_SHORT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MALE_STOUT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();

/// Errors returned while decoding an `.ahmt` binary humanoid template.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum HumanoidTemplateError {
    /// Binary stream ended before all expected fields were read.
    #[error("unexpected end of .ahmt template stream at offset {offset}")]
    UnexpectedEof {
        /// Byte offset where the read failed.
        offset: usize,
    },
    /// Header magic did not equal `b"AHMT"`.
    #[error("invalid .ahmt magic bytes")]
    InvalidMagic,
    /// Unsupported binary format version.
    #[error("unsupported .ahmt format version {0}")]
    UnsupportedVersion(u32),
    /// Bone name was not valid UTF-8.
    #[error("invalid UTF-8 bone name in .ahmt template")]
    InvalidBoneName,
    /// Parent bone index violated topological ordering or bounds.
    #[error("invalid parent bone index {parent} for bone {bone}")]
    InvalidParentIndex {
        /// Child bone index.
        bone: usize,
        /// Parent index read from file.
        parent: i16,
    },
    /// Template contained zero bones or zero LOD meshes.
    #[error(".ahmt template must contain at least one bone and one LOD")]
    EmptyTemplate,
    /// Triangle index referenced an out-of-range vertex.
    #[error("triangle index {index} out of bounds for {vertex_count} vertices")]
    IndexOutOfBounds {
        /// Offending vertex index.
        index: u16,
        /// Available vertex count in the LOD.
        vertex_count: usize,
    },
}

/// One canonical bone record parsed from an `.ahmt` template.
#[derive(Debug, Clone)]
pub struct TemplateBone {
    /// Canonical Acrux bone name (e.g. `"hips"`, `"upper_arm_l"`).
    pub name: String,
    /// Parent bone index in [`HumanoidTemplateData::bones`], or `None` for `"root"`.
    pub parent: Option<usize>,
    /// Parent-local bind translation in unit-height coordinates.
    pub bind_translation: Vec3,
    /// Parent-local bind rotation matching the baked mesh pose (e.g. A-pose).
    pub bind_rotation: Quat,
    /// Parent-local standing neutral rest rotation used by procedural animation.
    pub rest_rotation: Quat,
}

/// One unit-height bind-pose vertex parsed from an `.ahmt` LOD table.
#[derive(Debug, Clone, Copy)]
pub struct TemplateVertex {
    /// Root-space bind position normalized to unit height (`y` in `0.0..=1.0`).
    pub position: Vec3,
    /// Unit outward vertex normal.
    pub normal: Vec3,
    /// Texture coordinates.
    pub uv: [f32; 2],
    /// Baked vertex ambient occlusion in `0.55..=1.0`.
    pub ao: f32,
    /// Anatomical zone id (`0` skin, `1` upper outfit, `2` lower outfit, `3` boots/trim).
    pub zone: u8,
    /// Up to 4 influencing bone indices into [`HumanoidTemplateData::bones`].
    pub joint_indices: [u16; 4],
    /// Normalized skinning weights aligned with `joint_indices`.
    pub joint_weights: [f32; 4],
}

/// One decimated LOD mesh stored inside an `.ahmt` template.
#[derive(Debug, Clone)]
pub struct TemplateLodMesh {
    /// Unit-height bind-pose vertices.
    pub vertices: Vec<TemplateVertex>,
    /// CCW triangle indices referencing `vertices`.
    pub indices: Vec<u16>,
}

/// Parsed `.ahmt` skinned humanoid base template.
#[derive(Debug, Clone)]
pub struct HumanoidTemplateData {
    /// Original un-normalized reference height of the source `.glb` in meters.
    pub ref_height_m: f32,
    /// Canonical topologically ordered bones.
    pub bones: Vec<TemplateBone>,
    /// Decimated LOD meshes (index 0 = LOD0, index 1 = LOD1).
    pub lods: Vec<TemplateLodMesh>,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], HumanoidTemplateError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(HumanoidTemplateError::UnexpectedEof { offset: self.pos })?;
        if end > self.bytes.len() {
            return Err(HumanoidTemplateError::UnexpectedEof { offset: self.pos });
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, HumanoidTemplateError> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, HumanoidTemplateError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, HumanoidTemplateError> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, HumanoidTemplateError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, HumanoidTemplateError> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_vec3(&mut self) -> Result<Vec3, HumanoidTemplateError> {
        Ok(Vec3::new(
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ))
    }

    fn read_quat(&mut self) -> Result<Quat, HumanoidTemplateError> {
        let q = Quat::from_xyzw(
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        );
        Ok(if q.is_finite() && q.length_squared() > 1e-10 {
            q.normalize()
        } else {
            Quat::IDENTITY
        })
    }
}

/// Parses an `.ahmt` binary humanoid template buffer.
///
/// # Errors
///
/// Returns [`HumanoidTemplateError`] when the magic header, version, bone parent
/// topology, UTF-8 names, or vertex/index counts are malformed.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::HumanoidTemplate;
/// use acrux_terrain::procgen::humanoid_template::load_builtin_template;
///
/// let tmpl = load_builtin_template(HumanoidTemplate::FemaleRegular);
/// assert!(tmpl.is_some());
/// if let Some(data) = tmpl {
///     assert_eq!(data.bones.len(), 19);
///     assert_eq!(data.lods.len(), 2);
/// }
/// ```
pub fn parse_humanoid_template(
    bytes: &[u8],
) -> Result<HumanoidTemplateData, HumanoidTemplateError> {
    let mut cur = Cursor::new(bytes);
    if cur.take(4)? != AHMT_MAGIC {
        return Err(HumanoidTemplateError::InvalidMagic);
    }
    let version = cur.read_u32()?;
    if version != AHMT_VERSION {
        return Err(HumanoidTemplateError::UnsupportedVersion(version));
    }
    let ref_height_m = cur.read_f32()?;
    let bone_count = usize::from(cur.read_u16()?);
    let lod_count = usize::from(cur.read_u16()?);
    if bone_count == 0 || lod_count == 0 {
        return Err(HumanoidTemplateError::EmptyTemplate);
    }

    let mut bones = Vec::with_capacity(bone_count);
    for idx in 0..bone_count {
        let name_len = usize::from(cur.read_u16()?);
        let name_bytes = cur.take(name_len)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| HumanoidTemplateError::InvalidBoneName)?
            .to_string();
        let parent_raw = cur.read_i16()?;
        let parent = if parent_raw < 0 {
            None
        } else {
            let p = parent_raw as usize;
            if p >= idx {
                return Err(HumanoidTemplateError::InvalidParentIndex {
                    bone: idx,
                    parent: parent_raw,
                });
            }
            Some(p)
        };
        let bind_translation = cur.read_vec3()?;
        let bind_rotation = cur.read_quat()?;
        let rest_rotation = cur.read_quat()?;
        bones.push(TemplateBone {
            name,
            parent,
            bind_translation,
            bind_rotation,
            rest_rotation,
        });
    }

    let mut lods = Vec::with_capacity(lod_count);
    for _ in 0..lod_count {
        let vertex_count = cur.read_u32()? as usize;
        let index_count = cur.read_u32()? as usize;
        let mut vertices = Vec::with_capacity(vertex_count);
        for _ in 0..vertex_count {
            let position = cur.read_vec3()?;
            let normal_raw = cur.read_vec3()?;
            let normal = if normal_raw.is_finite() && normal_raw.length_squared() > 1e-10 {
                normal_raw.normalize()
            } else {
                Vec3::Y
            };
            let uv = [cur.read_f32()?, cur.read_f32()?];
            let ao = cur.read_f32()?.clamp(0.55, 1.0);
            let zone = cur.read_u8()?;
            let j_raw = [
                cur.read_u8()?,
                cur.read_u8()?,
                cur.read_u8()?,
                cur.read_u8()?,
            ];
            let w_raw = [
                cur.read_u8()?,
                cur.read_u8()?,
                cur.read_u8()?,
                cur.read_u8()?,
            ];

            let max_bone = bone_count.saturating_sub(1);
            let joint_indices = j_raw.map(|j| (usize::from(j).min(max_bone)) as u16);
            let sum_w: f32 = w_raw.iter().map(|&w| f32::from(w)).sum();
            let joint_weights = if sum_w > 0.0 {
                w_raw.map(|w| f32::from(w) / sum_w)
            } else {
                [1.0, 0.0, 0.0, 0.0]
            };

            vertices.push(TemplateVertex {
                position,
                normal,
                uv,
                ao,
                zone,
                joint_indices,
                joint_weights,
            });
        }

        let mut indices = Vec::with_capacity(index_count);
        for _ in 0..index_count {
            let idx = cur.read_u16()?;
            if usize::from(idx) >= vertex_count {
                return Err(HumanoidTemplateError::IndexOutOfBounds {
                    index: idx,
                    vertex_count,
                });
            }
            indices.push(idx);
        }
        lods.push(TemplateLodMesh { vertices, indices });
    }

    Ok(HumanoidTemplateData {
        ref_height_m,
        bones,
        lods,
    })
}

/// Returns the parsed static built-in [`HumanoidTemplateData`] for `template`, or `None`
/// for [`HumanoidTemplate::ProceduralLoft`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::HumanoidTemplate;
/// use acrux_terrain::procgen::humanoid_template::load_builtin_template;
///
/// assert!(load_builtin_template(HumanoidTemplate::ProceduralLoft).is_none());
/// assert!(load_builtin_template(HumanoidTemplate::FemaleRegular).is_some());
/// assert!(load_builtin_template(HumanoidTemplate::MaleBrute).is_some());
/// ```
#[must_use]
pub fn load_builtin_template(template: HumanoidTemplate) -> Option<&'static HumanoidTemplateData> {
    let (cache, bytes): (&OnceLock<Result<HumanoidTemplateData, String>>, &[u8]) = match template {
        HumanoidTemplate::ProceduralLoft => return None,
        HumanoidTemplate::FemaleRegular => (&FEMALE_REGULAR_CACHE, FEMALE_REGULAR_BYTES),
        HumanoidTemplate::FemaleThin => (&FEMALE_THIN_CACHE, FEMALE_THIN_BYTES),
        HumanoidTemplate::FemaleBrute => (&FEMALE_BRUTE_CACHE, FEMALE_BRUTE_BYTES),
        HumanoidTemplate::FemaleShort => (&FEMALE_SHORT_CACHE, FEMALE_SHORT_BYTES),
        HumanoidTemplate::FemaleStout => (&FEMALE_STOUT_CACHE, FEMALE_STOUT_BYTES),
        HumanoidTemplate::MaleRegular => (&MALE_REGULAR_CACHE, MALE_REGULAR_BYTES),
        HumanoidTemplate::MaleThin => (&MALE_THIN_CACHE, MALE_THIN_BYTES),
        HumanoidTemplate::MaleBrute => (&MALE_BRUTE_CACHE, MALE_BRUTE_BYTES),
        HumanoidTemplate::MaleShort => (&MALE_SHORT_CACHE, MALE_SHORT_BYTES),
        HumanoidTemplate::MaleStout => (&MALE_STOUT_CACHE, MALE_STOUT_BYTES),
    };
    cache
        .get_or_init(|| parse_humanoid_template(bytes).map_err(|e| e.to_string()))
        .as_ref()
        .ok()
}

/// Deformed skeleton transforms, inverse bind matrices, and multi-surface skinned mesh
/// produced from an embedded humanoid template.
pub(crate) struct BuiltTemplateBody {
    pub(crate) skinned_mesh: ProcObjectMesh,
    pub(crate) inverse_bind_poses: Vec<Mat4>,
}

fn smoothstep01(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn deform_unit_point(p: Vec3, b: &BipedSpec, bulk: f32) -> Vec3 {
    let shoulder_scale = (b.shoulder_width_ratio / 0.25).clamp(0.72, 1.45);
    let hip_scale = (b.hip_width_ratio / 0.17).clamp(0.72, 1.45);
    let head_scale = (b.head_ratio / 0.13).clamp(0.75, 1.45);
    let bulk_x = bulk.powf(0.45);
    let bulk_z = bulk.powf(0.55);

    let upper_blend = smoothstep01(0.50, 0.78, p.y);
    let head_blend = smoothstep01(0.85, 0.90, p.y);

    let body_sx = (hip_scale + (shoulder_scale - hip_scale) * upper_blend) * bulk_x;
    let body_sz = bulk_z;

    let sx = body_sx + (head_scale - body_sx) * head_blend;
    let sz = body_sz + (head_scale - body_sz) * head_blend;

    let y_head_pivot = 0.875;
    let y_deformed = if head_blend > 0.0 {
        let y_scaled = y_head_pivot + (p.y - y_head_pivot) * head_scale;
        p.y + (y_scaled - p.y) * head_blend
    } else {
        p.y
    };

    Vec3::new(p.x * sx, y_deformed, p.z * sz) * b.height_m
}

fn zone_surface(zone: u8) -> ProceduralSurfaceKind {
    match zone {
        ZONE_SKIN => ProceduralSurfaceKind::ActorPrimary,
        ZONE_UPPER_OUTFIT | ZONE_LOWER_OUTFIT => ProceduralSurfaceKind::ActorSecondary,
        ZONE_BOOTS_TRIM => ProceduralSurfaceKind::ActorTrim,
        _ => ProceduralSurfaceKind::ActorSecondary,
    }
}

fn zone_shade(zone: u8) -> f32 {
    if zone == ZONE_LOWER_OUTFIT {
        LOWER_OUTFIT_SHADE
    } else {
        1.0
    }
}

fn surface_material(
    spec: &ProceduralActorSpec,
    surface: ProceduralSurfaceKind,
) -> &ActorMaterialSpec {
    match surface {
        ProceduralSurfaceKind::ActorSecondary => &spec.secondary,
        ProceduralSurfaceKind::ActorTrim => &spec.trim,
        _ => &spec.primary,
    }
}

fn pick_triangle_surface(z0: u8, z1: u8, z2: u8) -> ProceduralSurfaceKind {
    let s0 = zone_surface(z0);
    let s1 = zone_surface(z1);
    let s2 = zone_surface(z2);
    if s0 == s1 || s0 == s2 {
        s0
    } else if s1 == s2 {
        s1
    } else if s0 == ProceduralSurfaceKind::ActorTrim
        || s1 == ProceduralSurfaceKind::ActorTrim
        || s2 == ProceduralSurfaceKind::ActorTrim
    {
        ProceduralSurfaceKind::ActorTrim
    } else if s0 == ProceduralSurfaceKind::ActorPrimary
        || s1 == ProceduralSurfaceKind::ActorPrimary
        || s2 == ProceduralSurfaceKind::ActorPrimary
    {
        ProceduralSurfaceKind::ActorPrimary
    } else {
        ProceduralSurfaceKind::ActorSecondary
    }
}

fn compute_template_bind_world(bones: &[TemplateBone]) -> Vec<(Vec3, Quat)> {
    let mut world = vec![(Vec3::ZERO, Quat::IDENTITY); bones.len()];
    for (i, bone) in bones.iter().enumerate() {
        if let Some(p) = bone.parent
            && p < i
        {
            let (pt, pr) = world[p];
            world[i] = (
                pt + pr * bone.bind_translation,
                (pr * bone.bind_rotation).normalize(),
            );
        } else {
            world[i] = (bone.bind_translation, bone.bind_rotation.normalize());
        }
    }
    world
}

fn align_neg_y(dir: Vec3) -> Quat {
    let len_sq = dir.length_squared();
    if len_sq < 1e-10 {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_arc(Vec3::NEG_Y, dir / len_sq.sqrt()).normalize()
}

fn recompute_smooth_normals(
    positions: &[Vec3],
    indices: &[u16],
    fallback_vertices: &[TemplateVertex],
) -> Vec<Vec3> {
    let mut accum_normals = vec![Vec3::ZERO; positions.len()];
    for &[t0, t1, t2] in indices.as_chunks::<3>().0 {
        let i0 = usize::from(t0);
        let i1 = usize::from(t1);
        let i2 = usize::from(t2);
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let fnrm = (p1 - p0).cross(p2 - p0);
        accum_normals[i0] += fnrm;
        accum_normals[i1] += fnrm;
        accum_normals[i2] += fnrm;
    }
    accum_normals
        .into_iter()
        .enumerate()
        .map(|(i, n)| {
            if n.length_squared() > 1e-10 {
                n.normalize()
            } else {
                fallback_vertices[i].normal
            }
        })
        .collect()
}

fn slot_to_surface(slot: MaterialSlot) -> ProceduralSurfaceKind {
    match slot {
        MaterialSlot::Primary => ProceduralSurfaceKind::ActorPrimary,
        MaterialSlot::Secondary => ProceduralSurfaceKind::ActorSecondary,
        MaterialSlot::Trim => ProceduralSurfaceKind::ActorTrim,
    }
}

fn find_torso_slice_radii(
    lod_mesh: &TemplateLodMesh,
    deformed_positions: &[Vec3],
    y_center: f32,
    half_band: f32,
    height_m: f32,
) -> (f32, f32, f32) {
    let mut max_x = 0.0_f32;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    let mut count = 0_usize;
    let max_core_x = 0.16 * height_m;

    for (tv, &p) in lod_mesh.vertices.iter().zip(deformed_positions) {
        if (tv.position.y - y_center).abs() <= half_band && p.x.abs() <= max_core_x {
            max_x = max_x.max(p.x.abs());
            min_z = min_z.min(p.z);
            max_z = max_z.max(p.z);
            count += 1;
        }
    }

    if count >= 4 && max_z > min_z {
        let rz = 0.5 * (max_z - min_z);
        let zc = 0.5 * (max_z + min_z);
        (max_x.max(0.05 * height_m), rz.max(0.04 * height_m), zc)
    } else {
        (0.095 * height_m, 0.065 * height_m, 0.0)
    }
}

#[allow(clippy::too_many_arguments)]
fn append_skinned_torso_garment(
    buckets: &mut BTreeMap<ProceduralSurfaceKind, (ProcSubMesh, BTreeMap<u16, u32>)>,
    lod_mesh: &TemplateLodMesh,
    deformed_positions: &[Vec3],
    smooth_normals: &[Vec3],
    bone_remap: &[u16],
    index_map: &BTreeMap<String, usize>,
    spec: &ProceduralActorSpec,
    biped: &BipedSpec,
    lod: ProcLod,
    length_ratio: f32,
    flare: f32,
    material: MaterialSlot,
) {
    let h = biped.height_m;
    let surface = slot_to_surface(material);
    let hips_bone = index_map.get("hips").copied().unwrap_or(1) as u16;
    let spine_bone = index_map.get("spine").copied().unwrap_or(2) as u16;
    let chest_bone = index_map.get("chest").copied().unwrap_or(3) as u16;
    let thigh_l_bone = index_map
        .get("thigh_l")
        .copied()
        .unwrap_or(hips_bone as usize) as u16;
    let thigh_r_bone = index_map
        .get("thigh_r")
        .copied()
        .unwrap_or(hips_bone as usize) as u16;
    let shin_l_bone = index_map
        .get("shin_l")
        .copied()
        .unwrap_or(thigh_l_bone as usize) as u16;
    let shin_r_bone = index_map
        .get("shin_r")
        .copied()
        .unwrap_or(thigh_r_bone as usize) as u16;

    // Helper: fetch or create surface bucket for the garment shell.
    let ensure_sub =
        |buckets: &mut BTreeMap<ProceduralSurfaceKind, (ProcSubMesh, BTreeMap<u16, u32>)>,
         surf: ProceduralSurfaceKind| {
            buckets.entry(surf).or_insert_with(|| {
                let mat = surface_material(spec, surf);
                let mut s = ProcSubMesh::new(surf);
                s.base_color = mat.base_color;
                s.roughness = mat.roughness.clamp(0.04, 1.0);
                s.metallic = mat.metallic.clamp(0.0, 1.0);
                s.emissive = mat.emissive;
                (s, BTreeMap::new())
            });
        };

    // 1. Body-conforming skinned upper tunic/bodice shell extruded from torso triangles.
    ensure_sub(buckets, surface);
    if let Some((sub, _)) = buckets.get_mut(&surface) {
        let mut bodice_remap: BTreeMap<u16, u32> = BTreeMap::new();
        let bodice_min_y = 0.52_f32;
        let bodice_max_y = 0.84_f32;

        let torso_weight = |tv: &TemplateVertex| -> f32 {
            let mut sum = 0.0_f32;
            for k in 0..4 {
                let mapped = bone_remap
                    .get(usize::from(tv.joint_indices[k]))
                    .copied()
                    .unwrap_or(0);
                if mapped == hips_bone || mapped == spine_bone || mapped == chest_bone {
                    sum += tv.joint_weights[k];
                }
            }
            sum
        };

        for &tri in lod_mesh.indices.as_chunks::<3>().0 {
            let v0 = &lod_mesh.vertices[usize::from(tri[0])];
            let v1 = &lod_mesh.vertices[usize::from(tri[1])];
            let v2 = &lod_mesh.vertices[usize::from(tri[2])];
            if v0.zone == ZONE_SKIN || v1.zone == ZONE_SKIN || v2.zone == ZONE_SKIN {
                continue;
            }
            let cy = (v0.position.y + v1.position.y + v2.position.y) / 3.0;
            if !(bodice_min_y..=bodice_max_y).contains(&cy) {
                continue;
            }
            let tw = (torso_weight(v0) + torso_weight(v1) + torso_weight(v2)) / 3.0;
            if tw < 0.45 {
                continue;
            }

            for src_idx in tri {
                let dst_idx = if let Some(&existing) = bodice_remap.get(&src_idx) {
                    existing
                } else {
                    let s_i = usize::from(src_idx);
                    let tv = &lod_mesh.vertices[s_i];
                    let n = smooth_normals[s_i];
                    let offset = (0.0085 + 0.003 * smoothstep01(0.68, 0.52, tv.position.y)) * h;
                    let p = deformed_positions[s_i] + n * offset;
                    let shade = (tv.ao * 0.98).clamp(0.55, 1.0);
                    let out_i = sub.positions.len() as u32;
                    sub.positions.push([p.x, p.y, p.z]);
                    sub.normals.push([n.x, n.y, n.z]);
                    sub.uvs.push(tv.uv);
                    sub.wind_weights.push([p.y.max(0.0), 0.0]);
                    sub.colors.push([shade, shade, shade, 1.0]);
                    sub.joint_indices.push(
                        tv.joint_indices
                            .map(|ji| bone_remap.get(usize::from(ji)).copied().unwrap_or(0)),
                    );
                    sub.joint_weights.push(tv.joint_weights);
                    bodice_remap.insert(src_idx, out_i);
                    out_i
                };
                sub.indices.push(dst_idx);
            }
        }
    }

    // 2. Skinned pleated tunic skirt / robe hem flowing smoothly from waist over hips and legs.
    let (rx_waist, rz_waist, zc_waist) =
        find_torso_slice_radii(lod_mesh, deformed_positions, 0.56, 0.035, h);
    let (rx_hip, rz_hip, zc_hip) =
        find_torso_slice_radii(lod_mesh, deformed_positions, 0.48, 0.035, h);

    let y_top_u = 0.56_f32;
    let y_hip_u = 0.48_f32;
    let hem_y_u = (0.58 - length_ratio * 0.44).clamp(0.085, 0.44);

    let sides = match lod {
        ProcLod::Lod0 => 20_usize,
        ProcLod::Lod1 => 10_usize,
    };
    let rings = match lod {
        ProcLod::Lod0 => 6_usize,
        ProcLod::Lod1 => 3_usize,
    };

    let ring_profile = |ri: usize| -> (f32, f32, f32, f32, f32, f32) {
        let t = ri as f32 / (rings - 1).max(1) as f32;
        let y_u = y_top_u + (hem_y_u - y_top_u) * t;
        let hip_t = smoothstep01(y_top_u, y_hip_u, y_u);
        let below_hip = smoothstep01(y_hip_u, hem_y_u, y_u);
        let pad = (0.011 + 0.005 * hip_t) * h;
        let base_rx = rx_waist + (rx_hip - rx_waist) * hip_t + pad;
        let base_rz = rz_waist + (rz_hip - rz_waist) * hip_t + pad;
        let zc = zc_waist + (zc_hip - zc_waist) * hip_t;
        let flare_mul = 1.0 + (0.14 + flare * 0.56) * below_hip;
        let wind_w = 0.32 * below_hip * below_hip;
        (
            y_u,
            base_rx * flare_mul,
            base_rz * flare_mul,
            zc,
            below_hip,
            wind_w,
        )
    };

    let compute_skirt_skin = |y_u: f32, cos_a: f32| -> ([u16; 4], [f32; 4]) {
        let below_hip = smoothstep01(y_hip_u + 0.02, 0.24, y_u);
        let leg_w = 0.72 * below_hip;
        let hips_w = 1.0 - leg_w;
        // cos_a > 0 => +X (left leg), cos_a < 0 => -X (right leg).
        let left_share = smoothstep01(-0.35, 0.35, cos_a);
        let right_share = 1.0 - left_share;
        let shin_share = smoothstep01(0.28, 0.12, y_u) * 0.45;
        let thigh_share = 1.0 - shin_share;

        if left_share >= 0.5 {
            let w_tl = leg_w * left_share * thigh_share;
            let w_sl = leg_w * left_share * shin_share;
            let w_tr = leg_w * right_share;
            let sum = (hips_w + w_tl + w_sl + w_tr).max(1e-5);
            (
                [hips_bone, thigh_l_bone, shin_l_bone, thigh_r_bone],
                [hips_w / sum, w_tl / sum, w_sl / sum, w_tr / sum],
            )
        } else {
            let w_tr = leg_w * right_share * thigh_share;
            let w_sr = leg_w * right_share * shin_share;
            let w_tl = leg_w * left_share;
            let sum = (hips_w + w_tr + w_sr + w_tl).max(1e-5);
            (
                [hips_bone, thigh_r_bone, shin_r_bone, thigh_l_bone],
                [hips_w / sum, w_tr / sum, w_sr / sum, w_tl / sum],
            )
        }
    };

    ensure_sub(buckets, surface);
    if let Some((sub, _)) = buckets.get_mut(&surface) {
        let mut grid_pos = Vec::with_capacity(rings * (sides + 1));
        let mut grid_meta = Vec::with_capacity(rings * (sides + 1));

        for ri in 0..rings {
            let (y_u, rx, rz, zc, below_hip, wind_w) = ring_profile(ri);
            let y_m = y_u * h;
            let v_uv = ri as f32 / (rings - 1).max(1) as f32;
            let ao = (0.94 - 0.18 * below_hip).clamp(0.62, 1.0);
            for si in 0..=sides {
                let frac = si as f32 / sides as f32;
                let angle = if si == sides { 0.0 } else { frac * TAU };
                let (sin_a, cos_a) = angle.sin_cos();
                let pleat = 1.0 + 0.036 * below_hip * (angle * 6.0).cos();
                let x = cos_a * rx * pleat;
                let z = zc + sin_a * rz * pleat;
                let (ji, jw) = compute_skirt_skin(y_u, cos_a);
                let out_n = Vec3::new(cos_a / rx.max(1e-4), 0.12 * below_hip, sin_a / rz.max(1e-4))
                    .normalize_or_zero();
                grid_pos.push(Vec3::new(x, y_m, z));
                grid_meta.push((out_n, [frac, v_uv], [y_m.max(0.0), wind_w], ao, ji, jw));
            }
        }

        let stride = sides + 1;
        let outer_base = sub.positions.len() as u32;
        for (idx, &p) in grid_pos.iter().enumerate() {
            let (n, uv, ww, ao, ji, jw) = grid_meta[idx];
            sub.positions.push([p.x, p.y, p.z]);
            sub.normals.push([n.x, n.y, n.z]);
            sub.uvs.push(uv);
            sub.wind_weights.push(ww);
            sub.colors.push([ao, ao, ao, 1.0]);
            sub.joint_indices.push(ji);
            sub.joint_weights.push(jw);
        }
        for ri in 0..(rings - 1) {
            let r0 = outer_base + (ri * stride) as u32;
            let r1 = outer_base + ((ri + 1) * stride) as u32;
            for si in 0..sides as u32 {
                let a = r0 + si;
                let b = r0 + si + 1;
                let d = r1 + si;
                let c = r1 + si + 1;
                // Ring 0 is top, ring 1 is lower: outward CCW winding around +Y->-Y skirt.
                sub.indices.extend_from_slice(&[a, d, b, b, d, c]);
            }
        }

        // Inner lining shell (slightly inset, darker AO) so skirt/robe never looks hollow.
        let inset = 0.0045 * h;
        let inner_base = sub.positions.len() as u32;
        for (idx, &p) in grid_pos.iter().enumerate() {
            let (n, uv, ww, ao, ji, jw) = grid_meta[idx];
            let pi = p - n * inset;
            let ni = -n;
            let aoi = (ao * 0.78).clamp(0.55, 0.92);
            sub.positions.push([pi.x, pi.y, pi.z]);
            sub.normals.push([ni.x, ni.y, ni.z]);
            sub.uvs.push(uv);
            sub.wind_weights.push(ww);
            sub.colors.push([aoi, aoi, aoi, 1.0]);
            sub.joint_indices.push(ji);
            sub.joint_weights.push(jw);
        }
        for ri in 0..(rings - 1) {
            let r0 = inner_base + (ri * stride) as u32;
            let r1 = inner_base + ((ri + 1) * stride) as u32;
            for si in 0..sides as u32 {
                let a = r0 + si;
                let b = r0 + si + 1;
                let d = r1 + si;
                let c = r1 + si + 1;
                sub.indices.extend_from_slice(&[a, b, d, b, c, d]);
            }
        }

        // Close bottom hem rim so the lower garment edge has crisp thickness.
        let last_out = outer_base + ((rings - 1) * stride) as u32;
        let last_in = inner_base + ((rings - 1) * stride) as u32;
        for si in 0..sides as u32 {
            let o0 = last_out + si;
            let o1 = last_out + si + 1;
            let i0 = last_in + si;
            let i1 = last_in + si + 1;
            sub.indices.extend_from_slice(&[o0, i0, o1, o1, i0, i1]);
        }
    }

    // 3. Tailored waist sash / belt ring bridging bodice to skirt cleanly in ActorTrim.
    let trim_surface = ProceduralSurfaceKind::ActorTrim;
    ensure_sub(buckets, trim_surface);
    if let Some((trim_sub, _)) = buckets.get_mut(&trim_surface) {
        let belt_half_h = 0.018 * h;
        let belt_y = y_top_u * h;
        let belt_rx = rx_waist + 0.0155 * h;
        let belt_rz = rz_waist + 0.0155 * h;
        let stride = sides + 1;
        let base_v = trim_sub.positions.len() as u32;
        for (ri, dy) in [belt_half_h, -belt_half_h].into_iter().enumerate() {
            let y_m = belt_y + dy;
            let ao = if ri == 0 { 0.96 } else { 0.80 };
            for si in 0..=sides {
                let frac = si as f32 / sides as f32;
                let angle = if si == sides { 0.0 } else { frac * TAU };
                let (sin_a, cos_a) = angle.sin_cos();
                let x = cos_a * belt_rx;
                let z = zc_waist + sin_a * belt_rz;
                let n = Vec3::new(cos_a / belt_rx.max(1e-4), 0.0, sin_a / belt_rz.max(1e-4))
                    .normalize_or_zero();
                trim_sub.positions.push([x, y_m, z]);
                trim_sub.normals.push([n.x, n.y, n.z]);
                trim_sub.uvs.push([frac, ri as f32]);
                trim_sub.wind_weights.push([y_m.max(0.0), 0.0]);
                trim_sub.colors.push([ao, ao, ao, 1.0]);
                trim_sub.joint_indices.push([hips_bone, spine_bone, 0, 0]);
                trim_sub.joint_weights.push([0.65, 0.35, 0.0, 0.0]);
            }
        }
        let r0 = base_v;
        let r1 = base_v + stride as u32;
        for si in 0..sides as u32 {
            let a = r0 + si;
            let b = r0 + si + 1;
            let d = r1 + si;
            let c = r1 + si + 1;
            trim_sub.indices.extend_from_slice(&[a, d, b, b, d, c]);
        }
    }
}

/// Populates canonical bone transforms in `bones` from `template` deformed to `biped`,
/// and builds the skinned [`ProcObjectMesh`] plus per-bone inverse bind matrices.
pub(crate) fn build_biped_from_template(
    template: &HumanoidTemplateData,
    spec: &ProceduralActorSpec,
    biped: &BipedSpec,
    seed: u64,
    lod: ProcLod,
    bones: &mut [BoneNodeSpec],
    index_map: &BTreeMap<String, usize>,
) -> BuiltTemplateBody {
    let jitter =
        (value_noise_3d(Vec3::new(1.43, 0.71, 1.37), seed ^ 0xA1B2_C3D4) * 2.0 - 1.0) * 0.03;
    let bulk = biped.build_bulk * (1.0 + jitter);
    let hunch = biped.posture_hunch_deg.to_radians();

    // 1. Deform template bind-pose bone world positions consistently with the mesh.
    let unit_bind = compute_template_bind_world(&template.bones);
    let mut deformed_world_pos: Vec<Vec3> = unit_bind
        .iter()
        .map(|&(p, _)| deform_unit_point(p, biped, bulk))
        .collect();
    let mut deformed_world_rot: Vec<Quat> = unit_bind.iter().map(|&(_, r)| r).collect();

    // Keep deformed arm bone bind rotations aligned cleanly along the deformed limb segments.
    let tmpl_idx: BTreeMap<&str, usize> = template
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();
    for side in ["l", "r"] {
        let ua_name = format!("upper_arm_{side}");
        let fa_name = format!("forearm_{side}");
        let ha_name = format!("hand_{side}");
        if let (Some(&ua), Some(&fa), Some(&ha)) = (
            tmpl_idx.get(ua_name.as_str()),
            tmpl_idx.get(fa_name.as_str()),
            tmpl_idx.get(ha_name.as_str()),
        ) {
            deformed_world_rot[ua] = align_neg_y(deformed_world_pos[fa] - deformed_world_pos[ua]);
            deformed_world_rot[fa] = align_neg_y(deformed_world_pos[ha] - deformed_world_pos[fa]);
            deformed_world_rot[ha] = deformed_world_rot[fa];
        }
    }

    // Clamp root at origin.
    if !deformed_world_pos.is_empty() {
        deformed_world_pos[0] = Vec3::ZERO;
    }

    // 2. Write parent-local bind translations and standing rest rotations into `bones`.
    let mut inverse_bind_poses = vec![Mat4::IDENTITY; bones.len()];
    for (ti, tbone) in template.bones.iter().enumerate() {
        let Some(&out_idx) = index_map.get(&tbone.name) else {
            continue;
        };
        let parent_out = tbone
            .parent
            .and_then(|tp| template.bones.get(tp))
            .and_then(|pb| index_map.get(&pb.name).copied());

        let (local_bind_t, rest_rot) = if let Some(tp) = tbone.parent {
            let p_pos = deformed_world_pos[tp];
            let p_rot = deformed_world_rot[tp];
            let lt = p_rot.inverse() * (deformed_world_pos[ti] - p_pos);
            let mut rr = tbone.rest_rotation;
            match tbone.name.as_str() {
                "spine" => rr = (rr * Quat::from_rotation_x(hunch * 0.45)).normalize(),
                "chest" => rr = (rr * Quat::from_rotation_x(hunch * 0.55)).normalize(),
                "neck" | "head" => rr = (rr * Quat::from_rotation_x(-hunch * 0.45)).normalize(),
                _ => {}
            }
            (lt, rr)
        } else {
            (Vec3::ZERO, Quat::IDENTITY)
        };

        bones[out_idx].parent = parent_out;
        bones[out_idx].rest_translation = local_bind_t;
        bones[out_idx].rest_rotation = rest_rot;

        let bind_world =
            Mat4::from_rotation_translation(deformed_world_rot[ti], deformed_world_pos[ti]);
        inverse_bind_poses[out_idx] = bind_world.inverse();
    }

    // Map template bone index -> output rig bone index (identical for canonical 19 bones).
    let bone_remap: Vec<u16> = template
        .bones
        .iter()
        .map(|tb| index_map.get(&tb.name).copied().unwrap_or(0) as u16)
        .collect();

    // 3. Select LOD mesh, deform positions with trim relief, and recompute smooth outward normals.
    let lod_idx = match lod {
        ProcLod::Lod0 => 0,
        ProcLod::Lod1 => 1.min(template.lods.len().saturating_sub(1)),
    };
    let lod_mesh = &template.lods[lod_idx];
    let (deformed_positions, smooth_normals) = deform_template_with_relief(lod_mesh, biped, bulk);

    // 4. Split triangles cleanly by anatomical material zone into per-surface ProcSubMesh.
    let mut buckets: BTreeMap<ProceduralSurfaceKind, (ProcSubMesh, BTreeMap<u16, u32>)> =
        BTreeMap::new();

    for &tri in lod_mesh.indices.as_chunks::<3>().0 {
        let v0 = &lod_mesh.vertices[usize::from(tri[0])];
        let v1 = &lod_mesh.vertices[usize::from(tri[1])];
        let v2 = &lod_mesh.vertices[usize::from(tri[2])];
        let surface = pick_triangle_surface(v0.zone, v1.zone, v2.zone);

        let (sub, remap) = buckets.entry(surface).or_insert_with(|| {
            let mat = surface_material(spec, surface);
            let mut s = ProcSubMesh::new(surface);
            s.base_color = mat.base_color;
            s.roughness = mat.roughness.clamp(0.04, 1.0);
            s.metallic = mat.metallic.clamp(0.0, 1.0);
            s.emissive = mat.emissive;
            (s, BTreeMap::new())
        });

        for src_idx in tri {
            let dst_idx = if let Some(&existing) = remap.get(&src_idx) {
                existing
            } else {
                let s_i = usize::from(src_idx);
                let tv = &lod_mesh.vertices[s_i];
                let p = deformed_positions[s_i];
                let n = smooth_normals[s_i];
                let shade = (tv.ao * zone_shade(tv.zone)).clamp(0.55, 1.0);
                let out_i = sub.positions.len() as u32;
                sub.positions.push([p.x, p.y, p.z]);
                sub.normals.push([n.x, n.y, n.z]);
                sub.uvs.push(tv.uv);
                sub.wind_weights.push([p.y.max(0.0), 0.0]);
                sub.colors.push([shade, shade, shade, 1.0]);
                sub.joint_indices.push(
                    tv.joint_indices
                        .map(|ji| bone_remap.get(usize::from(ji)).copied().unwrap_or(0)),
                );
                sub.joint_weights.push(tv.joint_weights);
                remap.insert(src_idx, out_i);
                out_i
            };
            sub.indices.push(dst_idx);
        }
    }

    // 5. Append body-conforming GPU-skinned TorsoGarment shells if configured.
    for attachment in &spec.attachments {
        if let ActorAttachment::TorsoGarment {
            length_ratio,
            flare,
            material,
        } = *attachment
        {
            append_skinned_torso_garment(
                &mut buckets,
                lod_mesh,
                &deformed_positions,
                &smooth_normals,
                &bone_remap,
                index_map,
                spec,
                biped,
                lod,
                length_ratio,
                flare,
                material,
            );
        }
    }

    let mut submeshes = Vec::new();
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    let mut has_verts = false;
    for (sub, _) in buckets.into_values() {
        if sub.indices.is_empty() {
            continue;
        }
        for p in &sub.positions {
            has_verts = true;
            for axis in 0..3 {
                bounds_min[axis] = bounds_min[axis].min(p[axis]);
                bounds_max[axis] = bounds_max[axis].max(p[axis]);
            }
        }
        submeshes.push(sub);
    }

    let skinned_mesh = if has_verts {
        ProcObjectMesh {
            submeshes,
            bounds_min,
            bounds_max,
        }
    } else {
        ProcObjectMesh::empty()
    };

    BuiltTemplateBody {
        skinned_mesh,
        inverse_bind_poses,
    }
}

fn deform_template_with_relief(
    lod_mesh: &TemplateLodMesh,
    biped: &BipedSpec,
    bulk: f32,
) -> (Vec<Vec3>, Vec<Vec3>) {
    deform_template_with_mask(lod_mesh, biped, bulk, BodyCoverageMask::default())
}

fn deform_template_with_mask(
    lod_mesh: &TemplateLodMesh,
    biped: &BipedSpec,
    bulk: f32,
    mask: BodyCoverageMask,
) -> (Vec<Vec3>, Vec<Vec3>) {
    let mut deformed_positions: Vec<Vec3> = lod_mesh
        .vertices
        .iter()
        .map(|v| deform_unit_point(v.position, biped, bulk))
        .collect();

    let pre_relief_normals =
        recompute_smooth_normals(&deformed_positions, &lod_mesh.indices, &lod_mesh.vertices);

    // Subtle 2-3 mm relief on base template boots and waist seam when bare; suppressed
    // automatically when real boots, pants, tunics, or belts are worn.
    for (i, tv) in lod_mesh.vertices.iter().enumerate() {
        if tv.zone == ZONE_BOOTS_TRIM {
            let n = pre_relief_normals[i];
            let lift = if tv.position.y <= 0.185 {
                if mask.suppress_boot_relief || mask.hide_feet {
                    0.0
                } else {
                    let sole_fade = smoothstep01(0.012, 0.035, tv.position.y);
                    let cuff_lip = smoothstep01(0.145, 0.172, tv.position.y);
                    (0.0012 + 0.0010 * cuff_lip) * sole_fade * biped.height_m
                }
            } else if mask.suppress_waist_relief || mask.hide_torso {
                0.0
            } else {
                0.0014 * biped.height_m
            };
            if lift > 0.0 {
                deformed_positions[i] += n * lift;
            }
        }
    }

    let smooth_normals =
        recompute_smooth_normals(&deformed_positions, &lod_mesh.indices, &lod_mesh.vertices);
    (deformed_positions, smooth_normals)
}

fn triangle_is_covered_by_mask(
    template: &HumanoidTemplateData,
    v0: &TemplateVertex,
    v1: &TemplateVertex,
    v2: &TemplateVertex,
    mask: BodyCoverageMask,
) -> bool {
    if !(mask.hide_torso || mask.hide_arms || mask.hide_legs || mask.hide_feet || mask.hide_hands) {
        return false;
    }
    let bone_weight_sum = |v: &TemplateVertex, pred: fn(&str) -> bool| -> f32 {
        let mut s = 0.0_f32;
        for k in 0..4 {
            let w = v.joint_weights[k];
            if w > 0.0
                && let Some(b) = template.bones.get(usize::from(v.joint_indices[k]))
                && pred(b.name.as_str())
            {
                s += w;
            }
        }
        s
    };
    let avg_y = (v0.position.y + v1.position.y + v2.position.y) / 3.0;
    let avg_arm = (bone_weight_sum(v0, |n| {
        matches!(
            n,
            "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
        )
    }) + bone_weight_sum(v1, |n| {
        matches!(
            n,
            "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
        )
    }) + bone_weight_sum(v2, |n| {
        matches!(
            n,
            "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
        )
    })) / 3.0;
    let avg_hand = (bone_weight_sum(v0, |n| matches!(n, "hand_l" | "hand_r"))
        + bone_weight_sum(v1, |n| matches!(n, "hand_l" | "hand_r"))
        + bone_weight_sum(v2, |n| matches!(n, "hand_l" | "hand_r")))
        / 3.0;
    let avg_forearm = (bone_weight_sum(v0, |n| matches!(n, "forearm_l" | "forearm_r"))
        + bone_weight_sum(v1, |n| matches!(n, "forearm_l" | "forearm_r"))
        + bone_weight_sum(v2, |n| matches!(n, "forearm_l" | "forearm_r")))
        / 3.0;
    let avg_leg = (bone_weight_sum(v0, |n| {
        matches!(
            n,
            "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
        )
    }) + bone_weight_sum(v1, |n| {
        matches!(
            n,
            "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
        )
    }) + bone_weight_sum(v2, |n| {
        matches!(
            n,
            "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
        )
    })) / 3.0;

    if mask.hide_feet && avg_y <= 0.215 && avg_leg > 0.55 {
        return true;
    }
    if mask.hide_legs && (0.080..=0.535).contains(&avg_y) && avg_arm < 0.20 {
        return true;
    }
    if mask.hide_hands && avg_hand > 0.30 {
        return true;
    }
    if mask.hide_torso && (0.550..=0.790).contains(&avg_y) && avg_arm < 0.35 {
        return true;
    }
    if mask.hide_arms && avg_arm > 0.45 && avg_hand < 0.12 && avg_forearm < 0.65 {
        return true;
    }
    false
}

/// Rebuilds a skinned humanoid actor's body [`ProcObjectMesh`] with [`BodyCoverageMask`]
/// culling and relief suppression applied, sharing the actor's existing skeleton and
/// inverse bind poses.
///
/// Returns `None` for non-template (`ProceduralLoft`) bipeds.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{
///     BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec, ProceduralModelSpec,
/// };
/// use acrux_terrain::procgen::{BodyCoverageMask, ProcLod, build_masked_biped_body_mesh};
///
/// let biped = BipedSpec {
///     template: HumanoidTemplate::FemaleRegular,
///     ..BipedSpec::default()
/// };
/// let actor = ProceduralActorSpec {
///     body_plan: BodyPlan::Biped(biped.clone()),
///     ..ProceduralActorSpec::default()
/// };
/// let bones = ProceduralModelSpec::Actor(actor.clone()).expected_bone_names();
/// let bare = build_masked_biped_body_mesh(
///     &actor,
///     &biped,
///     1,
///     ProcLod::Lod0,
///     &bones,
///     BodyCoverageMask::default(),
/// );
/// let clothed = build_masked_biped_body_mesh(
///     &actor,
///     &biped,
///     1,
///     ProcLod::Lod0,
///     &bones,
///     BodyCoverageMask { hide_legs: true, hide_feet: true, ..BodyCoverageMask::default() },
/// );
/// assert!(bare.is_some() && clothed.is_some());
/// if let (Some(b), Some(c)) = (bare, clothed) {
///     assert!(c.triangle_count() < b.triangle_count());
/// }
/// ```
#[must_use]
pub fn build_masked_biped_body_mesh(
    spec: &ProceduralActorSpec,
    biped: &BipedSpec,
    seed: u64,
    lod: ProcLod,
    target_bone_names: &[String],
    mask: BodyCoverageMask,
) -> Option<ProcObjectMesh> {
    let template = load_builtin_template(biped.template)?;
    if template.lods.is_empty() {
        return None;
    }
    let jitter =
        (value_noise_3d(Vec3::new(1.43, 0.71, 1.37), seed ^ 0xA1B2_C3D4) * 2.0 - 1.0) * 0.03;
    let bulk = biped.build_bulk * (1.0 + jitter);

    let index_map: BTreeMap<String, usize> = target_bone_names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let bone_remap: Vec<u16> = template
        .bones
        .iter()
        .map(|tb| index_map.get(&tb.name).copied().unwrap_or(0) as u16)
        .collect();

    let lod_idx = match lod {
        ProcLod::Lod0 => 0,
        ProcLod::Lod1 => 1.min(template.lods.len().saturating_sub(1)),
    };
    let lod_mesh = &template.lods[lod_idx];
    let (deformed_positions, smooth_normals) =
        deform_template_with_mask(lod_mesh, biped, bulk, mask);

    let mut buckets: BTreeMap<ProceduralSurfaceKind, (ProcSubMesh, BTreeMap<u16, u32>)> =
        BTreeMap::new();
    for &tri in lod_mesh.indices.as_chunks::<3>().0 {
        let v0 = &lod_mesh.vertices[usize::from(tri[0])];
        let v1 = &lod_mesh.vertices[usize::from(tri[1])];
        let v2 = &lod_mesh.vertices[usize::from(tri[2])];
        if triangle_is_covered_by_mask(template, v0, v1, v2, mask) {
            continue;
        }
        let eff_zone = |tv: &TemplateVertex| -> u8 {
            if tv.zone == ZONE_BOOTS_TRIM {
                if tv.position.y <= 0.30 && (mask.suppress_boot_relief || mask.hide_feet) {
                    return ZONE_LOWER_OUTFIT;
                }
                if tv.position.y > 0.30 && (mask.suppress_waist_relief || mask.hide_torso) {
                    return ZONE_UPPER_OUTFIT;
                }
            }
            tv.zone
        };
        let surface = pick_triangle_surface(eff_zone(v0), eff_zone(v1), eff_zone(v2));
        let (sub, remap) = buckets.entry(surface).or_insert_with(|| {
            let mat = surface_material(spec, surface);
            let mut s = ProcSubMesh::new(surface);
            s.base_color = mat.base_color;
            s.roughness = mat.roughness.clamp(0.04, 1.0);
            s.metallic = mat.metallic.clamp(0.0, 1.0);
            s.emissive = mat.emissive;
            (s, BTreeMap::new())
        });
        for src_idx in tri {
            let dst_idx = if let Some(&existing) = remap.get(&src_idx) {
                existing
            } else {
                let s_i = usize::from(src_idx);
                let tv = &lod_mesh.vertices[s_i];
                let p = deformed_positions[s_i];
                let n = smooth_normals[s_i];
                let shade = (tv.ao * zone_shade(tv.zone)).clamp(0.55, 1.0);
                let out_i = sub.positions.len() as u32;
                sub.positions.push([p.x, p.y, p.z]);
                sub.normals.push([n.x, n.y, n.z]);
                sub.uvs.push(tv.uv);
                sub.wind_weights.push([p.y.max(0.0), 0.0]);
                sub.colors.push([shade, shade, shade, 1.0]);
                sub.joint_indices.push(
                    tv.joint_indices
                        .map(|ji| bone_remap.get(usize::from(ji)).copied().unwrap_or(0)),
                );
                sub.joint_weights.push(tv.joint_weights);
                remap.insert(src_idx, out_i);
                out_i
            };
            sub.indices.push(dst_idx);
        }
    }

    for attachment in &spec.attachments {
        if let ActorAttachment::TorsoGarment {
            length_ratio,
            flare,
            material,
        } = *attachment
        {
            append_skinned_torso_garment(
                &mut buckets,
                lod_mesh,
                &deformed_positions,
                &smooth_normals,
                &bone_remap,
                &index_map,
                spec,
                biped,
                lod,
                length_ratio,
                flare,
                material,
            );
        }
    }

    let mut submeshes = Vec::new();
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    let mut has_verts = false;
    for (sub, _) in buckets.into_values() {
        if sub.indices.is_empty() {
            continue;
        }
        for p in &sub.positions {
            has_verts = true;
            for axis in 0..3 {
                bounds_min[axis] = bounds_min[axis].min(p[axis]);
                bounds_max[axis] = bounds_max[axis].max(p[axis]);
            }
        }
        submeshes.push(sub);
    }

    Some(if has_verts {
        ProcObjectMesh {
            submeshes,
            bounds_min,
            bounds_max,
        }
    } else {
        ProcObjectMesh::empty()
    })
}

fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, [f32; 3]) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        let v = if denom.abs() > 1e-10 { d1 / denom } else { 0.0 };
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        let w = if denom.abs() > 1e-10 { d2 / denom } else { 0.0 };
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        let w = if denom.abs() > 1e-10 {
            (d4 - d3) / denom
        } else {
            0.0
        };
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }

    let sum = va + vb + vc;
    if sum.abs() <= 1e-10 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let inv = 1.0 / sum;
    let v = vb * inv;
    let w = vc * inv;
    let u = 1.0 - v - w;
    (a + ab * v + ac * w, [u, v, w])
}

#[derive(Clone, Copy)]
struct SliceBox2d {
    cx: f32,
    cz: f32,
    hx: f32,
    hz: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyRegion {
    Torso,
    LegL,
    LegR,
}

fn classify_bone_region(name: &str) -> Option<BodyRegion> {
    match name {
        "hips" | "spine" | "chest" | "back" | "neck" => Some(BodyRegion::Torso),
        "thigh_l" | "shin_l" | "foot_l" => Some(BodyRegion::LegL),
        "thigh_r" | "shin_r" | "foot_r" => Some(BodyRegion::LegR),
        _ => None,
    }
}

fn build_region_slice_boxes(
    tmpl: &HumanoidTemplateData,
    region: BodyRegion,
    n_bands: usize,
) -> Vec<SliceBox2d> {
    let bone_in_region: Vec<bool> = tmpl
        .bones
        .iter()
        .map(|b| classify_bone_region(b.name.as_str()) == Some(region))
        .collect();
    let default_cx = match region {
        BodyRegion::Torso => 0.0,
        BodyRegion::LegL => 0.08,
        BodyRegion::LegR => -0.08,
    };
    let default_h = match region {
        BodyRegion::Torso => 0.095,
        BodyRegion::LegL | BodyRegion::LegR => 0.040,
    };
    let Some(lod0) = tmpl.lods.first() else {
        return vec![
            SliceBox2d {
                cx: default_cx,
                cz: 0.0,
                hx: default_h,
                hz: default_h,
            };
            n_bands
        ];
    };

    let region_pts: Vec<Vec3> = lod0
        .vertices
        .iter()
        .filter(|v| {
            let mut w = 0.0_f32;
            for k in 0..4 {
                if bone_in_region
                    .get(usize::from(v.joint_indices[k]))
                    .copied()
                    .unwrap_or(false)
                {
                    w += v.joint_weights[k];
                }
            }
            w >= 0.40
        })
        .map(|v| v.position)
        .collect();

    let y_max = 0.92_f32;
    let half_band = 0.042_f32;
    let mut out = Vec::with_capacity(n_bands);
    let mut last_valid = SliceBox2d {
        cx: default_cx,
        cz: 0.0,
        hx: default_h,
        hz: default_h,
    };
    let mut first_valid_idx: Option<usize> = None;

    for bi in 0..n_bands {
        let yc = ((bi as f32 + 0.5) / n_bands as f32) * y_max;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;
        let mut count = 0_u32;
        for &p in &region_pts {
            if (p.y - yc).abs() <= half_band {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_z = min_z.min(p.z);
                max_z = max_z.max(p.z);
                count += 1;
            }
        }
        if count >= 3 {
            last_valid = SliceBox2d {
                cx: 0.5 * (min_x + max_x),
                cz: 0.5 * (min_z + max_z),
                hx: (0.5 * (max_x - min_x)).max(0.018),
                hz: (0.5 * (max_z - min_z)).max(0.018),
            };
            if first_valid_idx.is_none() {
                first_valid_idx = Some(bi);
            }
        }
        out.push(last_valid);
    }
    if let Some(first_idx) = first_valid_idx {
        let first_box = out[first_idx];
        for b in &mut out[..first_idx] {
            *b = first_box;
        }
    }
    out
}

fn sample_slice_box(boxes: &[SliceBox2d], y: f32) -> SliceBox2d {
    let n = boxes.len();
    let ft = ((y / 0.92) * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    let i0 = ft.floor() as usize;
    let i1 = (i0 + 1).min(n - 1);
    let a = ft - i0 as f32;
    let b0 = boxes[i0];
    let b1 = boxes[i1];
    SliceBox2d {
        cx: b0.cx + (b1.cx - b0.cx) * a,
        cz: b0.cz + (b1.cz - b0.cz) * a,
        hx: b0.hx + (b1.hx - b0.hx) * a,
        hz: b0.hz + (b1.hz - b0.hz) * a,
    }
}

fn find_closest_reference_body(
    gear_bind: &[(Vec3, Quat)],
    gear_bones: &[TemplateBone],
) -> Option<&'static HumanoidTemplateData> {
    let mut best: Option<(f32, &'static HumanoidTemplateData)> = None;
    for tmpl_kind in HumanoidTemplate::BAKED_IN {
        let Some(cand) = load_builtin_template(tmpl_kind) else {
            continue;
        };
        let cand_bind = compute_template_bind_world(&cand.bones);
        let cand_map: BTreeMap<&str, usize> = cand
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i))
            .collect();
        let mut err_sq = 0.0_f32;
        let mut matched = 0_u32;
        for (gi, gb) in gear_bones.iter().enumerate() {
            if let Some(&ci) = cand_map.get(gb.name.as_str()) {
                err_sq += (cand_bind[ci].0 - gear_bind[gi].0).length_squared();
                matched += 1;
            }
        }
        if matched >= 10 && best.is_none_or(|(b_err, _)| err_sq < b_err) {
            best = Some((err_sq, cand));
        }
    }
    best.map(|(_, t)| t)
}

fn retarget_and_clear_gear_positions(
    gear: &HumanoidTemplateData,
    lod_mesh: &TemplateLodMesh,
    biped: &BipedSpec,
    bulk: f32,
) -> Vec<Vec3> {
    let wearer_opt = load_builtin_template(biped.template);
    let Some(wearer) = wearer_opt.filter(|w| gear.bones.len() > 1 && !std::ptr::eq(gear, *w))
    else {
        return lod_mesh
            .vertices
            .iter()
            .map(|v| deform_unit_point(v.position, biped, bulk))
            .collect();
    };

    let gear_bind = compute_template_bind_world(&gear.bones);
    let wearer_bind = compute_template_bind_world(&wearer.bones);
    let ref_body = find_closest_reference_body(&gear_bind, &gear.bones);
    let diff_body = ref_body.filter(|rb| !std::ptr::eq(*rb, wearer));

    const SLICE_BANDS: usize = 18;
    let slice_maps = diff_body.map(|rb| {
        (
            (
                build_region_slice_boxes(rb, BodyRegion::Torso, SLICE_BANDS),
                build_region_slice_boxes(wearer, BodyRegion::Torso, SLICE_BANDS),
            ),
            (
                build_region_slice_boxes(rb, BodyRegion::LegL, SLICE_BANDS),
                build_region_slice_boxes(wearer, BodyRegion::LegL, SLICE_BANDS),
            ),
            (
                build_region_slice_boxes(rb, BodyRegion::LegR, SLICE_BANDS),
                build_region_slice_boxes(wearer, BodyRegion::LegR, SLICE_BANDS),
            ),
        )
    });

    let wearer_by_name: BTreeMap<&str, usize> = wearer
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();

    let mut bone_deltas = vec![Vec3::ZERO; gear.bones.len()];
    let mut bone_regions = vec![None; gear.bones.len()];
    let mut bone_sides = vec![0_i8; gear.bones.len()];
    let mut distal_arm_mask = vec![false; gear.bones.len()];

    for (gi, gbone) in gear.bones.iter().enumerate() {
        let name = gbone.name.as_str();
        bone_regions[gi] = classify_bone_region(name);
        if let Some(&wi) = wearer_by_name.get(name) {
            bone_deltas[gi] = wearer_bind[wi].0 - gear_bind[gi].0;
        }
        if name.ends_with("_l") {
            bone_sides[gi] = 1;
        } else if name.ends_with("_r") {
            bone_sides[gi] = -1;
        }
        if matches!(name, "forearm_l" | "forearm_r" | "hand_l" | "hand_r") {
            distal_arm_mask[gi] = true;
        }
    }

    let map_slice_xz =
        |p: Vec3, y_lookup: f32, r_boxes: &[SliceBox2d], w_boxes: &[SliceBox2d], max_scale: f32| {
            let rb = sample_slice_box(r_boxes, y_lookup);
            let wb = sample_slice_box(w_boxes, y_lookup);
            let sx = (wb.hx / rb.hx).clamp(0.74, max_scale);
            let sz = (wb.hz / rb.hz).clamp(0.74, max_scale);
            (wb.cx + (p.x - rb.cx) * sx, wb.cz + (p.z - rb.cz) * sz)
        };

    let mut has_distal_arms = false;
    let mut side_scores = Vec::with_capacity(lod_mesh.vertices.len());
    let mut positions = Vec::with_capacity(lod_mesh.vertices.len());
    for tv in &lod_mesh.vertices {
        let mut delta = Vec3::ZERO;
        let mut other_pivot = Vec3::ZERO;
        let mut side = 0.0_f32;
        let mut w_torso = 0.0_f32;
        let mut w_leg_l = 0.0_f32;
        let mut w_leg_r = 0.0_f32;
        let mut w_other = 0.0_f32;
        for k in 0..4 {
            let w = tv.joint_weights[k];
            if w <= 0.0 {
                continue;
            }
            let gi = usize::from(tv.joint_indices[k]);
            if gi < gear.bones.len() {
                delta += bone_deltas[gi] * w;
                side += f32::from(bone_sides[gi]) * w;
                match bone_regions[gi] {
                    Some(BodyRegion::Torso) => w_torso += w,
                    Some(BodyRegion::LegL) => w_leg_l += w,
                    Some(BodyRegion::LegR) => w_leg_r += w,
                    None => {
                        w_other += w;
                        other_pivot += gear_bind[gi].0 * w;
                    }
                }
                if w > 0.05 && distal_arm_mask[gi] {
                    has_distal_arms = true;
                }
            }
        }

        let y_fade = smoothstep01(0.012, 0.075, tv.position.y);
        let y_unit = (tv.position.y + delta.y * y_fade).max(0.0);

        let (x_unit, z_unit) = if let Some((ref m_torso, ref m_leg_l, ref m_leg_r)) = slice_maps {
            let mut x_acc = 0.0_f32;
            let mut z_acc = 0.0_f32;
            let w_tot = (w_torso + w_leg_l + w_leg_r + w_other).max(1e-5);
            if w_torso > 0.0 {
                let (tx, tz) =
                    map_slice_xz(tv.position, tv.position.y, &m_torso.0, &m_torso.1, 1.36);
                x_acc += tx * w_torso;
                z_acc += tz * w_torso;
            }
            if w_leg_l > 0.0 {
                let (lx, lz) =
                    map_slice_xz(tv.position, tv.position.y, &m_leg_l.0, &m_leg_l.1, 2.15);
                x_acc += lx * w_leg_l;
                z_acc += lz * w_leg_l;
            }
            if w_leg_r > 0.0 {
                let (rx, rz) =
                    map_slice_xz(tv.position, tv.position.y, &m_leg_r.0, &m_leg_r.1, 2.15);
                x_acc += rx * w_leg_r;
                z_acc += rz * w_leg_r;
            }
            if w_other > 0.0 {
                let piv = other_pivot / w_other;
                let rb = sample_slice_box(&m_torso.0, tv.position.y);
                let wb = sample_slice_box(&m_torso.1, tv.position.y);
                let s_arm = (((wb.hx / rb.hx) + (wb.hz / rb.hz)) * 0.5).clamp(0.88, 1.38);
                let ox = piv.x + delta.x + (tv.position.x - piv.x) * s_arm;
                let oz = piv.z + delta.z + (tv.position.z - piv.z) * s_arm;
                x_acc += ox * w_other;
                z_acc += oz * w_other;
            }
            (x_acc / w_tot, z_acc / w_tot)
        } else {
            (tv.position.x + delta.x, tv.position.z + delta.z)
        };

        let p_unit = Vec3::new(x_unit, y_unit, z_unit);
        side_scores.push(side);
        positions.push(deform_unit_point(p_unit, biped, bulk));
    }

    if wearer.lods.is_empty() {
        return positions;
    }
    let w_lod = &wearer.lods[0];
    let (w_pos, w_nrm) = deform_template_with_relief(w_lod, biped, bulk);
    let w_distal_arm: Vec<bool> = wearer
        .bones
        .iter()
        .map(|b| {
            matches!(
                b.name.as_str(),
                "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
            )
        })
        .collect();
    let vert_is_distal: Vec<bool> = w_lod
        .vertices
        .iter()
        .map(|wv| {
            let mut arm_w = 0.0_f32;
            for k in 0..4 {
                if w_distal_arm
                    .get(usize::from(wv.joint_indices[k]))
                    .copied()
                    .unwrap_or(false)
                {
                    arm_w += wv.joint_weights[k];
                }
            }
            arm_w > 0.45
        })
        .collect();

    const N_BINS: usize = 24;
    let h = biped.height_m.max(0.40);
    let y_scale = N_BINS as f32 / (h * 1.15);
    let max_dist = 0.075 * h;
    let max_dist_sq = max_dist * max_dist;

    #[derive(Clone, Copy)]
    struct BodyTri {
        i0: usize,
        i1: usize,
        i2: usize,
        bmin: Vec3,
        bmax: Vec3,
    }

    let mut bins: Vec<Vec<BodyTri>> = vec![Vec::new(); N_BINS];
    for &[t0, t1, t2] in w_lod.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (usize::from(t0), usize::from(t1), usize::from(t2));
        if !has_distal_arms && (vert_is_distal[i0] || vert_is_distal[i1] || vert_is_distal[i2]) {
            continue;
        }
        let (a, b, c) = (w_pos[i0], w_pos[i1], w_pos[i2]);
        let bmin = a.min(b).min(c) - Vec3::splat(max_dist);
        let bmax = a.max(b).max(c) + Vec3::splat(max_dist);
        let bin0 = (bmin.y * y_scale).floor().clamp(0.0, (N_BINS - 1) as f32) as usize;
        let bin1 = (bmax.y * y_scale).floor().clamp(0.0, (N_BINS - 1) as f32) as usize;
        let tri = BodyTri {
            i0,
            i1,
            i2,
            bmin,
            bmax,
        };
        for bin in &mut bins[bin0..=bin1] {
            bin.push(tri);
        }
    }

    let x_pad = 0.008 * h;
    for (idx, gp) in positions.iter_mut().enumerate() {
        let bi = (gp.y * y_scale).floor().clamp(0.0, (N_BINS - 1) as f32) as usize;
        let side = side_scores[idx];
        let mut best_dist_sq = max_dist_sq;
        let mut best_hit: Option<(Vec3, Vec3)> = None;

        for tri in &bins[bi] {
            if gp.x < tri.bmin.x
                || gp.x > tri.bmax.x
                || gp.z < tri.bmin.z
                || gp.z > tri.bmax.z
                || gp.y < tri.bmin.y
                || gp.y > tri.bmax.y
            {
                continue;
            }
            if side > 0.35 && tri.bmax.x - max_dist < -x_pad {
                continue;
            }
            if side < -0.35 && tri.bmin.x + max_dist > x_pad {
                continue;
            }
            let (q, bary) =
                closest_point_on_triangle(*gp, w_pos[tri.i0], w_pos[tri.i1], w_pos[tri.i2]);
            let d_sq = (*gp - q).length_squared();
            if d_sq < best_dist_sq {
                let n_raw =
                    w_nrm[tri.i0] * bary[0] + w_nrm[tri.i1] * bary[1] + w_nrm[tri.i2] * bary[2];
                if let Some(n_q) = n_raw.try_normalize() {
                    best_dist_sq = d_sq;
                    best_hit = Some((q, n_q));
                }
            }
        }

        if let Some((q, n_q)) = best_hit {
            let min_clear = if lod_mesh.vertices[idx].position.y <= 0.19 {
                0.0018 * h
            } else {
                0.0024 * h
            };
            let signed = (*gp - q).dot(n_q);
            if signed < min_clear {
                *gp += n_q * (min_clear - signed);
                if lod_mesh.vertices[idx].position.y < 0.015 {
                    gp.y = gp.y.max(0.0);
                }
            }
        }
    }

    positions
}

/// Builds a deformed GPU-skinned [`ProcObjectMesh`] for a baked `.ahmt` gear or armor
/// template fitted to a wearing actor's [`BipedSpec`] proportions and canonical skeleton.
///
/// Uses the exact same parametric deformation as the wearing humanoid body so one `.ahmt`
/// armor asset fits tall, short, slim, and bulky characters without clipping.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{
///     ActorMaterialSpec, BipedSpec, HumanoidTemplate, ProceduralActorSpec, ProceduralModelSpec,
/// };
/// use acrux_terrain::procgen::{
///     ProcLod, build_skinned_gear_mesh, load_builtin_template,
/// };
///
/// if let Some(tmpl) = load_builtin_template(HumanoidTemplate::FemaleRegular) {
///     let actor = ProceduralActorSpec::default();
///     let bones = ProceduralModelSpec::Actor(actor.clone()).expected_bone_names();
///     let mesh = build_skinned_gear_mesh(
///         tmpl,
///         &BipedSpec::default(),
///         1,
///         ProcLod::Lod0,
///         &bones,
///         &ActorMaterialSpec::default(),
///     );
///     assert!(!mesh.is_empty());
///     assert!(mesh.submeshes[0].is_skinned());
/// }
/// ```
#[must_use]
pub fn build_skinned_gear_mesh(
    gear: &HumanoidTemplateData,
    biped: &BipedSpec,
    seed: u64,
    lod: ProcLod,
    target_bone_names: &[String],
    material: &ActorMaterialSpec,
) -> ProcObjectMesh {
    if gear.lods.is_empty() {
        return ProcObjectMesh::empty();
    }
    let jitter =
        (value_noise_3d(Vec3::new(1.43, 0.71, 1.37), seed ^ 0xA1B2_C3D4) * 2.0 - 1.0) * 0.03;
    let bulk = biped.build_bulk * (1.0 + jitter);

    let target_map: BTreeMap<&str, u16> = target_bone_names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i as u16))
        .collect();
    let fallback_bone = target_map.get("hips").copied().unwrap_or(0);
    let bone_remap: Vec<u16> = gear
        .bones
        .iter()
        .map(|tb| {
            target_map
                .get(tb.name.as_str())
                .copied()
                .unwrap_or(fallback_bone)
        })
        .collect();

    let lod_idx = match lod {
        ProcLod::Lod0 => 0,
        ProcLod::Lod1 => 1.min(gear.lods.len().saturating_sub(1)),
    };
    let lod_mesh = &gear.lods[lod_idx];
    let deformed_positions = retarget_and_clear_gear_positions(gear, lod_mesh, biped, bulk);
    let smooth_normals =
        recompute_smooth_normals(&deformed_positions, &lod_mesh.indices, &lod_mesh.vertices);

    let mut sub = ProcSubMesh::new(ProceduralSurfaceKind::ActorTrim);
    sub.base_color = material.base_color;
    sub.roughness = material.roughness.clamp(0.04, 1.0);
    sub.metallic = material.metallic.clamp(0.0, 1.0);
    sub.emissive = material.emissive;
    sub.positions.reserve(lod_mesh.vertices.len());
    sub.normals.reserve(lod_mesh.vertices.len());
    sub.uvs.reserve(lod_mesh.vertices.len());
    sub.wind_weights.reserve(lod_mesh.vertices.len());
    sub.colors.reserve(lod_mesh.vertices.len());
    sub.joint_indices.reserve(lod_mesh.vertices.len());
    sub.joint_weights.reserve(lod_mesh.vertices.len());

    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    for (i, tv) in lod_mesh.vertices.iter().enumerate() {
        let p = deformed_positions[i];
        let n = smooth_normals[i];
        let shade = tv.ao.clamp(0.55, 1.0);
        for axis in 0..3 {
            bounds_min[axis] = bounds_min[axis].min(p[axis]);
            bounds_max[axis] = bounds_max[axis].max(p[axis]);
        }
        sub.positions.push([p.x, p.y, p.z]);
        sub.normals.push([n.x, n.y, n.z]);
        sub.uvs.push(tv.uv);
        sub.wind_weights.push([p.y.max(0.0), 0.0]);
        sub.colors.push([shade, shade, shade, 1.0]);
        sub.joint_indices.push(tv.joint_indices.map(|ji| {
            bone_remap
                .get(usize::from(ji))
                .copied()
                .unwrap_or(fallback_bone)
        }));
        sub.joint_weights.push(tv.joint_weights);
    }
    sub.indices
        .extend(lod_mesh.indices.iter().map(|&idx| u32::from(idx)));

    if sub.indices.is_empty() {
        return ProcObjectMesh::empty();
    }
    ProcObjectMesh {
        submeshes: vec![sub],
        bounds_min,
        bounds_max,
    }
}

/// Returns `true` when `template` uses the body-derived second-skin generator
/// ([`build_second_skin_gear_mesh`]) for tight anatomical garments that conform
/// 1:1 to every [`HumanoidTemplate`] build without bulkiness.
#[must_use]
pub const fn uses_second_skin_generator(template: GearTemplate) -> bool {
    matches!(
        template,
        GearTemplate::FemaleLeatherPants
            | GearTemplate::LeatherBoots
            | GearTemplate::ThighHighBoots
            | GearTemplate::LeatherGloves
    )
}

/// Generates a form-fitting, body-derived GPU-skinned [`ProcObjectMesh`] directly from
/// the wearer's own [`HumanoidTemplate`] mesh for tight-fitting garments (`FemaleLeatherPants`,
/// `LeatherBoots`, `ThighHighBoots`, `LeatherGloves`).
///
/// Shares 1:1 anatomical contours (offset outward by 2.4–4.6 mm along smooth normals) and
/// 1:1 bone weights with the wearer's body mesh, plus sculpted cuffs, waistbands, soles,
/// and closed rim bevels so tight gear fits all 10 humanoid builds like a second skin.
/// Returns `None` if `template` is not a second-skin garment or if `biped.template` is
/// [`HumanoidTemplate::ProceduralLoft`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{
///     ActorMaterialSpec, BipedSpec, BodyPlan, GearTemplate, HumanoidTemplate,
///     ProceduralActorSpec, ProceduralModelSpec,
/// };
/// use acrux_terrain::procgen::{ProcLod, build_second_skin_gear_mesh};
///
/// let biped = BipedSpec {
///     template: HumanoidTemplate::FemaleThin,
///     ..BipedSpec::default()
/// };
/// let actor = ProceduralActorSpec {
///     body_plan: BodyPlan::Biped(biped.clone()),
///     ..ProceduralActorSpec::default()
/// };
/// let bones = ProceduralModelSpec::Actor(actor).expected_bone_names();
/// let pants = build_second_skin_gear_mesh(
///     GearTemplate::FemaleLeatherPants,
///     &biped,
///     1,
///     ProcLod::Lod0,
///     &bones,
///     &ActorMaterialSpec::default(),
///     &ActorMaterialSpec::default(),
/// );
/// assert!(pants.is_some());
/// if let Some(m) = pants {
///     assert!(!m.is_empty());
///     assert!(m.submeshes[0].is_skinned());
/// }
/// ```
#[must_use]
pub fn build_second_skin_gear_mesh(
    template: GearTemplate,
    biped: &BipedSpec,
    seed: u64,
    lod: ProcLod,
    target_bone_names: &[String],
    primary: &ActorMaterialSpec,
    trim: &ActorMaterialSpec,
) -> Option<ProcObjectMesh> {
    if !uses_second_skin_generator(template) {
        return None;
    }
    let wearer = load_builtin_template(biped.template)?;
    if wearer.lods.is_empty() {
        return None;
    }

    let h = biped.height_m.max(0.40);
    let jitter =
        (value_noise_3d(Vec3::new(1.43, 0.71, 1.37), seed ^ 0xA1B2_C3D4) * 2.0 - 1.0) * 0.03;
    let bulk = biped.build_bulk * (1.0 + jitter);

    let target_map: BTreeMap<&str, u16> = target_bone_names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i as u16))
        .collect();
    let fallback_bone = target_map.get("hips").copied().unwrap_or(0);
    let bone_remap: Vec<u16> = wearer
        .bones
        .iter()
        .map(|tb| {
            target_map
                .get(tb.name.as_str())
                .copied()
                .unwrap_or(fallback_bone)
        })
        .collect();

    let lod_idx = match lod {
        ProcLod::Lod0 => 0,
        ProcLod::Lod1 => 1.min(wearer.lods.len().saturating_sub(1)),
    };
    let lod_mesh = &wearer.lods[lod_idx];
    // Start from the pure, un-bulged anatomical body surface so tight gear never inherits
    // bare-body waist/ankle relief bumps.
    let (body_pos, body_nrm) = deform_template_with_mask(
        lod_mesh,
        biped,
        bulk,
        BodyCoverageMask {
            suppress_waist_relief: true,
            suppress_boot_relief: true,
            ..BodyCoverageMask::default()
        },
    );

    let unit_bind = compute_template_bind_world(&wearer.bones);
    let bone_pos = |name: &str| -> Option<Vec3> {
        wearer
            .bones
            .iter()
            .position(|b| b.name == name)
            .map(|i| unit_bind[i].0)
    };
    let elbow_l = bone_pos("forearm_l").unwrap_or(Vec3::new(0.20, 0.68, 0.0));
    let wrist_l = bone_pos("hand_l").unwrap_or(Vec3::new(0.29, 0.58, 0.0));
    let elbow_r = bone_pos("forearm_r").unwrap_or(Vec3::new(-0.20, 0.68, 0.0));
    let wrist_r = bone_pos("hand_r").unwrap_or(Vec3::new(-0.29, 0.58, 0.0));

    let forearm_proj = |p_u: Vec3| -> f32 {
        let (el, wr) = if p_u.x >= 0.0 {
            (elbow_l, wrist_l)
        } else {
            (elbow_r, wrist_r)
        };
        let axis = wr - el;
        let len_sq = axis.length_squared().max(1e-6);
        (p_u - el).dot(axis) / len_sq
    };

    let bone_w = |tv: &TemplateVertex, pred: fn(&str) -> bool| -> f32 {
        let mut s = 0.0_f32;
        for k in 0..4 {
            let w = tv.joint_weights[k];
            if w > 0.0
                && let Some(b) = wearer.bones.get(usize::from(tv.joint_indices[k]))
                && pred(b.name.as_str())
            {
                s += w;
            }
        }
        s
    };

    // 1. Build a clippable vertex soup from the wearer's body and clip triangles against
    //    exact horizontal/forearm planes so cuffs, waistbands, and boot soles are razor-straight.
    #[derive(Clone, Copy)]
    struct ClipVert {
        unit_pos: Vec3,
        body_pos: Vec3,
        body_nrm: Vec3,
        uv: [f32; 2],
        ao: f32,
        joint_indices: [u16; 4],
        joint_weights: [f32; 4],
    }

    let lerp_vert = |a: ClipVert, b: ClipVert, t: f32| -> ClipVert {
        let u = t.clamp(0.0, 1.0);
        // Merge influencing joints from both endpoints and keep top 4 normalized weights.
        let mut combined: [(u16, f32); 8] = [(0, 0.0); 8];
        let mut len = 0usize;
        let mut push_w = |ji: u16, w: f32| {
            if w <= 1e-6 {
                return;
            }
            for item in combined.iter_mut().take(len) {
                if item.0 == ji {
                    item.1 += w;
                    return;
                }
            }
            if len < 8 {
                combined[len] = (ji, w);
                len += 1;
            }
        };
        for k in 0..4 {
            push_w(a.joint_indices[k], a.joint_weights[k] * (1.0 - u));
            push_w(b.joint_indices[k], b.joint_weights[k] * u);
        }
        combined[..len].sort_by(|x, y| y.1.total_cmp(&x.1));
        let mut ji = [fallback_bone; 4];
        let mut jw = [0.0_f32; 4];
        let mut sum = 0.0_f32;
        for k in 0..4.min(len) {
            ji[k] = combined[k].0;
            jw[k] = combined[k].1;
            sum += jw[k];
        }
        if sum > 1e-6 {
            for w in &mut jw {
                *w /= sum;
            }
        } else {
            jw[0] = 1.0;
        }
        ClipVert {
            unit_pos: a.unit_pos.lerp(b.unit_pos, u),
            body_pos: a.body_pos.lerp(b.body_pos, u),
            body_nrm: a
                .body_nrm
                .lerp(b.body_nrm, u)
                .try_normalize()
                .unwrap_or(a.body_nrm),
            uv: [
                a.uv[0] + (b.uv[0] - a.uv[0]) * u,
                a.uv[1] + (b.uv[1] - a.uv[1]) * u,
            ],
            ao: a.ao + (b.ao - a.ao) * u,
            joint_indices: ji,
            joint_weights: jw,
        }
    };

    let clip_tris_keep_ge = |tris: Vec<[ClipVert; 3]>,
                             scalar: &dyn Fn(ClipVert) -> f32,
                             cut: f32|
     -> Vec<[ClipVert; 3]> {
        let mut out = Vec::with_capacity(tris.len());
        for tri in tris {
            let d = [
                scalar(tri[0]) - cut,
                scalar(tri[1]) - cut,
                scalar(tri[2]) - cut,
            ];
            let mut poly: [ClipVert; 4] = [tri[0]; 4];
            let mut n = 0usize;
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (vi, vj) = (tri[i], tri[j]);
                let (di, dj) = (d[i], d[j]);
                if di >= 0.0 && n < 4 {
                    poly[n] = vi;
                    n += 1;
                }
                if (di >= 0.0) != (dj >= 0.0) && n < 4 {
                    let denom = di - dj;
                    let t = if denom.abs() > 1e-7 { di / denom } else { 0.5 };
                    poly[n] = lerp_vert(vi, vj, t);
                    n += 1;
                }
            }
            if n >= 3 {
                out.push([poly[0], poly[1], poly[2]]);
            }
            if n == 4 {
                out.push([poly[0], poly[2], poly[3]]);
            }
        }
        out
    };

    let mut base_verts: Vec<ClipVert> = Vec::with_capacity(lod_mesh.vertices.len());
    for (i, tv) in lod_mesh.vertices.iter().enumerate() {
        base_verts.push(ClipVert {
            unit_pos: tv.position,
            body_pos: body_pos[i],
            body_nrm: body_nrm[i],
            uv: tv.uv,
            ao: tv.ao,
            joint_indices: tv.joint_indices.map(|ji| {
                bone_remap
                    .get(usize::from(ji))
                    .copied()
                    .unwrap_or(fallback_bone)
            }),
            joint_weights: tv.joint_weights,
        });
    }

    let mut raw_tris: Vec<[ClipVert; 3]> = Vec::new();
    for &[t0, t1, t2] in lod_mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (usize::from(t0), usize::from(t1), usize::from(t2));
        let (v0, v1, v2) = (
            &lod_mesh.vertices[i0],
            &lod_mesh.vertices[i1],
            &lod_mesh.vertices[i2],
        );
        let c = (v0.position + v1.position + v2.position) / 3.0;
        let arm_w = (bone_w(v0, |n| {
            matches!(
                n,
                "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
            )
        }) + bone_w(v1, |n| {
            matches!(
                n,
                "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
            )
        }) + bone_w(v2, |n| {
            matches!(
                n,
                "upper_arm_l" | "upper_arm_r" | "forearm_l" | "forearm_r" | "hand_l" | "hand_r"
            )
        })) / 3.0;
        let keep_broad = match template {
            GearTemplate::FemaleLeatherPants => (0.02..=0.62).contains(&c.y) && arm_w < 0.25,
            GearTemplate::LeatherBoots => {
                let leg_w = (bone_w(v0, |n| {
                    matches!(n, "shin_l" | "shin_r" | "foot_l" | "foot_r")
                }) + bone_w(v1, |n| {
                    matches!(n, "shin_l" | "shin_r" | "foot_l" | "foot_r")
                }) + bone_w(v2, |n| {
                    matches!(n, "shin_l" | "shin_r" | "foot_l" | "foot_r")
                })) / 3.0;
                c.y <= 0.32 && leg_w > 0.35
            }
            GearTemplate::ThighHighBoots => {
                let leg_w = (bone_w(v0, |n| {
                    matches!(
                        n,
                        "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
                    )
                }) + bone_w(v1, |n| {
                    matches!(
                        n,
                        "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
                    )
                }) + bone_w(v2, |n| {
                    matches!(
                        n,
                        "thigh_l" | "thigh_r" | "shin_l" | "shin_r" | "foot_l" | "foot_r"
                    )
                })) / 3.0;
                c.y <= 0.44 && leg_w > 0.50 && (c.y < 0.30 || c.x.abs() > 0.008)
            }
            GearTemplate::LeatherGloves => {
                let hand_w = (bone_w(v0, |n| matches!(n, "hand_l" | "hand_r"))
                    + bone_w(v1, |n| matches!(n, "hand_l" | "hand_r"))
                    + bone_w(v2, |n| matches!(n, "hand_l" | "hand_r")))
                    / 3.0;
                let fore_w = (bone_w(v0, |n| matches!(n, "forearm_l" | "forearm_r"))
                    + bone_w(v1, |n| matches!(n, "forearm_l" | "forearm_r"))
                    + bone_w(v2, |n| matches!(n, "forearm_l" | "forearm_r")))
                    / 3.0;
                hand_w > 0.02 || (fore_w > 0.20 && forearm_proj(c) >= 0.15)
            }
            _ => false,
        };
        if keep_broad {
            raw_tris.push([base_verts[i0], base_verts[i1], base_verts[i2]]);
        }
    }

    // Apply exact plane clips so every cuff, waistband, and hem is a razor-straight line.
    let clipped_tris = match template {
        GearTemplate::FemaleLeatherPants => {
            let t1 = clip_tris_keep_ge(raw_tris, &|v| v.unit_pos.y, 0.058);
            clip_tris_keep_ge(t1, &|v| -v.unit_pos.y, -0.572)
        }
        GearTemplate::LeatherBoots => clip_tris_keep_ge(raw_tris, &|v| -v.unit_pos.y, -0.242),
        GearTemplate::ThighHighBoots => clip_tris_keep_ge(raw_tris, &|v| -v.unit_pos.y, -0.372),
        GearTemplate::LeatherGloves => {
            clip_tris_keep_ge(raw_tris, &|v| forearm_proj(v.unit_pos), 0.44)
        }
        _ => Vec::new(),
    };
    if clipped_tris.is_empty() {
        return None;
    }

    // Weld identical clipped vertices by quantized spatial key so normals and boundary edges match cleanly.
    let mut verts: Vec<ClipVert> = Vec::with_capacity(clipped_tris.len());
    let mut weld_map: HashMap<(i32, i32, i32), usize> = HashMap::new();
    let mut selected_tris: Vec<[usize; 3]> = Vec::with_capacity(clipped_tris.len());
    for tri in clipped_tris {
        let mut idxs = [0usize; 3];
        for k in 0..3 {
            let p = tri[k].unit_pos;
            let key = (
                (p.x * 20_000.0).round() as i32,
                (p.y * 20_000.0).round() as i32,
                (p.z * 20_000.0).round() as i32,
            );
            idxs[k] = *weld_map.entry(key).or_insert_with(|| {
                let idx = verts.len();
                verts.push(tri[k]);
                idx
            });
        }
        if idxs[0] != idxs[1] && idxs[1] != idxs[2] && idxs[2] != idxs[0] {
            selected_tris.push(idxs);
        }
    }
    if selected_tris.is_empty() {
        return None;
    }

    // 2. Compute sleek offset, seam crease AO, and subtle sole/cuff shaping per welded vertex.
    let mut gear_pos: Vec<Vec3> = Vec::with_capacity(verts.len());
    let mut gear_ao: Vec<f32> = Vec::with_capacity(verts.len());
    let mut is_trim_vert: Vec<bool> = Vec::with_capacity(verts.len());

    for cv in &verts {
        let p = cv.body_pos;
        let n = cv.body_nrm;
        let y_u = cv.unit_pos.y;
        let (offset, ao_mul, trim_flag) = match template {
            GearTemplate::FemaleLeatherPants => {
                let base = 0.0017 * h;
                let waist_band = smoothstep01(0.535, 0.548, y_u);
                let hem_band = 1.0 - smoothstep01(0.062, 0.076, y_u);
                let waist_crease = 1.0 - 0.18 * (-((y_u - 0.535) / 0.008).powi(2)).exp();
                let side_seam = 1.0 - 0.07 * smoothstep01(0.84, 0.96, n.x.abs());
                (
                    base + waist_band * 0.0018 * h + hem_band * 0.0008 * h,
                    waist_crease * side_seam,
                    false,
                )
            }
            GearTemplate::LeatherBoots => {
                let base = 0.0024 * h;
                let sole = 1.0 - smoothstep01(0.012, 0.022, y_u);
                let cuff = smoothstep01(0.208, 0.226, y_u);
                let cuff_crease = 1.0 - 0.22 * (-((y_u - 0.208) / 0.008).powi(2)).exp();
                let sole_crease = 1.0 - 0.18 * (-((y_u - 0.020) / 0.006).powi(2)).exp();
                (
                    base + sole * 0.0016 * h + cuff * 0.0024 * h,
                    cuff_crease * sole_crease,
                    y_u <= 0.018,
                )
            }
            GearTemplate::ThighHighBoots => {
                // Slightly outside FemaleLeatherPants (+0.0017H) so pants tuck cleanly inside.
                let base = 0.0028 * h;
                let sole = 1.0 - smoothstep01(0.012, 0.022, y_u);
                let cuff = smoothstep01(0.338, 0.356, y_u);
                let cuff_crease = 1.0 - 0.22 * (-((y_u - 0.338) / 0.009).powi(2)).exp();
                let sole_crease = 1.0 - 0.18 * (-((y_u - 0.020) / 0.006).powi(2)).exp();
                let knee_shade = 1.0 - 0.08 * (-((y_u - 0.245) / 0.018).powi(2)).exp();
                (
                    base + sole * 0.0016 * h + cuff * 0.0024 * h,
                    cuff_crease * sole_crease * knee_shade,
                    y_u <= 0.018,
                )
            }
            GearTemplate::LeatherGloves => {
                let proj = forearm_proj(cv.unit_pos);
                let hand_tight = 0.0015 * h;
                let cuff_flare = (1.0 - smoothstep01(0.44, 0.80, proj)) * 0.0022 * h;
                let wrist_strap = (-((proj - 0.86) / 0.06).powi(2)).exp() * 0.0011 * h;
                let wrist_crease = 1.0 - 0.18 * (-((proj - 0.78) / 0.045).powi(2)).exp();
                (hand_tight + cuff_flare + wrist_strap, wrist_crease, false)
            }
            _ => (0.002 * h, 1.0, false),
        };
        let mut gp = p + n * offset;
        if matches!(
            template,
            GearTemplate::LeatherBoots | GearTemplate::ThighHighBoots
        ) && y_u < 0.018
        {
            gp.y = gp.y.max(0.0);
        }
        gear_pos.push(gp);
        gear_ao.push((cv.ao * ao_mul).clamp(0.55, 1.0));
        is_trim_vert.push(trim_flag);
    }

    // Recompute crisp normals over the selected garment surface only.
    let mut g_nrm = vec![Vec3::ZERO; verts.len()];
    for &[i0, i1, i2] in &selected_tris {
        let fnrm = (gear_pos[i1] - gear_pos[i0]).cross(gear_pos[i2] - gear_pos[i0]);
        g_nrm[i0] += fnrm;
        g_nrm[i1] += fnrm;
        g_nrm[i2] += fnrm;
    }
    for (i, n) in g_nrm.iter_mut().enumerate() {
        *n = if n.length_squared() > 1e-10 {
            n.normalize()
        } else {
            verts[i].body_nrm
        };
    }

    // 3. Emit primary + optional trim (boot sole) submeshes with exact 1:1 bone weights.
    let make_sub = |surface: ProceduralSurfaceKind, mat: &ActorMaterialSpec| {
        let mut s = ProcSubMesh::new(surface);
        s.base_color = mat.base_color;
        s.roughness = mat.roughness.clamp(0.04, 1.0);
        s.metallic = mat.metallic.clamp(0.0, 1.0);
        s.emissive = mat.emissive;
        s
    };
    let sole_mat = ActorMaterialSpec {
        base_color: [
            (trim.base_color[0] * 0.42).clamp(0.05, 0.25),
            (trim.base_color[1] * 0.42).clamp(0.04, 0.20),
            (trim.base_color[2] * 0.42).clamp(0.03, 0.16),
            1.0,
        ],
        roughness: 0.90,
        metallic: 0.02,
        emissive: [0.0, 0.0, 0.0, 0.0],
    };
    let mut main_sub = make_sub(ProceduralSurfaceKind::ActorPrimary, primary);
    let mut sole_sub = make_sub(ProceduralSurfaceKind::ActorTrim, &sole_mat);
    let mut main_remap: HashMap<usize, u32> = HashMap::new();
    let mut sole_remap: HashMap<usize, u32> = HashMap::new();

    let push_vert = |sub: &mut ProcSubMesh,
                     remap: &mut HashMap<usize, u32>,
                     vi: usize,
                     pos: Vec3,
                     nrm: Vec3,
                     ao: f32|
     -> u32 {
        if let Some(&existing) = remap.get(&vi) {
            return existing;
        }
        let cv = &verts[vi];
        let out_i = sub.positions.len() as u32;
        sub.positions.push([pos.x, pos.y, pos.z]);
        sub.normals.push([nrm.x, nrm.y, nrm.z]);
        sub.uvs.push(cv.uv);
        sub.wind_weights.push([pos.y.max(0.0), 0.0]);
        sub.colors.push([ao, ao, ao, 1.0]);
        sub.joint_indices.push(cv.joint_indices);
        sub.joint_weights.push(cv.joint_weights);
        remap.insert(vi, out_i);
        out_i
    };

    // Track undirected edges to find open cuff/waistband boundaries for closed 3D rim bevels.
    let mut edge_counts: HashMap<(usize, usize), u32> = HashMap::new();
    for &[i0, i1, i2] in &selected_tris {
        for &(a, b) in &[(i0, i1), (i1, i2), (i2, i0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
        let use_sole = is_trim_vert[i0] && is_trim_vert[i1] && is_trim_vert[i2];
        let (sub, remap) = if use_sole {
            (&mut sole_sub, &mut sole_remap)
        } else {
            (&mut main_sub, &mut main_remap)
        };
        let o0 = push_vert(sub, remap, i0, gear_pos[i0], g_nrm[i0], gear_ao[i0]);
        let o1 = push_vert(sub, remap, i1, gear_pos[i1], g_nrm[i1], gear_ao[i1]);
        let o2 = push_vert(sub, remap, i2, gear_pos[i2], g_nrm[i2], gear_ao[i2]);
        sub.indices.extend_from_slice(&[o0, o1, o2]);
    }

    // 4. Close open cuff/waistband edges with an inward thickness bevel back to the body surface.
    let mut inner_remap: HashMap<usize, u32> = HashMap::new();
    let push_inner = |sub: &mut ProcSubMesh, remap: &mut HashMap<usize, u32>, vi: usize| -> u32 {
        if let Some(&existing) = remap.get(&vi) {
            return existing;
        }
        let cv = &verts[vi];
        let p_in = cv.body_pos - cv.body_nrm * (0.0005 * h);
        let n_in = (cv.body_pos - gear_pos[vi])
            .try_normalize()
            .unwrap_or(cv.body_nrm);
        let out_i = sub.positions.len() as u32;
        sub.positions.push([p_in.x, p_in.y, p_in.z]);
        sub.normals.push([n_in.x, n_in.y, n_in.z]);
        sub.uvs.push(cv.uv);
        sub.wind_weights.push([p_in.y.max(0.0), 0.0]);
        sub.colors.push([0.60, 0.60, 0.60, 1.0]);
        sub.joint_indices.push(cv.joint_indices);
        sub.joint_weights.push(cv.joint_weights);
        remap.insert(vi, out_i);
        out_i
    };

    for &[i0, i1, i2] in &selected_tris {
        for &(a, b) in &[(i0, i1), (i1, i2), (i2, i0)] {
            let key = if a < b { (a, b) } else { (b, a) };
            if edge_counts.get(&key).copied().unwrap_or(0) != 1 {
                continue;
            }
            if is_trim_vert[a] && is_trim_vert[b] {
                continue;
            }
            let oa = push_vert(
                &mut main_sub,
                &mut main_remap,
                a,
                gear_pos[a],
                g_nrm[a],
                gear_ao[a],
            );
            let ob = push_vert(
                &mut main_sub,
                &mut main_remap,
                b,
                gear_pos[b],
                g_nrm[b],
                gear_ao[b],
            );
            let ia = push_inner(&mut main_sub, &mut inner_remap, a);
            let ib = push_inner(&mut main_sub, &mut inner_remap, b);
            main_sub
                .indices
                .extend_from_slice(&[oa, ib, ob, oa, ia, ib]);
        }
    }

    let mut submeshes = Vec::new();
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    for sub in [main_sub, sole_sub] {
        if sub.indices.is_empty() {
            continue;
        }
        for p in &sub.positions {
            for axis in 0..3 {
                bounds_min[axis] = bounds_min[axis].min(p[axis]);
                bounds_max[axis] = bounds_max[axis].max(p[axis]);
            }
        }
        submeshes.push(sub);
    }
    if submeshes.is_empty() {
        return None;
    }
    Some(ProcObjectMesh {
        submeshes,
        bounds_min,
        bounds_max,
    })
}

/// Builds an unskinned preview [`ProcObjectMesh`] from an `.ahmt` template scaled to `height_m`.
///
/// Used by SDK previews and static model fallbacks when rendering an `.ahmt` outside a live skeleton.
#[must_use]
pub fn build_static_ahmt_mesh(
    template: &HumanoidTemplateData,
    height_m: f32,
    lod: ProcLod,
) -> ProcObjectMesh {
    let biped = BipedSpec {
        height_m: height_m.clamp(0.40, 4.50),
        ..BipedSpec::default()
    };
    let names: Vec<String> = template.bones.iter().map(|b| b.name.clone()).collect();
    let mut mesh = build_skinned_gear_mesh(
        template,
        &biped,
        1,
        lod,
        &names,
        &ActorMaterialSpec::default(),
    );
    for sub in &mut mesh.submeshes {
        sub.joint_indices.clear();
        sub.joint_weights.clear();
    }
    mesh
}

/// Evaluates linear-blend skinning for `skinned_mesh` given posed world bone matrices
/// and `inverse_bind_poses`.
pub(crate) fn evaluate_skinned_object_mesh(
    skinned_mesh: &ProcObjectMesh,
    bone_world_matrices: &[Mat4],
    inverse_bind_poses: &[Mat4],
) -> ProcObjectMesh {
    let skin_mats: Vec<Mat4> = bone_world_matrices
        .iter()
        .zip(inverse_bind_poses.iter())
        .map(|(&world, &ibm)| world * ibm)
        .collect();

    let mut submeshes = Vec::with_capacity(skinned_mesh.submeshes.len());
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    let mut has_verts = false;

    for src in &skinned_mesh.submeshes {
        if src.indices.is_empty() || src.positions.is_empty() {
            continue;
        }
        let mut dst = ProcSubMesh::new(src.surface);
        dst.base_color = src.base_color;
        dst.roughness = src.roughness;
        dst.metallic = src.metallic;
        dst.emissive = src.emissive;
        dst.positions.reserve(src.positions.len());
        dst.normals.reserve(src.normals.len());
        dst.uvs.extend_from_slice(&src.uvs);
        dst.wind_weights.extend_from_slice(&src.wind_weights);
        dst.colors.extend_from_slice(&src.colors);
        dst.indices.extend_from_slice(&src.indices);

        let is_skinned = src.is_skinned();
        for i in 0..src.positions.len() {
            let p_bind = Vec3::from_array(src.positions[i]);
            let n_bind = Vec3::from_array(src.normals[i]);
            let (p_out, n_out) = if is_skinned {
                let ji = src.joint_indices[i];
                let jw = src.joint_weights[i];
                let mut p_acc = Vec3::ZERO;
                let mut n_acc = Vec3::ZERO;
                for k in 0..4 {
                    let w = jw[k];
                    if w <= 0.0 {
                        continue;
                    }
                    let m = skin_mats
                        .get(usize::from(ji[k]))
                        .copied()
                        .unwrap_or(Mat4::IDENTITY);
                    p_acc += m.transform_point3(p_bind) * w;
                    n_acc += m.transform_vector3(n_bind) * w;
                }
                let n = if n_acc.length_squared() > 1e-10 {
                    n_acc.normalize()
                } else {
                    Vec3::Y
                };
                (p_acc, n)
            } else {
                (p_bind, n_bind)
            };

            has_verts = true;
            for axis in 0..3 {
                let c = p_out[axis];
                bounds_min[axis] = bounds_min[axis].min(c);
                bounds_max[axis] = bounds_max[axis].max(c);
            }
            dst.positions.push([p_out.x, p_out.y, p_out.z]);
            dst.normals.push([n_out.x, n_out.y, n_out.z]);
        }
        submeshes.push(dst);
    }

    if !has_verts {
        return ProcObjectMesh::empty();
    }
    ProcObjectMesh {
        submeshes,
        bounds_min,
        bounds_max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procgen::{build_actor_rig, flatten_actor_rig, pose_actor_rig};
    use acrux_domain::models::AnimationAction;
    use acrux_domain::procedural::{ActorAttachment, BodyPlan, HeadgearStyle, MaterialSlot};

    #[test]
    fn test_parse_humanoid_template_with_invalid_buffers_returns_expected_error() {
        let mut bad_ver = Vec::new();
        bad_ver.extend_from_slice(b"AHMT");
        bad_ver.extend_from_slice(&99_u32.to_le_bytes());
        bad_ver.extend_from_slice(&1.8_f32.to_le_bytes());
        bad_ver.extend_from_slice(&1_u16.to_le_bytes());
        bad_ver.extend_from_slice(&1_u16.to_le_bytes());

        let mut empty_counts = Vec::new();
        empty_counts.extend_from_slice(b"AHMT");
        empty_counts.extend_from_slice(&1_u32.to_le_bytes());
        empty_counts.extend_from_slice(&1.8_f32.to_le_bytes());
        empty_counts.extend_from_slice(&0_u16.to_le_bytes());
        empty_counts.extend_from_slice(&1_u16.to_le_bytes());

        let mut bad_parent = Vec::new();
        bad_parent.extend_from_slice(b"AHMT");
        bad_parent.extend_from_slice(&1_u32.to_le_bytes());
        bad_parent.extend_from_slice(&1.8_f32.to_le_bytes());
        bad_parent.extend_from_slice(&1_u16.to_le_bytes());
        bad_parent.extend_from_slice(&1_u16.to_le_bytes());
        bad_parent.extend_from_slice(&4_u16.to_le_bytes());
        bad_parent.extend_from_slice(b"root");
        bad_parent.extend_from_slice(&0_i16.to_le_bytes()); // self-parent violates topological order

        let cases: [(&str, &[u8], HumanoidTemplateError); 5] = [
            (
                "truncated",
                b"AH",
                HumanoidTemplateError::UnexpectedEof { offset: 0 },
            ),
            (
                "bad_magic",
                b"NOPE1234",
                HumanoidTemplateError::InvalidMagic,
            ),
            (
                "bad_version",
                &bad_ver,
                HumanoidTemplateError::UnsupportedVersion(99),
            ),
            (
                "zero_bones",
                &empty_counts,
                HumanoidTemplateError::EmptyTemplate,
            ),
            (
                "bad_parent",
                &bad_parent,
                HumanoidTemplateError::InvalidParentIndex { bone: 0, parent: 0 },
            ),
        ];

        for (label, bytes, expected) in cases {
            assert_eq!(
                parse_humanoid_template(bytes).err(),
                Some(expected),
                "case {label}"
            );
        }
    }

    #[test]
    fn test_build_actor_rig_with_all_builtin_templates_deforms_skins_and_poses_cleanly() {
        let all_templates = [
            HumanoidTemplate::FemaleRegular,
            HumanoidTemplate::FemaleThin,
            HumanoidTemplate::FemaleBrute,
            HumanoidTemplate::FemaleShort,
            HumanoidTemplate::FemaleStout,
            HumanoidTemplate::MaleRegular,
            HumanoidTemplate::MaleThin,
            HumanoidTemplate::MaleBrute,
            HumanoidTemplate::MaleShort,
            HumanoidTemplate::MaleStout,
        ];

        for template in all_templates {
            let spec = ProceduralActorSpec {
                body_plan: BodyPlan::Biped(BipedSpec {
                    template,
                    height_m: 1.76,
                    ..BipedSpec::default()
                }),
                ..ProceduralActorSpec::default()
            };
            let rig0 = build_actor_rig(&spec, 0, ProcLod::Lod0);
            let rig1 = build_actor_rig(&spec, 0, ProcLod::Lod1);
            assert_eq!(rig0.bones.len(), 19, "{template:?} bone count");
            assert_eq!(rig0.inverse_bind_poses.len(), 19, "{template:?} ibm count");
            let Some(ref s0) = rig0.skinned_mesh else {
                panic!("{template:?} LOD0 rig must include skinned_mesh");
            };
            let Some(ref s1) = rig1.skinned_mesh else {
                panic!("{template:?} LOD1 rig must include skinned_mesh");
            };
            assert!(
                (1800..=2500).contains(&s0.triangle_count()),
                "{template:?} unexpected LOD0 tris {}",
                s0.triangle_count()
            );
            assert!(
                (600..=1000).contains(&s1.triangle_count()),
                "{template:?} unexpected LOD1 tris {}",
                s1.triangle_count()
            );
            assert!(s1.triangle_count() < s0.triangle_count());
        }

        let make_spec = |height_m: f32, tail_length_ratio: f32| ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                template: HumanoidTemplate::FemaleRegular,
                height_m,
                tail_length_ratio,
                ..BipedSpec::default()
            }),
            attachments: vec![
                ActorAttachment::Headgear {
                    style: HeadgearStyle::Hood,
                    material: MaterialSlot::Secondary,
                },
                ActorAttachment::Cloak {
                    length_ratio: 0.75,
                    width_ratio: 1.0,
                    tatter: 0.1,
                    material: MaterialSlot::Secondary,
                },
            ],
            ..ProceduralActorSpec::default()
        };

        let spec_short = make_spec(1.50, 0.0);
        let spec_tall = make_spec(2.10, 0.5);

        let rig_lod0 = build_actor_rig(&spec_short, 0, ProcLod::Lod0);
        let rig_lod1 = build_actor_rig(&spec_short, 0, ProcLod::Lod1);
        let rig_tall = build_actor_rig(&spec_tall, 0, ProcLod::Lod0);

        assert_eq!(rig_lod0.bones.len(), 19);
        assert_eq!(rig_lod0.inverse_bind_poses.len(), 19);
        assert_eq!(rig_tall.bones.len(), 22);
        assert_eq!(rig_tall.inverse_bind_poses.len(), 22);

        let Some(ref skin0) = rig_lod0.skinned_mesh else {
            panic!("FemaleRegular rig must include skinned_mesh");
        };
        let Some(ref skin1) = rig_lod1.skinned_mesh else {
            panic!("FemaleRegular LOD1 rig must include skinned_mesh");
        };
        assert!(
            (1800..=2500).contains(&skin0.triangle_count()),
            "unexpected LOD0 triangle count {}",
            skin0.triangle_count()
        );
        assert!(
            (600..=1000).contains(&skin1.triangle_count()),
            "unexpected LOD1 triangle count {}",
            skin1.triangle_count()
        );
        assert!(skin1.triangle_count() < skin0.triangle_count());

        // Adding TorsoGarment on a templated humanoid emits GPU-skinned bodice+skirt geometry
        // on skinned_mesh rather than rigid cylinder barrels on chest/hips bones.
        let mut spec_garment = make_spec(1.76, 0.0);
        spec_garment
            .attachments
            .push(ActorAttachment::TorsoGarment {
                length_ratio: 0.85,
                flare: 0.30,
                material: MaterialSlot::Secondary,
            });
        let rig_garment = build_actor_rig(&spec_garment, 0, ProcLod::Lod0);
        let Some(ref skin_garment) = rig_garment.skinned_mesh else {
            panic!("garment rig must include skinned_mesh");
        };
        assert!(
            skin_garment.triangle_count() > skin0.triangle_count(),
            "TorsoGarment must append skinned garment geometry"
        );
        assert!(
            rig_garment
                .bones
                .iter()
                .find(|b| b.name == "hips")
                .is_some_and(|b| b.mesh.is_empty()),
            "templated humanoid hips bone should not carry rigid cylinder skirt"
        );

        let surfaces: Vec<ProceduralSurfaceKind> =
            skin0.submeshes.iter().map(|s| s.surface).collect();
        assert!(surfaces.contains(&ProceduralSurfaceKind::ActorPrimary));
        assert!(surfaces.contains(&ProceduralSurfaceKind::ActorSecondary));
        assert!(surfaces.contains(&ProceduralSurfaceKind::ActorTrim));

        for sub in &skin0.submeshes {
            assert!(sub.is_skinned());
            for (ji, jw) in sub.joint_indices.iter().zip(&sub.joint_weights) {
                let sum: f32 = jw.iter().sum();
                assert!((sum - 1.0).abs() < 1e-3, "weights must sum to 1, got {sum}");
                for &idx in ji {
                    assert!(usize::from(idx) < rig_lod0.bones.len());
                }
            }
        }

        // Standing rest pose must pull A-pose arms inward and scale height parametrically.
        let flat_short = flatten_actor_rig(&rig_lod0);
        let flat_tall = flatten_actor_rig(&rig_tall);
        assert!(flat_tall.bounds_max[1] > flat_short.bounds_max[1] + 0.50);
        assert!(
            flat_short.bounds_max[0] < skin0.bounds_max[0] - 0.15,
            "standing rest pose should lower A-pose arms from {} to {}",
            skin0.bounds_max[0],
            flat_short.bounds_max[0]
        );

        // Animated walk pose must deform vertices away from idle.
        let idle = pose_actor_rig(&rig_lod0, &spec_short.body_plan, AnimationAction::Idle, 0.0);
        let walk = pose_actor_rig(
            &rig_lod0,
            &spec_short.body_plan,
            AnimationAction::Walk,
            0.25,
        );
        let moved = idle.submeshes.iter().zip(&walk.submeshes).any(|(a, b)| {
            a.positions
                .iter()
                .zip(&b.positions)
                .any(|(pa, pb)| (pa[2] - pb[2]).abs() > 0.05)
        });
        assert!(moved, "walk pose must move skinned humanoid vertices");
    }
}
