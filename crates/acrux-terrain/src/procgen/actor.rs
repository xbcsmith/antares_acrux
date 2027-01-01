// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Parametric articulated procedural actor rig generator.
//!
//! Generates topologically ordered skeletal hierarchies ([`GeneratedActorRig`])
//! for all four [`BodyPlan`] archetypes (`Biped`, `MultiLegged`, `Serpentine`,
//! and `Amorphous`) and all six [`ActorAttachment`] variants (`TorsoGarment`,
//! `Pauldrons`, `Cloak`, `Headgear`, `Horns`, and `DorsalRidge`).
//!
//! Every anatomical segment uses [`MeshBuilder::push_parallel_transport_loft`]
//! with elliptical cross-sections, hemisphere joint caps, and crevice ambient
//! occlusion (`0.55..=1.0`). Material slot colors live on
//! [`ProcSubMesh::base_color`] while vertex RGB holds neutral greyscale AO so
//! downstream shaders tint without double-darkening. `wind_weights[0]` stores
//! exact rest-pose root-space height (`rest_root_y`) for ground-weathering
//! height gating, and `wind_weights[1]` stores cloth or tendril sway weight.

use crate::procgen::actor_pose::evaluate_actor_pose;
use crate::procgen::builder::{
    BoneNodeSpec, GeneratedActorRig, LoftStation, MeshBuilder, ProcLod, ProcObjectMesh,
    ProcSubMesh, value_noise_3d,
};
use crate::procgen::humanoid_template::{
    HumanoidTemplateData, build_biped_from_template, evaluate_skinned_object_mesh,
    load_builtin_template,
};
use acrux_domain::models::AnimationAction;
use acrux_domain::procedural::{
    ActorAttachment, ActorMaterialSpec, AmorphousSpec, BipedSpec, BodyPlan, HeadgearStyle,
    MaterialSlot, MultiLeggedSpec, ProceduralActorSpec, ProceduralModelSpec, ProceduralSurfaceKind,
    SerpentineSpec,
};
use bevy_math::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const AO_MIN: f32 = 0.55;
const AO_CREVICE: f32 = 0.64;
const AO_JOINT: f32 = 0.78;
const AO_MID: f32 = 0.92;
const AO_TOP: f32 = 1.00;
const NEUTRAL_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

const HORN_SALT: u64 = 0x517C_C1B7_2722_0A95;
const CLOAK_SALT: u64 = 0x94D0_49BB_1331_11EB;
const CORE_SALT: u64 = 0xBF58_476D_1CE4_E5B9;
const TENDRIL_SALT: u64 = 0xD1B5_4A32_D192_ED03;

/// Generates a deterministic articulated actor rig for `spec`, `variant_index`,
/// and detail tier `lod`.
///
/// Bone names and topological ordering match
/// [`ProceduralModelSpec::expected_bone_names`] exactly, with `"root"` at index
/// `0` and `parent: None`. Socket bindings come directly from
/// [`ProceduralModelSpec::default_sockets`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{ProceduralActorSpec, ProceduralModelSpec};
/// use acrux_terrain::procgen::{build_actor_rig, ProcLod};
///
/// let spec = ProceduralActorSpec::default();
/// let rig = build_actor_rig(&spec, 0, ProcLod::Lod0);
/// let expected = ProceduralModelSpec::Actor(spec).expected_bone_names();
/// let actual: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();
/// assert_eq!(actual, expected);
/// assert_eq!(rig.bones[0].parent, None);
/// ```
#[must_use]
pub fn build_actor_rig(
    spec: &ProceduralActorSpec,
    variant_index: u8,
    lod: ProcLod,
) -> GeneratedActorRig {
    build_actor_rig_with_template(spec, variant_index, lod, None)
}

/// Generates a deterministic articulated actor rig for `spec`, `variant_index`, and `lod`,
/// optionally supplying a campaign-loaded [`HumanoidTemplateData`] that overrides
/// [`BipedSpec::template`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{HumanoidTemplate, ProceduralActorSpec};
/// use acrux_terrain::procgen::{
///     ProcLod, build_actor_rig_with_template, load_builtin_template,
/// };
///
/// let tmpl = load_builtin_template(HumanoidTemplate::FemaleRegular);
/// let rig = build_actor_rig_with_template(&ProceduralActorSpec::default(), 0, ProcLod::Lod0, tmpl);
/// assert!(rig.skinned_mesh.is_some());
/// ```
#[must_use]
pub fn build_actor_rig_with_template(
    spec: &ProceduralActorSpec,
    variant_index: u8,
    lod: ProcLod,
    custom_template: Option<&HumanoidTemplateData>,
) -> GeneratedActorRig {
    let seed = MeshBuilder::derive_variant_seed(spec.seed, variant_index);
    let sides = match lod {
        ProcLod::Lod0 => 12_usize,
        ProcLod::Lod1 => 6_usize,
    };

    let model_spec = ProceduralModelSpec::Actor(spec.clone());
    let expected_names = model_spec.expected_bone_names();
    let sockets = model_spec.default_sockets();

    let mut bones: Vec<BoneNodeSpec> = Vec::with_capacity(expected_names.len());
    let mut builders: Vec<MeshBuilder> = Vec::with_capacity(expected_names.len());
    let mut index_map: BTreeMap<String, usize> = BTreeMap::new();

    for name in &expected_names {
        let idx = bones.len();
        index_map.insert(name.clone(), idx);
        bones.push(BoneNodeSpec {
            name: name.clone(),
            parent: None,
            rest_translation: Vec3::ZERO,
            rest_rotation: Quat::IDENTITY,
            mesh: ProcObjectMesh::empty(),
        });
        let mut mb = MeshBuilder::new();
        configure_actor_materials(&mut mb, spec);
        builders.push(mb);
    }

    let mut ctx = RigBuildCtx {
        spec,
        seed,
        lod,
        sides,
        uses_template_body: custom_template.is_some(),
        bones: &mut bones,
        builders: &mut builders,
        index_map: &index_map,
    };

    let mut skinned_mesh: Option<ProcObjectMesh> = None;
    let mut inverse_bind_poses: Vec<Mat4> = Vec::new();

    match &spec.body_plan {
        BodyPlan::Biped(b) => {
            if let Some(template) = custom_template.or_else(|| load_builtin_template(b.template)) {
                ctx.uses_template_body = true;
                let built = build_biped_from_template(
                    template,
                    ctx.spec,
                    b,
                    ctx.seed,
                    ctx.lod,
                    ctx.bones,
                    ctx.index_map,
                );
                skinned_mesh = Some(built.skinned_mesh);
                inverse_bind_poses = built.inverse_bind_poses;
                build_biped_tail(&mut ctx, b);
            } else {
                build_biped_skeleton(&mut ctx, b);
            }
        }
        BodyPlan::MultiLegged(q) => build_multi_legged_skeleton(&mut ctx, q),
        BodyPlan::Serpentine(s) => build_serpentine_skeleton(&mut ctx, s),
        BodyPlan::Amorphous(a) => build_amorphous_skeleton(&mut ctx, a),
    }

    for (att_idx, attachment) in spec.attachments.iter().enumerate() {
        apply_attachment(&mut ctx, attachment, att_idx);
    }

    let world_transforms = compute_world_transforms(ctx.bones);
    for (idx, builder) in builders.into_iter().enumerate() {
        let mut mesh = builder.finish();
        let (world_pos, world_rot) = world_transforms[idx];
        bake_rest_root_y(&mut mesh, world_pos, world_rot);
        bones[idx].mesh = mesh;
    }

    if skinned_mesh.is_some() {
        // Ensure inverse_bind_poses stays aligned 1:1 with bones (including any optional tail).
        for (idx, &(world_pos, world_rot)) in world_transforms.iter().enumerate() {
            if idx >= inverse_bind_poses.len() {
                inverse_bind_poses
                    .push(Mat4::from_rotation_translation(world_rot, world_pos).inverse());
            } else if bones[idx].name.starts_with("tail_") {
                inverse_bind_poses[idx] =
                    Mat4::from_rotation_translation(world_rot, world_pos).inverse();
            }
        }
    }

    let head_bounds = compute_head_local_bounds(
        &bones,
        &index_map,
        skinned_mesh.as_ref(),
        &inverse_bind_poses,
    );

    GeneratedActorRig {
        bones,
        sockets,
        skinned_mesh,
        inverse_bind_poses,
        head_bounds,
    }
}

/// Computes the exact `(min, max)` bounding box of the actor's head vertices in
/// `"head"`-bone local coordinates so headgear can be scaled and seated to fit
/// every body type (`MaleRegular`, `MaleStout`, `FemaleThin`, etc.) without clipping.
fn compute_head_local_bounds(
    bones: &[BoneNodeSpec],
    index_map: &BTreeMap<String, usize>,
    skinned_mesh: Option<&ProcObjectMesh>,
    inverse_bind_poses: &[Mat4],
) -> Option<(Vec3, Vec3)> {
    let head_idx = *index_map.get("head")?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut found = false;

    if let Some(mesh) = skinned_mesh
        && let Some(&ibm) = inverse_bind_poses.get(head_idx)
    {
        let target_joint = head_idx as u16;
        let mut strict_pts = Vec::new();
        let mut fallback_pts = Vec::new();
        for sub in &mesh.submeshes {
            if !sub.is_skinned() {
                continue;
            }
            for ((pos, ji), jw) in sub
                .positions
                .iter()
                .zip(&sub.joint_indices)
                .zip(&sub.joint_weights)
            {
                let mut head_w = 0.0_f32;
                for k in 0..4 {
                    if ji[k] == target_joint {
                        head_w += jw[k];
                    }
                }
                if head_w >= 0.45 {
                    let local_p = ibm.transform_point3(Vec3::from_array(*pos));
                    fallback_pts.push(local_p);
                    if head_w >= 0.65 {
                        strict_pts.push(local_p);
                    }
                }
            }
        }
        let pts = if strict_pts.len() >= 8 {
            &strict_pts
        } else {
            &fallback_pts
        };
        if !pts.is_empty() {
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &p in pts {
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
            // Exclude lower neck/trapezius transition vertices when measuring cranium X/Z
            // so thick stout bull-necks do not blow up helmet width.
            let y_cut = min_y + (max_y - min_y) * 0.25;
            min.y = min_y;
            max.y = max_y;
            for &p in pts {
                if p.y >= y_cut {
                    min.x = min.x.min(p.x);
                    max.x = max.x.max(p.x);
                    min.z = min.z.min(p.z);
                    max.z = max.z.max(p.z);
                    found = true;
                }
            }
        }
    } else if let Some(head_bone) = bones.get(head_idx)
        && !head_bone.mesh.is_empty()
    {
        min = Vec3::from_array(head_bone.mesh.bounds_min);
        max = Vec3::from_array(head_bone.mesh.bounds_max);
        found = true;
    }

    if found && (max - min).min_element() > 0.02 {
        Some((min, max))
    } else {
        None
    }
}

/// Flattens an articulated [`GeneratedActorRig`] into a single root-space
/// [`ProcObjectMesh`] by transforming every bone's mesh by its accumulated
/// rest-pose transform and merging submeshes per [`ProceduralSurfaceKind`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::ProceduralActorSpec;
/// use acrux_terrain::procgen::{build_actor_rig, flatten_actor_rig, ProcLod};
///
/// let rig = build_actor_rig(&ProceduralActorSpec::default(), 0, ProcLod::Lod0);
/// let mesh = flatten_actor_rig(&rig);
/// assert!(!mesh.is_empty());
/// assert!(mesh.bounds_max[1] > 1.2);
/// ```
#[must_use]
pub fn flatten_actor_rig(rig: &GeneratedActorRig) -> ProcObjectMesh {
    if rig.bones.is_empty() {
        return ProcObjectMesh::empty();
    }
    let world_transforms = compute_world_transforms(&rig.bones);
    let world_matrices: Vec<Mat4> = world_transforms
        .iter()
        .map(|&(pos, rot)| Mat4::from_rotation_translation(rot, pos))
        .collect();
    merge_posed_rig(rig, &world_matrices)
}

/// Evaluates `action` at normalized `phase` on an articulated [`GeneratedActorRig`]
/// (including both GPU-skinned body meshes and rigid bone/attachment meshes) and merges
/// the result into a single root-space [`ProcObjectMesh`].
///
/// # Examples
///
/// ```
/// use acrux_domain::models::AnimationAction;
/// use acrux_domain::procedural::{BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec};
/// use acrux_terrain::procgen::{build_actor_rig, pose_actor_rig, ProcLod};
///
/// let spec = ProceduralActorSpec {
///     body_plan: BodyPlan::Biped(BipedSpec {
///         template: HumanoidTemplate::FemaleRegular,
///         ..BipedSpec::default()
///     }),
///     ..ProceduralActorSpec::default()
/// };
/// let rig = build_actor_rig(&spec, 0, ProcLod::Lod0);
/// let posed = pose_actor_rig(&rig, &spec.body_plan, AnimationAction::Walk, 0.25);
/// assert!(!posed.is_empty());
/// ```
#[must_use]
pub fn pose_actor_rig(
    rig: &GeneratedActorRig,
    plan: &BodyPlan,
    action: AnimationAction,
    phase: f32,
) -> ProcObjectMesh {
    if rig.bones.is_empty() {
        return ProcObjectMesh::empty();
    }
    let pose = evaluate_actor_pose(plan, action, phase, 1.0);
    let mut world_matrices = vec![Mat4::IDENTITY; rig.bones.len()];
    for (i, bone) in rig.bones.iter().enumerate() {
        let delta = pose.get(&bone.name).copied().unwrap_or_default();
        let local_t = bone.rest_translation + delta.translation_offset;
        let local_r = (bone.rest_rotation * delta.rotation_offset).normalize();
        let local_s = delta.scale_multiplier;
        let local_m = Mat4::from_scale_rotation_translation(local_s, local_r, local_t);
        world_matrices[i] = if let Some(parent) = bone.parent
            && parent < i
        {
            world_matrices[parent] * local_m
        } else {
            local_m
        };
    }
    merge_posed_rig(rig, &world_matrices)
}

fn append_submesh_transformed(
    merged: &mut BTreeMap<ProceduralSurfaceKind, ProcSubMesh>,
    src: &ProcSubMesh,
    world_mat: Mat4,
) {
    if src.indices.is_empty() || src.positions.is_empty() {
        return;
    }
    let dst = merged.entry(src.surface).or_insert_with(|| {
        let mut sub = ProcSubMesh::new(src.surface);
        sub.base_color = src.base_color;
        sub.roughness = src.roughness;
        sub.metallic = src.metallic;
        sub.emissive = src.emissive;
        sub
    });
    let base_v = dst.positions.len() as u32;
    dst.positions.reserve(src.positions.len());
    dst.normals.reserve(src.normals.len());
    dst.uvs.reserve(src.uvs.len());
    dst.wind_weights.reserve(src.wind_weights.len());
    dst.colors.reserve(src.colors.len());
    dst.indices.reserve(src.indices.len());

    for i in 0..src.positions.len() {
        let p = world_mat.transform_point3(Vec3::from_array(src.positions[i]));
        let n_raw = world_mat.transform_vector3(Vec3::from_array(src.normals[i]));
        let n = if n_raw.length_squared() > 1e-10 {
            n_raw.normalize()
        } else {
            Vec3::Y
        };
        dst.positions.push([p.x, p.y, p.z]);
        dst.normals.push([n.x, n.y, n.z]);
        dst.uvs.push(src.uvs[i]);
        dst.wind_weights.push(src.wind_weights[i]);
        dst.colors.push(src.colors[i]);
    }
    for &idx in &src.indices {
        dst.indices.push(base_v + idx);
    }
}

fn merge_posed_rig(rig: &GeneratedActorRig, world_matrices: &[Mat4]) -> ProcObjectMesh {
    let mut merged: BTreeMap<ProceduralSurfaceKind, ProcSubMesh> = BTreeMap::new();

    if let Some(ref skinned) = rig.skinned_mesh {
        let evaluated =
            evaluate_skinned_object_mesh(skinned, world_matrices, &rig.inverse_bind_poses);
        for src in &evaluated.submeshes {
            append_submesh_transformed(&mut merged, src, Mat4::IDENTITY);
        }
    }

    for (bone_idx, bone) in rig.bones.iter().enumerate() {
        let world_mat = world_matrices
            .get(bone_idx)
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        for src in &bone.mesh.submeshes {
            append_submesh_transformed(&mut merged, src, world_mat);
        }
    }

    let mut submeshes = Vec::new();
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut has_verts = false;
    for sub in merged.into_values() {
        for p in &sub.positions {
            has_verts = true;
            for axis in 0..3 {
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
        submeshes.push(sub);
    }
    if !has_verts {
        return ProcObjectMesh::empty();
    }
    ProcObjectMesh {
        submeshes,
        bounds_min: min,
        bounds_max: max,
    }
}

struct RigBuildCtx<'a> {
    spec: &'a ProceduralActorSpec,
    seed: u64,
    lod: ProcLod,
    sides: usize,
    uses_template_body: bool,
    bones: &'a mut [BoneNodeSpec],
    builders: &'a mut [MeshBuilder],
    index_map: &'a BTreeMap<String, usize>,
}

impl RigBuildCtx<'_> {
    fn bone_idx(&self, name: &str) -> Option<usize> {
        self.index_map.get(name).copied()
    }

    fn set_bone(&mut self, name: &str, parent_name: &str, pos: Vec3, rot: Quat) -> Option<usize> {
        let idx = self.bone_idx(name)?;
        let p_idx = self.bone_idx(parent_name)?;
        self.bones[idx].parent = Some(p_idx);
        self.bones[idx].rest_translation = pos;
        self.bones[idx].rest_rotation = rot.normalize();
        Some(idx)
    }

    fn loft(
        &mut self,
        bone: usize,
        slot: MaterialSlot,
        stations: &[LoftStation],
        cap_start: bool,
        cap_end: bool,
    ) {
        let surface = slot_surface(slot);
        self.builders[bone].push_parallel_transport_loft(
            surface,
            stations,
            self.sides,
            NEUTRAL_WHITE,
            0.0,
            cap_start,
            cap_end,
        );
    }

    fn loft_custom_sides(
        &mut self,
        bone: usize,
        slot: MaterialSlot,
        stations: &[LoftStation],
        sides: usize,
        cap_start: bool,
        cap_end: bool,
    ) {
        let surface = slot_surface(slot);
        self.builders[bone].push_parallel_transport_loft(
            surface,
            stations,
            sides,
            NEUTRAL_WHITE,
            0.0,
            cap_start,
            cap_end,
        );
    }

    fn box_oriented(
        &mut self,
        bone: usize,
        slot: MaterialSlot,
        center: Vec3,
        half_extents: Vec3,
        rot: Quat,
        ao: f32,
    ) {
        let c = ao_color(ao);
        self.builders[bone].push_box_oriented(
            slot_surface(slot),
            center,
            half_extents,
            rot,
            c,
            [0.0, 0.0],
        );
    }

    fn dome(&mut self, bone: usize, slot: MaterialSlot, center: Vec3, radii: Vec3, ao: f32) {
        let rings = match self.lod {
            ProcLod::Lod0 => 5_usize,
            ProcLod::Lod1 => 3_usize,
        };
        self.builders[bone].push_dome(
            slot_surface(slot),
            center,
            radii.x,
            radii.z,
            radii.y,
            self.sides,
            rings,
            ao_color(ao),
            [0.0, 0.0],
        );
    }
}

fn configure_actor_materials(mb: &mut MeshBuilder, spec: &ProceduralActorSpec) {
    for (surface, mat) in [
        (ProceduralSurfaceKind::ActorPrimary, &spec.primary),
        (ProceduralSurfaceKind::ActorSecondary, &spec.secondary),
        (ProceduralSurfaceKind::ActorTrim, &spec.trim),
    ] {
        set_slot_material(mb, surface, mat);
    }
}

fn set_slot_material(
    mb: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    mat: &ActorMaterialSpec,
) {
    mb.set_surface_material(
        surface,
        mat.base_color,
        mat.roughness.clamp(0.04, 1.0),
        mat.metallic.clamp(0.0, 1.0),
        mat.emissive,
    );
}

fn slot_surface(slot: MaterialSlot) -> ProceduralSurfaceKind {
    match slot {
        MaterialSlot::Primary => ProceduralSurfaceKind::ActorPrimary,
        MaterialSlot::Secondary => ProceduralSurfaceKind::ActorSecondary,
        MaterialSlot::Trim => ProceduralSurfaceKind::ActorTrim,
    }
}

fn ao_color(ao: f32) -> [f32; 4] {
    let v = ao.clamp(AO_MIN, AO_TOP);
    [v, v, v, 1.0]
}

fn station(pos: Vec3, rx: f32, rz: f32, cloth_weight: f32, ao: f32) -> LoftStation {
    LoftStation {
        pos,
        rx: rx.max(0.005),
        rz: rz.max(0.005),
        cloth_weight: cloth_weight.clamp(0.0, 1.0),
        ao: ao.clamp(AO_MIN, AO_TOP),
    }
}

fn compute_world_transforms(bones: &[BoneNodeSpec]) -> Vec<(Vec3, Quat)> {
    let mut out = vec![(Vec3::ZERO, Quat::IDENTITY); bones.len()];
    for (i, bone) in bones.iter().enumerate() {
        let local_rot = bone.rest_rotation.normalize();
        if let Some(p) = bone.parent
            && p < i
        {
            let (p_pos, p_rot) = out[p];
            out[i] = (
                p_pos + p_rot * bone.rest_translation,
                (p_rot * local_rot).normalize(),
            );
        } else {
            out[i] = (bone.rest_translation, local_rot);
        }
    }
    out
}

fn bake_rest_root_y(mesh: &mut ProcObjectMesh, world_pos: Vec3, world_rot: Quat) {
    for sub in &mut mesh.submeshes {
        for (pos, wind) in sub.positions.iter().zip(&mut sub.wind_weights) {
            let world_p = world_pos + world_rot * Vec3::from_array(*pos);
            wind[0] = world_p.y;
        }
    }
}

fn seed_jitter(seed: u64, salt: u64, amp: f32) -> f32 {
    let n = value_noise_3d(
        Vec3::new((salt & 0xFF) as f32 * 0.13, 0.71, 1.37),
        seed ^ salt,
    );
    (n * 2.0 - 1.0) * amp
}

fn build_biped_skeleton(ctx: &mut RigBuildCtx<'_>, b: &BipedSpec) {
    let h = b.height_m;
    let bulk = b.build_bulk * (1.0 + seed_jitter(ctx.seed, 11, 0.035));
    let head_h = h * b.head_ratio;
    let torso_h = h * b.torso_ratio;
    let leg_h = h * b.leg_ratio;
    let neck_h = (h * (1.0 - b.head_ratio - b.torso_ratio - b.leg_ratio)).clamp(0.05 * h, 0.11 * h);
    let shoulder_half = h * b.shoulder_width_ratio * 0.5;
    let hip_half = h * b.hip_width_ratio * 0.5;
    let arm_len = h * b.arm_length_ratio;
    let hunch = b.posture_hunch_deg.to_radians();

    let waist_rx = hip_half * 0.96 * bulk;
    let waist_rz = waist_rx * 0.68;
    let chest_rx = shoulder_half * 0.88 * bulk;
    let chest_rz = chest_rx * 0.64;

    let spine_h = torso_h * 0.44;
    let chest_h = torso_h * 0.56;
    let upper_arm_len = arm_len * 0.46;
    let forearm_len = arm_len * 0.39;
    let hand_len = arm_len * 0.15;
    let thigh_len = leg_h * 0.48;
    let shin_len = leg_h * 0.44;
    let foot_h = leg_h * 0.08;

    // Pelvis / hips.
    if let Some(hips) = ctx.set_bone("hips", "root", Vec3::new(0.0, leg_h, 0.0), Quat::IDENTITY) {
        let stations = [
            station(
                Vec3::new(0.0, -0.05 * torso_h, 0.0),
                waist_rx * 0.95,
                waist_rz * 0.88,
                0.0,
                AO_CREVICE,
            ),
            station(
                Vec3::new(0.0, 0.04 * torso_h, 0.0),
                waist_rx * 1.08,
                waist_rz * 0.96,
                0.0,
                AO_JOINT,
            ),
            station(
                Vec3::new(0.0, 0.16 * torso_h, 0.0),
                waist_rx * 0.96,
                waist_rz * 0.86,
                0.0,
                AO_MID,
            ),
        ];
        ctx.loft(hips, MaterialSlot::Primary, &stations, true, true);
    }

    // Lower spine.
    if let Some(spine) = ctx.set_bone(
        "spine",
        "hips",
        Vec3::new(0.0, 0.10 * torso_h, 0.0),
        Quat::from_rotation_x(hunch * 0.45),
    ) {
        let stations = [
            station(Vec3::ZERO, waist_rx * 0.88, waist_rz * 0.80, 0.0, AO_JOINT),
            station(
                Vec3::new(0.0, spine_h * 0.55, 0.01 * h),
                waist_rx * 0.82,
                waist_rz * 0.78,
                0.0,
                AO_MID,
            ),
            station(
                Vec3::new(0.0, spine_h, 0.015 * h),
                chest_rx * 0.86,
                chest_rz * 0.88,
                0.0,
                AO_MID,
            ),
        ];
        ctx.loft(spine, MaterialSlot::Primary, &stations, true, true);
    }

    // Upper chest / ribcage.
    if let Some(chest) = ctx.set_bone(
        "chest",
        "spine",
        Vec3::new(0.0, spine_h * 0.90, 0.012 * h),
        Quat::from_rotation_x(hunch * 0.55),
    ) {
        let stations = [
            station(Vec3::ZERO, chest_rx * 0.84, chest_rz * 0.86, 0.0, AO_JOINT),
            station(
                Vec3::new(0.0, chest_h * 0.42, 0.012 * h),
                chest_rx * 1.04,
                chest_rz * 1.05,
                0.0,
                AO_TOP,
            ),
            station(
                Vec3::new(0.0, chest_h * 0.82, 0.0),
                chest_rx * 0.92,
                chest_rz * 0.88,
                0.0,
                AO_MID,
            ),
            station(
                Vec3::new(0.0, chest_h * 1.00, 0.0),
                chest_rx * 0.56,
                chest_rz * 0.56,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(chest, MaterialSlot::Primary, &stations, true, true);
    }

    // Neck.
    let neck_r = (head_h * 0.28 * bulk.powf(0.5)).max(0.025);
    if let Some(neck) = ctx.set_bone(
        "neck",
        "chest",
        Vec3::new(0.0, chest_h * 0.96, 0.005 * h),
        Quat::from_rotation_x(-hunch * 0.45),
    ) {
        let stations = [
            station(Vec3::ZERO, neck_r * 1.15, neck_r * 1.10, 0.0, AO_CREVICE),
            station(
                Vec3::new(0.0, neck_h * 0.95, 0.005 * h),
                neck_r * 0.94,
                neck_r * 0.94,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(neck, MaterialSlot::Primary, &stations, true, true);
    }

    // Head.
    let head_rx = head_h * 0.36 * bulk.powf(0.35);
    let head_rz = head_h * 0.44 * bulk.powf(0.35);
    if let Some(head) = ctx.set_bone(
        "head",
        "neck",
        Vec3::new(0.0, neck_h * 0.88, 0.008 * h),
        Quat::from_rotation_x(-hunch * 0.45),
    ) {
        let stations = [
            station(
                Vec3::new(0.0, head_h * 0.05, 0.02 * head_h),
                head_rx * 0.62,
                head_rz * 0.72,
                0.0,
                AO_CREVICE,
            ),
            station(
                Vec3::new(0.0, head_h * 0.32, 0.03 * head_h),
                head_rx * 0.96,
                head_rz * 1.00,
                0.0,
                AO_MID,
            ),
            station(
                Vec3::new(0.0, head_h * 0.66, 0.0),
                head_rx * 1.02,
                head_rz * 1.04,
                0.0,
                AO_TOP,
            ),
            station(
                Vec3::new(0.0, head_h * 0.90, -0.02 * head_h),
                head_rx * 0.72,
                head_rz * 0.76,
                0.0,
                AO_TOP,
            ),
        ];
        ctx.loft(head, MaterialSlot::Primary, &stations, true, true);
        // Subtle brow/nose ridge so forward +Z is visually unmistakable.
        ctx.box_oriented(
            head,
            MaterialSlot::Primary,
            Vec3::new(0.0, head_h * 0.50, head_rz * 0.95),
            Vec3::new(head_rx * 0.24, head_h * 0.11, head_rz * 0.22),
            Quat::IDENTITY,
            AO_MID,
        );
    }

    // Back socket anchor positioned behind the shoulder blades (-Z).
    ctx.set_bone(
        "back",
        "chest",
        Vec3::new(0.0, chest_h * 0.78, -chest_rz * 0.96),
        Quat::IDENTITY,
    );

    // Arms (left = +X, right = -X).
    let arm_r = (0.044 * h * bulk.powf(0.65)).max(0.022);
    for (side, sign) in [("l", 1.0_f32), ("r", -1.0_f32)] {
        let upper_name = format!("upper_arm_{side}");
        let forearm_name = format!("forearm_{side}");
        let hand_name = format!("hand_{side}");

        if let Some(ua) = ctx.set_bone(
            &upper_name,
            "chest",
            Vec3::new(sign * shoulder_half, chest_h * 0.76, 0.0),
            Quat::from_rotation_z(sign * 0.12),
        ) {
            let stations = [
                station(Vec3::ZERO, arm_r * 1.18, arm_r * 1.12, 0.0, AO_JOINT),
                station(
                    Vec3::new(0.0, -upper_arm_len * 0.45, 0.0),
                    arm_r * 1.05,
                    arm_r * 1.00,
                    0.0,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, -upper_arm_len, 0.0),
                    arm_r * 0.86,
                    arm_r * 0.84,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(ua, MaterialSlot::Primary, &stations, true, true);
        }

        if let Some(fa) = ctx.set_bone(
            &forearm_name,
            &upper_name,
            Vec3::new(0.0, -upper_arm_len, 0.0),
            Quat::from_rotation_x(-0.14),
        ) {
            let stations = [
                station(Vec3::ZERO, arm_r * 0.90, arm_r * 0.86, 0.0, AO_JOINT),
                station(
                    Vec3::new(0.0, -forearm_len * 0.35, 0.0),
                    arm_r * 0.92,
                    arm_r * 0.86,
                    0.0,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, -forearm_len, 0.0),
                    arm_r * 0.66,
                    arm_r * 0.58,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(fa, MaterialSlot::Primary, &stations, true, true);
        }

        if let Some(hand) = ctx.set_bone(
            &hand_name,
            &forearm_name,
            Vec3::new(0.0, -forearm_len, 0.0),
            Quat::IDENTITY,
        ) {
            let stations = [
                station(Vec3::ZERO, arm_r * 0.66, arm_r * 0.48, 0.0, AO_JOINT),
                station(
                    Vec3::new(0.0, -hand_len * 0.82, 0.015 * h),
                    arm_r * 0.58,
                    arm_r * 0.36,
                    0.0,
                    AO_MID,
                ),
            ];
            ctx.loft(hand, MaterialSlot::Primary, &stations, true, true);
        }
    }

    // Legs (left = +X, right = -X).
    let leg_r = (0.068 * h * bulk.powf(0.65)).max(0.03);
    for (side, sign) in [("l", 1.0_f32), ("r", -1.0_f32)] {
        let thigh_name = format!("thigh_{side}");
        let shin_name = format!("shin_{side}");
        let foot_name = format!("foot_{side}");

        if let Some(thigh) = ctx.set_bone(
            &thigh_name,
            "hips",
            Vec3::new(sign * hip_half, -0.02 * torso_h, 0.0),
            Quat::IDENTITY,
        ) {
            let stations = [
                station(Vec3::ZERO, leg_r * 1.18, leg_r * 1.24, 0.0, AO_CREVICE),
                station(
                    Vec3::new(0.0, -thigh_len * 0.48, 0.0),
                    leg_r * 1.02,
                    leg_r * 1.08,
                    0.0,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, -thigh_len, 0.0),
                    leg_r * 0.78,
                    leg_r * 0.80,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(thigh, MaterialSlot::Primary, &stations, true, true);
        }

        if let Some(shin) = ctx.set_bone(
            &shin_name,
            &thigh_name,
            Vec3::new(0.0, -thigh_len, 0.0),
            Quat::IDENTITY,
        ) {
            let stations = [
                station(Vec3::ZERO, leg_r * 0.78, leg_r * 0.80, 0.0, AO_JOINT),
                station(
                    Vec3::new(0.0, -shin_len * 0.34, -0.008 * h),
                    leg_r * 0.84,
                    leg_r * 0.88,
                    0.0,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, -shin_len, 0.0),
                    leg_r * 0.56,
                    leg_r * 0.58,
                    0.0,
                    AO_CREVICE,
                ),
            ];
            ctx.loft(shin, MaterialSlot::Primary, &stations, true, true);
        }

        if let Some(foot) = ctx.set_bone(
            &foot_name,
            &shin_name,
            Vec3::new(0.0, -shin_len, 0.0),
            Quat::IDENTITY,
        ) {
            let foot_len = (0.145 * h).max(0.08);
            let stations = [
                station(
                    Vec3::new(0.0, -foot_h * 0.42, -0.02 * foot_len),
                    leg_r * 0.56,
                    foot_h * 0.48,
                    0.0,
                    AO_CREVICE,
                ),
                station(
                    Vec3::new(0.0, -foot_h * 0.50, foot_len * 0.45),
                    leg_r * 0.62,
                    foot_h * 0.42,
                    0.0,
                    AO_JOINT,
                ),
                station(
                    Vec3::new(0.0, -foot_h * 0.56, foot_len * 0.86),
                    leg_r * 0.48,
                    foot_h * 0.30,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(foot, MaterialSlot::Primary, &stations, true, true);
        }
    }

    build_biped_tail(ctx, b);
}

fn build_biped_tail(ctx: &mut RigBuildCtx<'_>, b: &BipedSpec) {
    if b.tail_length_ratio <= 0.01 {
        return;
    }
    let h = b.height_m;
    let torso_h = h * b.torso_ratio;
    let hip_half = h * b.hip_width_ratio * 0.5;
    let waist_rz = hip_half * 0.96 * b.build_bulk * 0.68;
    let tail_total = h * b.tail_length_ratio;
    let seg_len = tail_total / 3.0;
    let base_r = (waist_rz * 0.42).max(0.025);
    for i in 0..3_usize {
        let name = format!("tail_0{}", i + 1);
        let parent = if i == 0 {
            "hips".to_string()
        } else {
            format!("tail_0{i}")
        };
        let pos = if i == 0 {
            Vec3::new(0.0, 0.02 * torso_h, -waist_rz * 0.85)
        } else {
            Vec3::new(0.0, -seg_len * 0.25, -seg_len * 0.92)
        };
        let r0 = base_r * (1.0 - i as f32 * 0.28).max(0.22);
        let r1 = base_r * (1.0 - (i + 1) as f32 * 0.28).max(0.14);
        if let Some(t_idx) = ctx.set_bone(&name, &parent, pos, Quat::IDENTITY) {
            let stations = [
                station(Vec3::ZERO, r0, r0 * 0.92, i as f32 * 0.08, AO_JOINT),
                station(
                    Vec3::new(0.0, -seg_len * 0.25, -seg_len * 0.92),
                    r1,
                    r1 * 0.92,
                    (i + 1) as f32 * 0.12,
                    AO_MID,
                ),
            ];
            ctx.loft(t_idx, MaterialSlot::Primary, &stations, true, true);
        }
    }
}

fn build_multi_legged_skeleton(ctx: &mut RigBuildCtx<'_>, q: &MultiLeggedSpec) {
    let len = q.body_length_m;
    let sh = q.shoulder_height_m;
    let br = q.body_radius_m;
    let neck_len = len * q.neck_length_ratio;
    let hip_y = (sh * 0.92).max(br + 0.05);
    let half_l = len * 0.5;
    let seg_l = len / 3.0;

    // Hips (rear pelvis along -Z).
    if let Some(hips) = ctx.set_bone(
        "hips",
        "root",
        Vec3::new(0.0, hip_y, -half_l * 0.60),
        Quat::IDENTITY,
    ) {
        let stations = [
            station(
                Vec3::new(0.0, -br * 0.08, -seg_l * 0.45),
                br * 0.72,
                br * 0.78,
                0.0,
                AO_CREVICE,
            ),
            station(
                Vec3::new(0.0, 0.0, seg_l * 0.10),
                br * 0.95,
                br * 1.00,
                0.0,
                AO_MID,
            ),
            station(
                Vec3::new(0.0, 0.02 * sh, seg_l * 0.55),
                br * 0.92,
                br * 0.98,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(hips, MaterialSlot::Primary, &stations, true, true);
    }

    // Mid-spine.
    if let Some(spine) = ctx.set_bone("spine", "hips", Vec3::new(0.0, 0.0, seg_l), Quat::IDENTITY) {
        let stations = [
            station(
                Vec3::new(0.0, 0.0, -seg_l * 0.40),
                br * 0.88,
                br * 0.94,
                0.0,
                AO_JOINT,
            ),
            station(
                Vec3::new(0.0, -br * 0.04, 0.0),
                br * 0.96,
                br * 1.02,
                0.0,
                AO_MID,
            ),
            station(
                Vec3::new(0.0, 0.02 * sh, seg_l * 0.50),
                br * 1.02,
                br * 1.08,
                0.0,
                AO_MID,
            ),
        ];
        ctx.loft(spine, MaterialSlot::Primary, &stations, true, true);
    }

    // Chest (front torso along +Z).
    if let Some(chest) = ctx.set_bone(
        "chest",
        "spine",
        Vec3::new(0.0, sh - hip_y, seg_l),
        Quat::IDENTITY,
    ) {
        let stations = [
            station(
                Vec3::new(0.0, 0.0, -seg_l * 0.40),
                br * 0.98,
                br * 1.04,
                0.0,
                AO_JOINT,
            ),
            station(
                Vec3::new(0.0, 0.0, seg_l * 0.12),
                br * 1.08,
                br * 1.15,
                0.0,
                AO_TOP,
            ),
            station(
                Vec3::new(0.0, br * 0.18, seg_l * 0.52),
                br * 0.72,
                br * 0.78,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(chest, MaterialSlot::Primary, &stations, true, true);
    }

    // Neck.
    let neck_r = (br * 0.50 * q.head_scale.powf(0.4)).max(0.03);
    if let Some(neck) = ctx.set_bone(
        "neck",
        "chest",
        Vec3::new(0.0, br * 0.25, seg_l * 0.48),
        Quat::from_rotation_x(-0.42),
    ) {
        let stations = [
            station(Vec3::ZERO, neck_r * 1.18, neck_r * 1.12, 0.0, AO_CREVICE),
            station(
                Vec3::new(0.0, neck_len * 0.35, neck_len * 0.88),
                neck_r * 0.86,
                neck_r * 0.86,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(neck, MaterialSlot::Primary, &stations, true, true);
    }

    // Head.
    let head_r = (br * 0.62 * q.head_scale).max(0.05);
    if let Some(head) = ctx.set_bone(
        "head",
        "neck",
        Vec3::new(0.0, neck_len * 0.35, neck_len * 0.88),
        Quat::from_rotation_x(0.42),
    ) {
        let stations = [
            station(
                Vec3::new(0.0, 0.0, -head_r * 0.30),
                head_r * 0.85,
                head_r * 0.90,
                0.0,
                AO_JOINT,
            ),
            station(
                Vec3::new(0.0, head_r * 0.08, head_r * 0.42),
                head_r * 0.94,
                head_r * 0.98,
                0.0,
                AO_TOP,
            ),
            station(
                Vec3::new(0.0, -head_r * 0.08, head_r * 1.45),
                head_r * 0.52,
                head_r * 0.46,
                0.0,
                AO_MID,
            ),
        ];
        ctx.loft(head, MaterialSlot::Primary, &stations, true, true);
    }

    // Back socket anchor.
    ctx.set_bone(
        "back",
        "chest",
        Vec3::new(0.0, br * 1.05, 0.0),
        Quat::IDENTITY,
    );

    // Optional tail.
    if q.tail_length_ratio > 0.01 {
        let tail_total = len * q.tail_length_ratio;
        let t_seg = tail_total / 3.0;
        let base_r = (br * 0.38).max(0.025);
        for i in 0..3_usize {
            let name = format!("tail_0{}", i + 1);
            let parent = if i == 0 {
                "hips".to_string()
            } else {
                format!("tail_0{i}")
            };
            let pos = if i == 0 {
                Vec3::new(0.0, br * 0.16, -seg_l * 0.42)
            } else {
                Vec3::new(0.0, -t_seg * 0.12, -t_seg)
            };
            let r0 = base_r * (1.0 - i as f32 * 0.28).max(0.18);
            let r1 = base_r * (1.0 - (i + 1) as f32 * 0.28).max(0.12);
            if let Some(t_idx) = ctx.set_bone(&name, &parent, pos, Quat::IDENTITY) {
                let stations = [
                    station(Vec3::ZERO, r0, r0 * 0.92, i as f32 * 0.08, AO_JOINT),
                    station(
                        Vec3::new(0.0, -t_seg * 0.12, -t_seg),
                        r1,
                        r1 * 0.92,
                        (i + 1) as f32 * 0.12,
                        AO_MID,
                    ),
                ];
                ctx.loft(t_idx, MaterialSlot::Primary, &stations, true, true);
            }
        }
    }

    // Articulated leg pairs.
    let pairs = q.leg_pairs;
    let leg_r = (br * 0.32 / (pairs as f32 * 0.32 + 0.36)).max(0.02);
    let upper_l = sh * 0.50;
    let lower_l = sh * 0.44;
    let foot_h = sh * 0.08;
    let splay_x = if pairs >= 3 { br * 0.42 } else { 0.08 * br };

    for i in 0..pairs {
        let parent_name = if i == 0 {
            "chest"
        } else if i == pairs - 1 {
            "hips"
        } else {
            "spine"
        };
        let z_offset = if parent_name == "spine" && pairs > 3 {
            let mid_idx = (i - 1) as f32;
            let mid_count = (pairs - 2) as f32;
            (0.5 - (mid_idx + 0.5) / mid_count) * seg_l * 0.72
        } else {
            0.0
        };

        for (side, sign) in [("l", 1.0_f32), ("r", -1.0_f32)] {
            let hip_name = format!("leg_hip_{i}_{side}");
            let knee_name = format!("leg_knee_{i}_{side}");
            let foot_name = format!("leg_foot_{i}_{side}");
            let lateral = br * 0.92;
            let knee_pos = Vec3::new(sign * splay_x, -upper_l, -0.05 * upper_l);
            let foot_pos = Vec3::new(sign * (splay_x * 0.25), -lower_l, 0.06 * lower_l);

            if let Some(lh) = ctx.set_bone(
                &hip_name,
                parent_name,
                Vec3::new(sign * lateral, -br * 0.12, z_offset),
                Quat::IDENTITY,
            ) {
                let stations = [
                    station(Vec3::ZERO, leg_r * 1.15, leg_r * 1.18, 0.0, AO_CREVICE),
                    station(knee_pos * 0.5, leg_r * 0.96, leg_r * 1.02, 0.0, AO_MID),
                    station(knee_pos, leg_r * 0.78, leg_r * 0.80, 0.0, AO_JOINT),
                ];
                ctx.loft(lh, MaterialSlot::Primary, &stations, true, true);
            }

            if let Some(lk) = ctx.set_bone(&knee_name, &hip_name, knee_pos, Quat::IDENTITY) {
                let stations = [
                    station(Vec3::ZERO, leg_r * 0.78, leg_r * 0.80, 0.0, AO_JOINT),
                    station(foot_pos * 0.5, leg_r * 0.68, leg_r * 0.70, 0.0, AO_MID),
                    station(foot_pos, leg_r * 0.54, leg_r * 0.56, 0.0, AO_CREVICE),
                ];
                ctx.loft(lk, MaterialSlot::Primary, &stations, true, true);
            }

            if let Some(lf) = ctx.set_bone(&foot_name, &knee_name, foot_pos, Quat::IDENTITY) {
                let stations = [
                    station(
                        Vec3::new(0.0, -foot_h * 0.4, 0.0),
                        leg_r * 0.58,
                        foot_h * 0.46,
                        0.0,
                        AO_CREVICE,
                    ),
                    station(
                        Vec3::new(0.0, -foot_h * 0.48, leg_r * 1.15),
                        leg_r * 0.52,
                        foot_h * 0.36,
                        0.0,
                        AO_JOINT,
                    ),
                ];
                ctx.loft(lf, MaterialSlot::Primary, &stations, true, true);
            }
        }
    }
}

fn build_serpentine_skeleton(ctx: &mut RigBuildCtx<'_>, s: &SerpentineSpec) {
    let n = s.segment_count.max(1) as usize;
    let body_r = s.body_radius_m;
    let head_r = (body_r * s.head_scale).max(0.04);
    let seg_len = (s.total_length_m * 0.88) / n as f32;
    let head_y = head_r * 1.12;
    let head_z = s.total_length_m * 0.38;

    // Head.
    if let Some(head) = ctx.set_bone(
        "head",
        "root",
        Vec3::new(0.0, head_y, head_z),
        Quat::IDENTITY,
    ) {
        let stations = [
            station(
                Vec3::new(0.0, 0.0, -head_r * 0.65),
                head_r * 0.90,
                head_r * 0.72,
                0.0,
                AO_JOINT,
            ),
            station(
                Vec3::new(0.0, head_r * 0.08, head_r * 0.25),
                head_r * 1.12,
                head_r * 0.82,
                0.0,
                AO_TOP,
            ),
            station(
                Vec3::new(0.0, 0.0, head_r * 1.45),
                head_r * 0.64,
                head_r * 0.46,
                0.0,
                AO_MID,
            ),
        ];
        ctx.loft(head, MaterialSlot::Primary, &stations, true, true);
    }

    // Articulated lower jaw / mouth.
    if let Some(mouth) = ctx.set_bone(
        "mouth",
        "head",
        Vec3::new(0.0, -head_r * 0.22, head_r * 0.15),
        Quat::IDENTITY,
    ) {
        let stations = [
            station(Vec3::ZERO, head_r * 0.76, head_r * 0.28, 0.0, AO_CREVICE),
            station(
                Vec3::new(0.0, -head_r * 0.08, head_r * 1.18),
                head_r * 0.50,
                head_r * 0.20,
                0.0,
                AO_JOINT,
            ),
        ];
        ctx.loft(mouth, MaterialSlot::Trim, &stations, true, true);
    }

    // Serial body segments with power-law radius taper and hemisphere caps.
    for i in 1..=n {
        let name = format!("body_{i:02}");
        let parent = if i == 1 {
            "head".to_string()
        } else {
            format!("body_{:02}", i - 1)
        };
        let t0 = ((i - 1) as f32 / n as f32).clamp(0.0, 0.99);
        let t1 = (i as f32 / n as f32).clamp(0.0, 0.99);
        let r0 = (body_r * (1.0 - t0).max(0.05).powf(s.taper_power)).max(body_r * 0.08);
        let r1 = (body_r * (1.0 - t1).max(0.04).powf(s.taper_power)).max(body_r * 0.06);
        let pos = if i == 1 {
            Vec3::new(0.0, -(head_y - body_r.max(0.05)) * 0.35, -head_r * 0.55)
        } else {
            Vec3::new(0.0, 0.0, -seg_len)
        };
        let y_drop = if i == 1 {
            -(head_y - r0).max(0.0) * 0.65
        } else {
            (r1 - r0) * 0.65
        };

        if let Some(b_idx) = ctx.set_bone(&name, &parent, pos, Quat::IDENTITY) {
            let stations = [
                station(Vec3::ZERO, r0, r0 * 0.88, 0.0, AO_JOINT),
                station(
                    Vec3::new(0.0, y_drop * 0.5, -seg_len * 0.5),
                    0.5 * (r0 + r1) * 1.04,
                    0.5 * (r0 + r1) * 0.90,
                    0.0,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, y_drop, -seg_len),
                    r1,
                    r1 * 0.88,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(b_idx, MaterialSlot::Primary, &stations, true, true);
        }
    }
}

fn build_amorphous_skeleton(ctx: &mut RigBuildCtx<'_>, a: &AmorphousSpec) {
    let r = a.core_radius_m;
    let squash = a.vertical_squash;
    let center_y = a.hover_height_m + r * squash;
    let subdiv = match ctx.lod {
        ProcLod::Lod0 => 2_u8,
        ProcLod::Lod1 => 1_u8,
    };

    if let Some(cm) = ctx.set_bone(
        "center_mass",
        "root",
        Vec3::new(0.0, center_y, 0.0),
        Quat::IDENTITY,
    ) {
        let core_seed = ctx.seed ^ CORE_SALT;
        ctx.builders[cm].push_icosphere_blob(
            ProceduralSurfaceKind::ActorPrimary,
            Vec3::ZERO,
            r,
            squash,
            subdiv,
            a.noise_amplitude,
            core_seed,
            ao_color(AO_MID),
            [center_y, 0.0],
        );
        // Prevent noisy bottom lobe from dipping beneath hover_height_m and shade bottom AO.
        let min_local_y = -r * squash;
        ctx.builders[cm].edit_surface_vertices(ProceduralSurfaceKind::ActorPrimary, |sub| {
            for (pos, col) in sub.positions.iter_mut().zip(&mut sub.colors) {
                if pos[1] < min_local_y {
                    pos[1] = min_local_y;
                }
                let h_t = ((pos[1] - min_local_y) / (2.0 * r * squash).max(0.05)).clamp(0.0, 1.0);
                let ao = AO_CREVICE + (AO_TOP - AO_CREVICE) * h_t;
                *col = ao_color(ao);
            }
        });
    }

    if a.has_eye_core
        && let Some(head) = ctx.set_bone(
            "head",
            "center_mass",
            Vec3::new(0.0, r * squash * 0.14, r * 0.66),
            Quat::IDENTITY,
        )
    {
        let eye_r = (r * 0.24).max(0.04);
        ctx.builders[head].push_icosphere_blob(
            ProceduralSurfaceKind::ActorTrim,
            Vec3::ZERO,
            eye_r,
            0.95,
            subdiv.min(1),
            0.03,
            ctx.seed ^ 0xA1E5_0001,
            ao_color(AO_TOP),
            [center_y, 0.0],
        );
    }

    let t_count = a.tendril_count as usize;
    let t_stations_n = match ctx.lod {
        ProcLod::Lod0 => 6_usize,
        ProcLod::Lod1 => 3_usize,
    };
    let max_drop = (r * squash * 0.72).max(0.08);
    let max_reach = r * 0.92;
    let base_tr = (r * 0.14).max(0.025);

    for i in 0..t_count {
        let name = format!("tendril_{i:02}");
        let angle =
            (i as f32 / t_count.max(1) as f32) * TAU + seed_jitter(ctx.seed, i as u64, 0.18);
        let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
        let attach = dir * (r * 0.72) + Vec3::new(0.0, -r * squash * 0.24, 0.0);

        if let Some(t_idx) = ctx.set_bone(&name, "center_mass", attach, Quat::IDENTITY) {
            let mut stations = Vec::with_capacity(t_stations_n);
            for s_idx in 0..t_stations_n {
                let frac = s_idx as f32 / (t_stations_n - 1).max(1) as f32;
                let wiggle = (value_noise_3d(
                    Vec3::new(frac * 3.1, i as f32 * 0.9, 0.4),
                    ctx.seed ^ TENDRIL_SALT,
                ) * 2.0
                    - 1.0)
                    * r
                    * 0.12
                    * frac;
                let perp = Vec3::new(-dir.z, 0.0, dir.x);
                let local_y = (-max_drop * frac).max(-r * squash - attach.y + base_tr * 0.6);
                let pos = dir * (max_reach * frac) + perp * wiggle + Vec3::new(0.0, local_y, 0.0);
                let tr = base_tr * (1.0 - frac * 0.78).max(0.18);
                let cloth_w = 0.85 * frac;
                let ao = AO_CREVICE + (AO_MID - AO_CREVICE) * frac;
                stations.push(station(pos, tr, tr * 0.92, cloth_w, ao));
            }
            ctx.loft(t_idx, MaterialSlot::Primary, &stations, true, true);
        }
    }
}

fn apply_attachment(ctx: &mut RigBuildCtx<'_>, attachment: &ActorAttachment, att_idx: usize) {
    match *attachment {
        ActorAttachment::TorsoGarment {
            length_ratio,
            flare,
            material,
        } => {
            // Skinned humanoid templates build body-conforming GPU-skinned garments directly
            // in `build_biped_from_template`, avoiding rigid cylinder-barrel overlap.
            if !ctx.uses_template_body {
                attach_torso_garment(ctx, length_ratio, flare, material);
            }
        }
        ActorAttachment::Pauldrons { scale, material } => attach_pauldrons(ctx, scale, material),
        ActorAttachment::Cloak {
            length_ratio,
            width_ratio,
            tatter,
            material,
        } => attach_cloak(ctx, length_ratio, width_ratio, tatter, material, att_idx),
        ActorAttachment::Headgear { style, material } => attach_headgear(ctx, style, material),
        ActorAttachment::Horns {
            count,
            length_m,
            curve,
            material,
        } => attach_horns(ctx, count, length_m, curve, material, att_idx),
        ActorAttachment::DorsalRidge {
            count,
            height_m,
            material,
        } => attach_dorsal_ridge(ctx, count, height_m, material),
    }
}

fn attach_torso_garment(
    ctx: &mut RigBuildCtx<'_>,
    length_ratio: f32,
    flare: f32,
    material: MaterialSlot,
) {
    match ctx.spec.body_plan.clone() {
        BodyPlan::Biped(b) => {
            let h = b.height_m;
            let bulk = b.build_bulk;
            let torso_h = h * b.torso_ratio;
            let leg_h = h * b.leg_ratio;
            let waist_rx = h * b.hip_width_ratio * 0.52 * bulk;
            let waist_rz = waist_rx * 0.72;
            let chest_rx = h * b.shoulder_width_ratio * 0.46 * bulk;
            let chest_rz = chest_rx * 0.68;
            let chest_h = torso_h * 0.56;

            if let Some(chest) = ctx.bone_idx("chest") {
                let stations = [
                    station(
                        Vec3::new(0.0, -0.02 * torso_h, 0.0),
                        chest_rx * 0.94,
                        chest_rz * 0.96,
                        0.04,
                        AO_JOINT,
                    ),
                    station(
                        Vec3::new(0.0, chest_h * 0.46, 0.01 * h),
                        chest_rx * 1.12,
                        chest_rz * 1.12,
                        0.0,
                        AO_MID,
                    ),
                    station(
                        Vec3::new(0.0, chest_h * 0.88, 0.0),
                        chest_rx * 1.00,
                        chest_rz * 0.96,
                        0.0,
                        AO_TOP,
                    ),
                ];
                ctx.loft(chest, material, &stations, false, false);
            }
            if let Some(hips) = ctx.bone_idx("hips") {
                let skirt_len = ((torso_h + leg_h) * length_ratio - torso_h * 0.55)
                    .clamp(0.10 * h, leg_h - 0.05);
                let flare_mul = 1.0 + flare * 0.68;
                let stations = [
                    station(
                        Vec3::new(0.0, 0.16 * torso_h, 0.0),
                        waist_rx * 1.06,
                        waist_rz * 1.04,
                        0.06,
                        AO_MID,
                    ),
                    station(
                        Vec3::new(0.0, -skirt_len * 0.45, 0.0),
                        waist_rx * (1.06 + (flare_mul - 1.0) * 0.45),
                        waist_rz * (1.04 + (flare_mul - 1.0) * 0.45),
                        0.28,
                        AO_JOINT,
                    ),
                    station(
                        Vec3::new(0.0, -skirt_len, 0.0),
                        waist_rx * flare_mul * 1.12,
                        waist_rz * flare_mul * 1.12,
                        0.55,
                        AO_CREVICE,
                    ),
                ];
                ctx.loft(hips, material, &stations, false, false);
            }
        }
        BodyPlan::MultiLegged(q) => {
            let br = q.body_radius_m;
            let seg_l = q.body_length_m / 3.0;
            if let Some(spine) = ctx.bone_idx("spine") {
                let flare_mul = 1.0 + flare * 0.35;
                let stations = [
                    station(
                        Vec3::new(0.0, 0.04 * br, -seg_l * 0.55 * length_ratio),
                        br * 1.05 * flare_mul,
                        br * 1.12,
                        0.55,
                        AO_JOINT,
                    ),
                    station(
                        Vec3::new(0.0, 0.08 * br, 0.0),
                        br * 1.12,
                        br * 1.18,
                        0.15,
                        AO_MID,
                    ),
                    station(
                        Vec3::new(0.0, 0.04 * br, seg_l * 0.55 * length_ratio),
                        br * 1.06 * flare_mul,
                        br * 1.14,
                        0.45,
                        AO_JOINT,
                    ),
                ];
                ctx.loft(spine, material, &stations, false, false);
            }
        }
        BodyPlan::Serpentine(s) => {
            if let Some(b01) = ctx.bone_idx("body_01") {
                let r = s.body_radius_m;
                let stations = [
                    station(Vec3::ZERO, r * 1.18, r * 1.05, 0.05, AO_MID),
                    station(
                        Vec3::new(0.0, -r * 0.05, -r * (1.2 + length_ratio * 1.6)),
                        r * (1.15 + flare * 0.35),
                        r * 1.02,
                        0.55,
                        AO_JOINT,
                    ),
                ];
                ctx.loft(b01, material, &stations, false, false);
            }
        }
        BodyPlan::Amorphous(a) => {
            if let Some(cm) = ctx.bone_idx("center_mass") {
                let r = a.core_radius_m;
                let sy = a.vertical_squash;
                let stations = [
                    station(
                        Vec3::new(0.0, r * sy * 0.22, 0.0),
                        r * 1.02,
                        r * 1.02,
                        0.0,
                        AO_MID,
                    ),
                    station(
                        Vec3::new(0.0, -r * sy * (0.25 + length_ratio * 0.35).min(0.88), 0.0),
                        r * (1.06 + flare * 0.35),
                        r * (1.06 + flare * 0.35),
                        0.55,
                        AO_CREVICE,
                    ),
                ];
                ctx.loft(cm, material, &stations, false, false);
            }
        }
    }
}

fn push_curved_shell_grid(
    mb: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    grid: &[Vec3],
    wind_grid: &[f32],
    ao_grid: &[f32],
    (cols, rows): (usize, usize),
    half_thickness: f32,
) {
    let stride = cols + 1;
    let total = stride * (rows + 1);
    if grid.len() < total {
        return;
    }

    // Compute smooth per-vertex normals from adjacent grid tangents.
    let mut normals = vec![Vec3::Z; total];
    for iv in 0..=rows {
        for iu in 0..=cols {
            let idx = iv * stride + iu;
            let du = if iu == 0 {
                grid[idx + 1] - grid[idx]
            } else if iu == cols {
                grid[idx] - grid[idx - 1]
            } else {
                grid[idx + 1] - grid[idx - 1]
            };
            let dv = if iv == 0 {
                grid[idx + stride] - grid[idx]
            } else if iv == rows {
                grid[idx] - grid[idx - stride]
            } else {
                grid[idx + stride] - grid[idx - stride]
            };
            let n = dv.cross(du);
            normals[idx] = if n.length_squared() > 1e-10 {
                n.normalize()
            } else {
                Vec3::NEG_Z
            };
        }
    }

    mb.edit_surface_vertices(surface, |sub| {
        let out_base = sub.positions.len() as u32;
        for iv in 0..=rows {
            let v_uv = iv as f32 / rows.max(1) as f32;
            for iu in 0..=cols {
                let u_uv = iu as f32 / cols.max(1) as f32;
                let idx = iv * stride + iu;
                let p = grid[idx] + normals[idx] * half_thickness;
                let n = normals[idx];
                let ao = ao_grid[idx].clamp(AO_MIN, AO_TOP);
                sub.positions.push([p.x, p.y, p.z]);
                sub.normals.push([n.x, n.y, n.z]);
                sub.uvs.push([u_uv, v_uv]);
                sub.wind_weights.push([0.0, wind_grid[idx]]);
                sub.colors.push([ao, ao, ao, 1.0]);
            }
        }
        for iv in 0..rows {
            let r0 = out_base + (iv * stride) as u32;
            let r1 = out_base + ((iv + 1) * stride) as u32;
            for iu in 0..cols as u32 {
                let a = r0 + iu;
                let b = r0 + iu + 1;
                let d = r1 + iu;
                let c = r1 + iu + 1;
                sub.indices.extend_from_slice(&[a, d, c, a, c, b]);
            }
        }

        let in_base = sub.positions.len() as u32;
        for iv in 0..=rows {
            let v_uv = iv as f32 / rows.max(1) as f32;
            for iu in 0..=cols {
                let u_uv = iu as f32 / cols.max(1) as f32;
                let idx = iv * stride + iu;
                let p = grid[idx] - normals[idx] * half_thickness;
                let n = -normals[idx];
                let ao = (ao_grid[idx] * 0.78).clamp(AO_MIN, 0.92);
                sub.positions.push([p.x, p.y, p.z]);
                sub.normals.push([n.x, n.y, n.z]);
                sub.uvs.push([u_uv, v_uv]);
                sub.wind_weights.push([0.0, wind_grid[idx]]);
                sub.colors.push([ao, ao, ao, 1.0]);
            }
        }
        for iv in 0..rows {
            let r0 = in_base + (iv * stride) as u32;
            let r1 = in_base + ((iv + 1) * stride) as u32;
            for iu in 0..cols as u32 {
                let a = r0 + iu;
                let b = r0 + iu + 1;
                let d = r1 + iu;
                let c = r1 + iu + 1;
                sub.indices.extend_from_slice(&[a, c, d, a, b, c]);
            }
        }
    });
}

fn attach_pauldrons(ctx: &mut RigBuildCtx<'_>, scale: f32, material: MaterialSlot) {
    match ctx.spec.body_plan.clone() {
        BodyPlan::Biped(b) => {
            let is_template = ctx.uses_template_body;
            let s = if is_template {
                b.height_m * 0.048 * scale * b.build_bulk.powf(0.4)
            } else {
                b.height_m * b.shoulder_width_ratio * 0.28 * scale
            };
            let surface = slot_surface(material);
            let (u_steps, v_steps) = match ctx.lod {
                ProcLod::Lod0 => (8_usize, 3_usize),
                ProcLod::Lod1 => (5_usize, 2_usize),
            };
            let lame_count = match ctx.lod {
                ProcLod::Lod0 => 3_usize,
                ProcLod::Lod1 => 2_usize,
            };

            for (side, sign) in [("l", 1.0_f32), ("r", -1.0_f32)] {
                let bone_name = format!("upper_arm_{side}");
                let Some(idx) = ctx.bone_idx(&bone_name) else {
                    continue;
                };
                // Build curved overlapping shoulder lames hugging the deltoid.
                for lame in 0..lame_count {
                    let lf = lame as f32 / (lame_count - 1).max(1) as f32;
                    let r_lame = s * (1.12 + 0.12 * lf);
                    let y_top = s * (0.68 - 0.62 * lf);
                    let y_bot = y_top - s * (0.72 - 0.12 * lf);
                    let out_shift = sign * s * (0.18 + 0.14 * lf);
                    let arc_half = (78.0 - 8.0 * lf).to_radians();

                    let mut grid = Vec::with_capacity((u_steps + 1) * (v_steps + 1));
                    let mut winds = Vec::with_capacity((u_steps + 1) * (v_steps + 1));
                    let mut aos = Vec::with_capacity((u_steps + 1) * (v_steps + 1));
                    for iv in 0..=v_steps {
                        let vf = iv as f32 / v_steps as f32;
                        let y = y_top + (y_bot - y_top) * vf;
                        // Top lame arches gently over shoulder cap; lower lames flare slightly out.
                        let cap_in = if lame == 0 { (1.0 - vf) * 0.36 } else { 0.0 };
                        let flare = 1.0 + 0.12 * vf - cap_in;
                        for iu in 0..=u_steps {
                            let uf = iu as f32 / u_steps as f32;
                            // Sweep around outer shoulder axis so exterior normal points outward.
                            let ang = (1.0 - uf * 2.0) * arc_half;
                            let x = out_shift + sign * (ang.cos() * r_lame * flare);
                            let z = sign * ang.sin() * r_lame * 1.08 * flare;
                            grid.push(Vec3::new(x, y, z));
                            winds.push(0.0);
                            aos.push(AO_TOP - 0.14 * lf - 0.10 * (1.0 - vf));
                        }
                    }
                    push_curved_shell_grid(
                        &mut ctx.builders[idx],
                        surface,
                        &grid,
                        &winds,
                        &aos,
                        (u_steps, v_steps),
                        (s * 0.06).max(0.004),
                    );
                }
            }
        }
        BodyPlan::MultiLegged(q) => {
            let s = q.body_radius_m * 0.65 * scale;
            if let Some(chest) = ctx.bone_idx("chest") {
                for sign in [1.0_f32, -1.0_f32] {
                    ctx.box_oriented(
                        chest,
                        material,
                        Vec3::new(sign * q.body_radius_m * 0.96, q.body_radius_m * 0.28, 0.0),
                        Vec3::new(s * 0.42, s * 0.32, s * 0.72),
                        Quat::from_rotation_z(-sign * 0.45),
                        AO_TOP,
                    );
                }
            }
        }
        BodyPlan::Serpentine(s_spec) => {
            let s = s_spec.body_radius_m * 0.75 * scale;
            if let Some(b01) = ctx.bone_idx("body_01") {
                for sign in [1.0_f32, -1.0_f32] {
                    ctx.box_oriented(
                        b01,
                        material,
                        Vec3::new(sign * s_spec.body_radius_m * 0.92, s * 0.22, -s * 0.3),
                        Vec3::new(s * 0.36, s * 0.26, s * 0.62),
                        Quat::from_rotation_z(-sign * 0.35),
                        AO_TOP,
                    );
                }
            }
        }
        BodyPlan::Amorphous(a) => {
            let s = a.core_radius_m * 0.45 * scale;
            if let Some(cm) = ctx.bone_idx("center_mass") {
                for sign in [1.0_f32, -1.0_f32] {
                    ctx.box_oriented(
                        cm,
                        material,
                        Vec3::new(
                            sign * a.core_radius_m * 0.85,
                            a.core_radius_m * a.vertical_squash * 0.25,
                            0.0,
                        ),
                        Vec3::new(s * 0.38, s * 0.28, s * 0.65),
                        Quat::from_rotation_z(-sign * 0.35),
                        AO_TOP,
                    );
                }
            }
        }
    }
}

fn attach_cloak(
    ctx: &mut RigBuildCtx<'_>,
    length_ratio: f32,
    width_ratio: f32,
    tatter: f32,
    material: MaterialSlot,
    att_idx: usize,
) {
    let (anchor_name, cloak_len, cloak_w) = match &ctx.spec.body_plan {
        BodyPlan::Biped(b) => (
            "back",
            b.height_m * (b.torso_ratio + b.leg_ratio) * length_ratio * 0.88,
            b.height_m * b.shoulder_width_ratio * width_ratio,
        ),
        BodyPlan::MultiLegged(q) => (
            "back",
            q.body_length_m * length_ratio * 0.65,
            q.body_radius_m * 2.2 * width_ratio,
        ),
        BodyPlan::Serpentine(s) => (
            "body_02",
            s.total_length_m * 0.32 * length_ratio,
            s.body_radius_m * 2.4 * width_ratio,
        ),
        BodyPlan::Amorphous(a) => (
            "center_mass",
            a.core_radius_m * 1.9 * length_ratio,
            a.core_radius_m * 1.8 * width_ratio,
        ),
    };
    let Some(bone_idx) = ctx.bone_idx(anchor_name).or_else(|| ctx.bone_idx("chest")) else {
        return;
    };

    let (cols, rows) = match ctx.lod {
        ProcLod::Lod0 => (12_usize, 8_usize),
        ProcLod::Lod1 => (6_usize, 4_usize),
    };
    let surface = slot_surface(material);
    let seed = ctx.seed ^ CLOAK_SALT ^ (att_idx as u64).wrapping_mul(131);
    let half_thickness = 0.0055_f32;
    let is_quadruped = matches!(
        ctx.spec.body_plan,
        BodyPlan::MultiLegged(_) | BodyPlan::Serpentine(_)
    );

    let mut grid = Vec::with_capacity((cols + 1) * (rows + 1));
    let mut winds = Vec::with_capacity((cols + 1) * (rows + 1));
    let mut aos = Vec::with_capacity((cols + 1) * (rows + 1));

    for iv in 0..=rows {
        let v = iv as f32 / rows as f32;
        for iu in 0..=cols {
            // Sweep +X -> -X so dv x du points outward (-Z back) with bright exterior AO.
            let u = 1.0 - (iu as f32 / cols as f32);
            let u_sym = u * 2.0 - 1.0;
            let tatter_noise = value_noise_3d(Vec3::new(u * 5.7, att_idx as f32 * 1.3, 0.25), seed);
            let hem_trim = 1.0 - tatter * v * v * (0.42 * tatter_noise);
            let vv = (v * hem_trim).clamp(0.0, 1.0);
            let w_scale = 0.88 + 0.52 * vv;
            let x = (u - 0.5) * cloak_w * w_scale;

            let pos = if is_quadruped {
                let billow = ((u * PI).sin() * 0.045 + vv * 0.14) * cloak_len;
                Vec3::new(
                    x,
                    -vv * cloak_len * 0.26 + (u * PI).sin() * 0.03,
                    -vv * cloak_len - billow * 0.15,
                )
            } else {
                // Top yoke wraps gently forward onto the shoulders, then drapes behind the back
                // and clears the hips with 5 soft sinusoidal cloth pleats.
                let shoulder_wrap = (1.0 - vv).powf(2.2) * (u_sym * u_sym) * (cloak_w * 0.26);
                let collar_lift = (1.0 - vv).powf(2.0) * (1.0 - u_sym * u_sym * 0.45) * 0.035;
                let hip_clear = -0.012 - vv.powf(0.82) * (0.13 * cloak_len);
                let pleats = (u_sym * 2.5 * PI).cos() * 0.020 * vv.powf(0.70);
                Vec3::new(
                    x,
                    collar_lift - vv * cloak_len,
                    shoulder_wrap + hip_clear + pleats,
                )
            };
            let cloth_w = vv.powf(1.65);
            let fold_ao = 0.04 * (u_sym * 2.5 * PI).cos() * vv;
            let ao = (AO_TOP - (AO_TOP - AO_JOINT) * vv + fold_ao).clamp(AO_CREVICE, AO_TOP);
            grid.push(pos);
            winds.push(cloth_w);
            aos.push(ao);
        }
    }

    push_curved_shell_grid(
        &mut ctx.builders[bone_idx],
        surface,
        &grid,
        &winds,
        &aos,
        (cols, rows),
        half_thickness,
    );
}

fn head_metrics(plan: &BodyPlan, uses_template_body: bool) -> (f32, f32, f32, f32) {
    // Returns (head_radius_x, head_radius_z, head_top_y, z_center) in head-bone local space.
    match plan {
        BodyPlan::Biped(b) if uses_template_body => {
            let head_scale = (b.head_ratio / 0.13).clamp(0.75, 1.45);
            let s = b.height_m * head_scale;
            (0.074 * s, 0.062 * s, 0.092 * s, 0.008 * s)
        }
        BodyPlan::Biped(b) => {
            let hh = b.height_m * b.head_ratio;
            let bulk = b.build_bulk.powf(0.35);
            (hh * 0.36 * bulk, hh * 0.44 * bulk, hh * 0.90, 0.0)
        }
        BodyPlan::MultiLegged(q) => {
            let hr = (q.body_radius_m * 0.62 * q.head_scale).max(0.05);
            (hr * 0.96, hr * 1.00, hr * 0.85, 0.0)
        }
        BodyPlan::Serpentine(s) => {
            let hr = (s.body_radius_m * s.head_scale).max(0.05);
            (hr * 1.05, hr * 1.08, hr * 0.72, 0.0)
        }
        BodyPlan::Amorphous(a) => {
            let hr = if a.has_eye_core {
                (a.core_radius_m * 0.24).max(0.05)
            } else {
                a.core_radius_m
            };
            (
                hr,
                hr,
                hr * if a.has_eye_core {
                    0.95
                } else {
                    a.vertical_squash
                },
                0.0,
            )
        }
    }
}

fn attach_headgear(ctx: &mut RigBuildCtx<'_>, style: HeadgearStyle, material: MaterialSlot) {
    let Some(head_idx) = ctx.bone_idx("head").or_else(|| ctx.bone_idx("center_mass")) else {
        return;
    };
    let (rx, rz, top_y, zc) = head_metrics(&ctx.spec.body_plan, ctx.uses_template_body);
    let mid_y = top_y * 0.48;
    let surface = slot_surface(material);

    match style {
        HeadgearStyle::Helmet => {
            ctx.dome(
                head_idx,
                material,
                Vec3::new(0.0, mid_y, zc),
                Vec3::new(rx * 1.12, top_y * 0.60, rz * 1.14),
                AO_TOP,
            );
            let rim = [
                station(
                    Vec3::new(0.0, mid_y - top_y * 0.06, zc),
                    rx * 1.18,
                    rz * 1.20,
                    0.0,
                    AO_JOINT,
                ),
                station(
                    Vec3::new(0.0, mid_y + top_y * 0.07, zc),
                    rx * 1.14,
                    rz * 1.16,
                    0.0,
                    AO_MID,
                ),
            ];
            ctx.loft(head_idx, material, &rim, false, false);
            // Open-faced rear/cheek guard wrapping the back 220 deg (leaving front +Z open).
            let (u_s, v_s) = match ctx.lod {
                ProcLod::Lod0 => (10_usize, 3_usize),
                ProcLod::Lod1 => (6_usize, 2_usize),
            };
            let mut grid = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let winds = vec![0.0_f32; (u_s + 1) * (v_s + 1)];
            let mut aos = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let phi_min = 68.0_f32.to_radians();
            let phi_max = (360.0_f32 - 68.0).to_radians();
            for iv in 0..=v_s {
                let vf = iv as f32 / v_s as f32;
                let y = mid_y - vf * top_y * 0.68;
                let flare = 1.14 + 0.14 * vf;
                for iu in 0..=u_s {
                    let uf = iu as f32 / u_s as f32;
                    let phi = phi_min + (phi_max - phi_min) * uf;
                    let x = phi.sin() * rx * flare;
                    let z = zc + phi.cos() * rz * flare;
                    grid.push(Vec3::new(x, y, z));
                    aos.push(AO_MID - 0.16 * vf);
                }
            }
            push_curved_shell_grid(
                &mut ctx.builders[head_idx],
                surface,
                &grid,
                &winds,
                &aos,
                (u_s, v_s),
                (rx * 0.05).max(0.004),
            );
        }
        HeadgearStyle::Hood => {
            // Snug skull-hugging draped cowl: arch sweeps from right collar (-118 deg)
            // over the crown (0 deg) to left collar (+118 deg), while v sweeps from the
            // front face-framing rim (v = 0) smoothly back to a soft draped tail (v = 1).
            let (u_s, v_s) = match ctx.lod {
                ProcLod::Lod0 => (12_usize, 7_usize),
                ProcLod::Lod1 => (6_usize, 4_usize),
            };
            let mut grid = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let mut winds = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let mut aos = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let theta_max = 118.0_f32.to_radians();
            let center_y = mid_y;
            let crown_r = top_y * 0.62;

            for iv in 0..=v_s {
                let vf = iv as f32 / v_s as f32;
                // Keep full head width over the skull (vf <= 0.45), then taper smoothly
                // into a compact draped hood point behind the occiput.
                let taper = if vf < 0.42 {
                    1.0 + 0.06 * (vf / 0.42)
                } else {
                    let t = (vf - 0.42) / 0.58;
                    (1.06 * (1.0 - t * t * 0.90)).max(0.06)
                };
                // Longitudinal profile along Z from brow/cheeks back to draped tail.
                let z_ring = zc + rz * (0.94 - vf * 2.38);
                // Soft downward drape of the hood spine as it extends behind the head.
                let spine_drop = if vf < 0.35 {
                    top_y * 0.06 * (vf / 0.35)
                } else {
                    let t = (vf - 0.35) / 0.65;
                    top_y * (0.06 - 0.56 * t * t)
                };

                for iu in 0..=u_s {
                    // Sweep +theta (left +X) -> -theta (right -X) so outward normal points out.
                    let uf = iu as f32 / u_s as f32;
                    let theta = (1.0 - uf * 2.0) * theta_max;
                    let sin_t = theta.sin();
                    let cos_t = theta.cos();
                    let side_t = (theta.abs() / theta_max).clamp(0.0, 1.0);

                    // Slight inward tuck below the ears so the sides hug the jaw/neck.
                    let jaw_tuck = if cos_t < 0.0 { 1.0 + cos_t * 0.14 } else { 1.0 };
                    let x = sin_t * rx * 1.12 * taper * jaw_tuck;
                    let y = center_y + cos_t * crown_r * (0.86 + 0.24 * taper) + spine_drop;
                    // Brow projects slightly further forward at the crown than at the cheeks.
                    let brow_forward = (1.0 - vf).powf(1.4) * (1.0 - side_t * 0.55) * rz * 0.24;
                    let z = z_ring + brow_forward;

                    grid.push(Vec3::new(x, y, z));
                    winds.push(0.10 * vf * vf);
                    aos.push(AO_TOP - 0.16 * side_t - 0.10 * vf);
                }
            }
            push_curved_shell_grid(
                &mut ctx.builders[head_idx],
                surface,
                &grid,
                &winds,
                &aos,
                (u_s, v_s),
                (rx * 0.045).max(0.004),
            );
            // Fitted draped collar ring connecting the hood base smoothly onto the neck.
            let collar = [
                station(
                    Vec3::new(0.0, -top_y * 0.28, zc - rz * 0.06),
                    rx * 1.06,
                    rz * 1.08,
                    0.02,
                    AO_CREVICE,
                ),
                station(
                    Vec3::new(0.0, -top_y * 0.06, zc - rz * 0.04),
                    rx * 0.94,
                    rz * 0.96,
                    0.0,
                    AO_JOINT,
                ),
            ];
            ctx.loft(head_idx, material, &collar, false, false);
        }
        HeadgearStyle::PointedHat => {
            let brim_y = top_y * 0.58;
            let (u_s, v_s) = match ctx.lod {
                ProcLod::Lod0 => (16_usize, 2_usize),
                ProcLod::Lod1 => (8_usize, 1_usize),
            };
            let mut grid = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let mut winds = Vec::with_capacity((u_s + 1) * (v_s + 1));
            let mut aos = Vec::with_capacity((u_s + 1) * (v_s + 1));
            for iv in 0..=v_s {
                let vf = iv as f32 / v_s as f32;
                let r_mul = 1.06 + vf * 1.25;
                let droop = -top_y * 0.16 * vf * vf;
                for iu in 0..=u_s {
                    let frac = iu as f32 / u_s as f32;
                    let ang = (1.0 - frac) * TAU;
                    let wave = (ang * 2.0).cos() * top_y * 0.05 * vf;
                    let x = ang.cos() * rx * r_mul;
                    let z = zc + ang.sin() * rz * r_mul;
                    grid.push(Vec3::new(x, brim_y + droop + wave, z));
                    winds.push(0.04 * vf);
                    aos.push(AO_MID + 0.06 * vf);
                }
            }
            push_curved_shell_grid(
                &mut ctx.builders[head_idx],
                surface,
                &grid,
                &winds,
                &aos,
                (u_s, v_s),
                (rx * 0.045).max(0.003),
            );
            let cone = [
                station(
                    Vec3::new(0.0, brim_y - top_y * 0.04, zc),
                    rx * 1.10,
                    rz * 1.12,
                    0.0,
                    AO_JOINT,
                ),
                station(
                    Vec3::new(0.0, brim_y + top_y * 0.65, zc - rz * 0.08),
                    rx * 0.78,
                    rz * 0.80,
                    0.04,
                    AO_MID,
                ),
                station(
                    Vec3::new(0.0, brim_y + top_y * 1.35, zc - rz * 0.36),
                    rx * 0.36,
                    rz * 0.38,
                    0.10,
                    AO_TOP,
                ),
                station(
                    Vec3::new(0.0, brim_y + top_y * 1.75, zc - rz * 0.88),
                    rx * 0.08,
                    rz * 0.08,
                    0.18,
                    AO_TOP,
                ),
            ];
            ctx.loft(head_idx, material, &cone, true, true);
        }
        HeadgearStyle::WideBrim => {
            let brim_y = top_y * 0.60;
            let brim = [
                station(
                    Vec3::new(0.0, brim_y, zc),
                    rx * 2.15,
                    rz * 2.15,
                    0.0,
                    AO_JOINT,
                ),
                station(
                    Vec3::new(0.0, brim_y + top_y * 0.09, zc),
                    rx * 2.08,
                    rz * 2.08,
                    0.0,
                    AO_MID,
                ),
            ];
            ctx.loft(head_idx, material, &brim, true, true);
            ctx.dome(
                head_idx,
                material,
                Vec3::new(0.0, brim_y + top_y * 0.08, zc),
                Vec3::new(rx * 1.10, top_y * 0.60, rz * 1.12),
                AO_TOP,
            );
        }
        HeadgearStyle::Crown => {
            let band_y = top_y * 0.64;
            let band = [
                station(
                    Vec3::new(0.0, band_y, zc),
                    rx * 1.10,
                    rz * 1.12,
                    0.0,
                    AO_JOINT,
                ),
                station(
                    Vec3::new(0.0, band_y + top_y * 0.24, zc),
                    rx * 1.14,
                    rz * 1.16,
                    0.0,
                    AO_TOP,
                ),
            ];
            ctx.loft(head_idx, material, &band, false, false);
            let points = match ctx.lod {
                ProcLod::Lod0 => 5_usize,
                ProcLod::Lod1 => 4_usize,
            };
            for i in 0..points {
                let ang = (i as f32 / points as f32) * TAU;
                let base = Vec3::new(
                    ang.cos() * rx * 1.08,
                    band_y + top_y * 0.20,
                    zc + ang.sin() * rz * 1.10,
                );
                let tip = Vec3::new(
                    ang.cos() * rx * 1.14,
                    band_y + top_y * 0.62,
                    zc + ang.sin() * rz * 1.16,
                );
                let r_p = (rx * 0.16).max(0.012);
                ctx.loft_custom_sides(
                    head_idx,
                    material,
                    &[
                        station(base, r_p, r_p * 0.7, 0.0, AO_MID),
                        station(tip, r_p * 0.18, r_p * 0.14, 0.0, AO_TOP),
                    ],
                    4,
                    false,
                    true,
                );
            }
        }
        HeadgearStyle::Visor => {
            ctx.box_oriented(
                head_idx,
                material,
                Vec3::new(0.0, mid_y + top_y * 0.06, zc + rz * 0.96),
                Vec3::new(rx * 1.08, top_y * 0.16, rz * 0.30),
                Quat::IDENTITY,
                AO_TOP,
            );
            for sign in [1.0_f32, -1.0_f32] {
                ctx.box_oriented(
                    head_idx,
                    material,
                    Vec3::new(sign * rx * 1.05, mid_y + top_y * 0.06, zc + rz * 0.28),
                    Vec3::new(rx * 0.14, top_y * 0.12, rz * 0.74),
                    Quat::IDENTITY,
                    AO_MID,
                );
            }
        }
    }
}

fn attach_horns(
    ctx: &mut RigBuildCtx<'_>,
    count: u8,
    length_m: f32,
    curve: f32,
    material: MaterialSlot,
    att_idx: usize,
) {
    let Some(head_idx) = ctx.bone_idx("head").or_else(|| ctx.bone_idx("center_mass")) else {
        return;
    };
    let (rx, rz, top_y, _zc) = head_metrics(&ctx.spec.body_plan, ctx.uses_template_body);
    let n_st = match ctx.lod {
        ProcLod::Lod0 => 6_usize,
        ProcLod::Lod1 => 3_usize,
    };
    let base_r = (length_m * 0.16).clamp(0.015, rx * 0.42);
    let twist = seed_jitter(ctx.seed, HORN_SALT ^ att_idx as u64, 0.06);

    let placements: Vec<(Vec3, Vec3, f32)> = match count {
        1 => vec![(
            Vec3::new(0.0, top_y * 0.72, rz * 0.72),
            Vec3::new(0.0, 0.52, 0.85).normalize(),
            1.0,
        )],
        2 => vec![
            (
                Vec3::new(rx * 0.68, top_y * 0.82, rz * 0.18),
                Vec3::new(0.65, 0.72, -0.15 + twist).normalize(),
                1.0,
            ),
            (
                Vec3::new(-rx * 0.68, top_y * 0.82, rz * 0.18),
                Vec3::new(-0.65, 0.72, -0.15 - twist).normalize(),
                1.0,
            ),
        ],
        3 => vec![
            (
                Vec3::new(rx * 0.68, top_y * 0.82, rz * 0.16),
                Vec3::new(0.68, 0.70, -0.16).normalize(),
                1.0,
            ),
            (
                Vec3::new(-rx * 0.68, top_y * 0.82, rz * 0.16),
                Vec3::new(-0.68, 0.70, -0.16).normalize(),
                1.0,
            ),
            (
                Vec3::new(0.0, top_y * 0.78, rz * 0.68),
                Vec3::new(0.0, 0.62, 0.78).normalize(),
                0.78,
            ),
        ],
        _ => vec![
            (
                Vec3::new(rx * 0.65, top_y * 0.86, rz * 0.16),
                Vec3::new(0.62, 0.76, -0.18).normalize(),
                1.0,
            ),
            (
                Vec3::new(-rx * 0.65, top_y * 0.86, rz * 0.16),
                Vec3::new(-0.62, 0.76, -0.18).normalize(),
                1.0,
            ),
            (
                Vec3::new(rx * 0.78, top_y * 0.56, -rz * 0.22),
                Vec3::new(0.76, 0.36, -0.54).normalize(),
                0.72,
            ),
            (
                Vec3::new(-rx * 0.78, top_y * 0.56, -rz * 0.22),
                Vec3::new(-0.76, 0.36, -0.54).normalize(),
                0.72,
            ),
        ],
    };

    for (origin, dir, scale) in placements {
        let h_len = length_m * scale;
        let mut stations = Vec::with_capacity(n_st);
        for i in 0..n_st {
            let t = i as f32 / (n_st - 1).max(1) as f32;
            let bend = Vec3::new(
                0.0,
                t * t * curve.abs() * 0.25 * h_len,
                t * t * curve * 0.58 * h_len,
            );
            let pos = origin + dir * (h_len * t) + bend;
            let r = (base_r * scale * (1.0 - t * 0.84)).max(0.008);
            let ao = AO_JOINT + (AO_TOP - AO_JOINT) * t;
            stations.push(station(pos, r, r * 0.88, 0.0, ao));
        }
        ctx.loft(head_idx, material, &stations, true, true);
    }
}

fn attach_dorsal_ridge(
    ctx: &mut RigBuildCtx<'_>,
    count: u8,
    height_m: f32,
    material: MaterialSlot,
) {
    let n = count.max(2) as usize;
    let base_rx = (height_m * 0.16).clamp(0.012, 0.09);
    let base_rz = (height_m * 0.42).clamp(0.025, 0.22);

    match ctx.spec.body_plan.clone() {
        BodyPlan::Biped(b) => {
            let torso_h = b.height_m * b.torso_ratio;
            let spine_h = torso_h * 0.44;
            let chest_h = torso_h * 0.56;
            let chest_rz = b.height_m * b.shoulder_width_ratio * 0.28 * b.build_bulk;
            let waist_rz = b.height_m * b.hip_width_ratio * 0.32 * b.build_bulk;
            for i in 0..n {
                let t = i as f32 / (n - 1).max(1) as f32;
                let (bone_name, origin, fin_h) = if t < 0.45 {
                    let lt = t / 0.45;
                    (
                        "spine",
                        Vec3::new(0.0, spine_h * lt, -waist_rz * 0.90),
                        height_m * (0.72 + 0.28 * lt),
                    )
                } else {
                    let lt = (t - 0.45) / 0.55;
                    (
                        "chest",
                        Vec3::new(0.0, chest_h * (0.12 + 0.72 * lt), -chest_rz * 0.92),
                        height_m * (1.0 - 0.22 * lt),
                    )
                };
                if let Some(b_idx) = ctx.bone_idx(bone_name) {
                    emit_fin(
                        ctx,
                        b_idx,
                        material,
                        origin,
                        Vec3::new(0.0, 0.22, -1.0).normalize(),
                        fin_h,
                        base_rx,
                        base_rz,
                    );
                }
            }
        }
        BodyPlan::MultiLegged(q) => {
            let br = q.body_radius_m;
            let seg_l = q.body_length_m / 3.0;
            for i in 0..n {
                let t = i as f32 / (n - 1).max(1) as f32;
                let bone_name = if t < 0.33 {
                    "hips"
                } else if t < 0.67 {
                    "spine"
                } else {
                    "chest"
                };
                let lt = (t * 3.0).fract();
                let z = (lt - 0.5) * seg_l * 0.72;
                let taper = 1.0 - (t - 0.5).abs() * 0.55;
                if let Some(b_idx) = ctx.bone_idx(bone_name) {
                    emit_fin(
                        ctx,
                        b_idx,
                        material,
                        Vec3::new(0.0, br * 0.88, z),
                        Vec3::new(0.0, 0.96, -0.28).normalize(),
                        height_m * taper,
                        base_rx,
                        base_rz,
                    );
                }
            }
        }
        BodyPlan::Serpentine(s) => {
            let seg_count = s.segment_count.max(1) as usize;
            let seg_len = (s.total_length_m * 0.88) / seg_count as f32;
            for i in 0..n {
                let t = i as f32 / (n - 1).max(1) as f32;
                let seg_idx =
                    (1 + (t * (seg_count - 1) as f32).round() as usize).clamp(1, seg_count);
                let bone_name = format!("body_{seg_idx:02}");
                let r_seg = (s.body_radius_m * (1.0 - t * 0.85).max(0.12).powf(s.taper_power))
                    .max(s.body_radius_m * 0.08);
                let taper = (1.0 - t * 0.62).max(0.32);
                if let Some(b_idx) = ctx.bone_idx(&bone_name) {
                    emit_fin(
                        ctx,
                        b_idx,
                        material,
                        Vec3::new(0.0, r_seg * 0.78, -seg_len * 0.45),
                        Vec3::new(0.0, 0.94, -0.34).normalize(),
                        height_m * taper,
                        base_rx,
                        base_rz,
                    );
                }
            }
        }
        BodyPlan::Amorphous(a) => {
            let r = a.core_radius_m;
            let sy = a.vertical_squash;
            if let Some(cm) = ctx.bone_idx("center_mass") {
                for i in 0..n {
                    let t = i as f32 / (n - 1).max(1) as f32;
                    let ang = (t - 0.5) * FRAC_PI_2 * 1.4;
                    let origin = Vec3::new(0.0, ang.cos() * r * sy * 0.82, -ang.sin() * r * 0.78);
                    let dir = Vec3::new(0.0, ang.cos(), -ang.sin()).normalize();
                    let taper = 1.0 - (t - 0.5).abs() * 0.48;
                    emit_fin(
                        ctx,
                        cm,
                        material,
                        origin,
                        dir,
                        height_m * taper,
                        base_rx,
                        base_rz,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_fin(
    ctx: &mut RigBuildCtx<'_>,
    bone_idx: usize,
    material: MaterialSlot,
    origin: Vec3,
    dir: Vec3,
    height_m: f32,
    base_rx: f32,
    base_rz: f32,
) {
    let mid = origin + dir * (height_m * 0.52);
    let tip = origin + dir * height_m;
    let stations = [
        station(origin, base_rx, base_rz, 0.0, AO_CREVICE),
        station(mid, base_rx * 0.62, base_rz * 0.58, 0.12, AO_MID),
        station(tip, base_rx * 0.16, base_rz * 0.14, 0.25, AO_TOP),
    ];
    ctx.loft(bone_idx, material, &stations, false, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::procedural::{QuadrupedGait, SerpentineLocomotion};
    use std::collections::BTreeSet;

    #[test]
    fn test_build_actor_rig_all_body_plans_attachments_and_lods_invariants() {
        let all_attachments = vec![
            ActorAttachment::TorsoGarment {
                length_ratio: 0.75,
                flare: 0.45,
                material: MaterialSlot::Secondary,
            },
            ActorAttachment::Pauldrons {
                scale: 1.15,
                material: MaterialSlot::Trim,
            },
            ActorAttachment::Cloak {
                length_ratio: 0.85,
                width_ratio: 1.05,
                tatter: 0.35,
                material: MaterialSlot::Secondary,
            },
            ActorAttachment::Headgear {
                style: HeadgearStyle::Helmet,
                material: MaterialSlot::Trim,
            },
            ActorAttachment::Horns {
                count: 2,
                length_m: 0.32,
                curve: 0.45,
                material: MaterialSlot::Trim,
            },
            ActorAttachment::DorsalRidge {
                count: 5,
                height_m: 0.14,
                material: MaterialSlot::Trim,
            },
        ];

        let cases = [
            (
                "biped_plain",
                BodyPlan::Biped(BipedSpec::default()),
                vec![],
                false,
                0.0_f32,
            ),
            (
                "biped_tailed_full",
                BodyPlan::Biped(BipedSpec {
                    tail_length_ratio: 0.55,
                    posture_hunch_deg: 18.0,
                    build_bulk: 1.3,
                    ..BipedSpec::default()
                }),
                all_attachments.clone(),
                true,
                0.0,
            ),
            (
                "biped_headgear_hood",
                BodyPlan::Biped(BipedSpec::default()),
                vec![
                    ActorAttachment::Headgear {
                        style: HeadgearStyle::Hood,
                        material: MaterialSlot::Secondary,
                    },
                    ActorAttachment::Headgear {
                        style: HeadgearStyle::PointedHat,
                        material: MaterialSlot::Secondary,
                    },
                    ActorAttachment::Headgear {
                        style: HeadgearStyle::WideBrim,
                        material: MaterialSlot::Trim,
                    },
                    ActorAttachment::Headgear {
                        style: HeadgearStyle::Crown,
                        material: MaterialSlot::Trim,
                    },
                    ActorAttachment::Headgear {
                        style: HeadgearStyle::Visor,
                        material: MaterialSlot::Trim,
                    },
                ],
                true,
                0.0,
            ),
            (
                "multi_2_pairs",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 2,
                    tail_length_ratio: 0.5,
                    gait: QuadrupedGait::Trot,
                    ..MultiLeggedSpec::default()
                }),
                vec![
                    ActorAttachment::Cloak {
                        length_ratio: 0.7,
                        width_ratio: 0.9,
                        tatter: 0.1,
                        material: MaterialSlot::Secondary,
                    },
                    ActorAttachment::DorsalRidge {
                        count: 4,
                        height_m: 0.10,
                        material: MaterialSlot::Trim,
                    },
                ],
                true,
                0.0,
            ),
            (
                "multi_3_pairs",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 3,
                    gait: QuadrupedGait::TripodInsect,
                    ..MultiLeggedSpec::default()
                }),
                vec![ActorAttachment::Horns {
                    count: 3,
                    length_m: 0.22,
                    curve: -0.3,
                    material: MaterialSlot::Trim,
                }],
                false,
                0.0,
            ),
            (
                "multi_4_pairs",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 4,
                    gait: QuadrupedGait::WaveArachnid,
                    ..MultiLeggedSpec::default()
                }),
                vec![ActorAttachment::Pauldrons {
                    scale: 0.9,
                    material: MaterialSlot::Trim,
                }],
                false,
                0.0,
            ),
            (
                "serpent_12",
                BodyPlan::Serpentine(SerpentineSpec {
                    segment_count: 12,
                    locomotion: SerpentineLocomotion::LateralUndulation,
                    ..SerpentineSpec::default()
                }),
                vec![ActorAttachment::DorsalRidge {
                    count: 6,
                    height_m: 0.12,
                    material: MaterialSlot::Trim,
                }],
                true,
                0.0,
            ),
            (
                "serpent_24",
                BodyPlan::Serpentine(SerpentineSpec {
                    segment_count: 24,
                    total_length_m: 6.2,
                    locomotion: SerpentineLocomotion::Sidewind,
                    ..SerpentineSpec::default()
                }),
                vec![ActorAttachment::Horns {
                    count: 4,
                    length_m: 0.26,
                    curve: 0.6,
                    material: MaterialSlot::Trim,
                }],
                false,
                0.0,
            ),
            (
                "amorphous_hover",
                BodyPlan::Amorphous(AmorphousSpec {
                    core_radius_m: 0.55,
                    vertical_squash: 0.78,
                    noise_amplitude: 0.22,
                    tendril_count: 5,
                    has_eye_core: true,
                    hover_height_m: 0.85,
                }),
                vec![ActorAttachment::TorsoGarment {
                    length_ratio: 0.5,
                    flare: 0.25,
                    material: MaterialSlot::Secondary,
                }],
                true,
                0.85,
            ),
        ];

        for (label, body_plan, attachments, expect_cloth_sway, min_hover_y) in cases {
            let spec = ProceduralActorSpec {
                body_plan,
                attachments,
                seed: 37,
                ..ProceduralActorSpec::default()
            };
            assert!(spec.validate().is_ok(), "{label}: invalid test spec");
            let model_spec = ProceduralModelSpec::Actor(spec.clone());
            let expected_names: BTreeSet<String> =
                model_spec.expected_bone_names().into_iter().collect();

            let rig0 = build_actor_rig(&spec, 0, ProcLod::Lod0);
            let rig1 = build_actor_rig(&spec, 0, ProcLod::Lod1);

            let actual_names: BTreeSet<String> =
                rig0.bones.iter().map(|b| b.name.clone()).collect();
            assert_eq!(actual_names, expected_names, "{label}: bone name mismatch");
            assert_eq!(rig0.bones[0].name, "root", "{label}: root must be index 0");
            assert_eq!(rig0.bones[0].parent, None, "{label}: root has no parent");
            assert_eq!(
                rig0.sockets,
                model_spec.default_sockets(),
                "{label}: sockets mismatch"
            );

            for (i, bone) in rig0.bones.iter().enumerate() {
                if let Some(p) = bone.parent {
                    assert!(p < i, "{label}: bone {} parent {p} >= index {i}", bone.name);
                }
            }

            let flat0 = flatten_actor_rig(&rig0);
            let flat1 = flatten_actor_rig(&rig1);
            assert!(
                flat1.triangle_count() < flat0.triangle_count(),
                "{label}: Lod1 tris ({}) must be < Lod0 tris ({})",
                flat1.triangle_count(),
                flat0.triangle_count()
            );

            let mut max_cloth_w = 0.0_f32;
            for sub in &flat0.submeshes {
                for ((pos, wind), col) in
                    sub.positions.iter().zip(&sub.wind_weights).zip(&sub.colors)
                {
                    assert!(
                        (wind[0] - pos[1]).abs() < 1e-4,
                        "{label}: wind_weights[0] ({}) must match root-space y ({})",
                        wind[0],
                        pos[1]
                    );
                    if min_hover_y > 0.0 {
                        assert!(
                            wind[0] >= min_hover_y - 1e-3,
                            "{label}: hovering vertex y ({}) dipped below hover_height_m ({min_hover_y})",
                            wind[0]
                        );
                    }
                    assert!(
                        col[0] >= AO_MIN - 1e-4
                            && (col[0] - col[1]).abs() < 1e-5
                            && (col[1] - col[2]).abs() < 1e-5,
                        "{label}: vertex RGB must be neutral AO multiplier in [{AO_MIN}, 1.0], got {col:?}"
                    );
                    max_cloth_w = max_cloth_w.max(wind[1]);
                }
            }
            if expect_cloth_sway {
                assert!(
                    max_cloth_w > 0.05,
                    "{label}: expected positive cloth/tendril wind_weights[1], got {max_cloth_w}"
                );
            }
        }
    }
}
