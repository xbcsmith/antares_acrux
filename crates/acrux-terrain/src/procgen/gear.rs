// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Embedded neutral-clay procedural gear templates and mesh generator.
//!
//! Reads compact socket-local `.ahmt` binary templates baked by
//! `scripts/bake_gear_template.py --socket-local`, applies parametric scale,
//! axis proportions, and PBR material slots from [`ProceduralGearSpec`], and
//! emits a multi-surface [`ProcObjectMesh`] ready for equipment sockets or
//! ground-item rendering.

use crate::procgen::builder::{ProcLod, ProcObjectMesh, ProcSubMesh};
use crate::procgen::humanoid_template::{HumanoidTemplateData, parse_humanoid_template};
use acrux_domain::procedural::{
    ActorMaterialSpec, GearTemplate, ProceduralGearSpec, ProceduralSurfaceKind,
};
use bevy_math::{Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::OnceLock;

const STRAIGHT_SWORD_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/straight_sword.ahmt");
const GREAT_SWORD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/great_sword.ahmt");
const DAGGER_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/dagger.ahmt");
const HALBERD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/halberd.ahmt");
const STAFF_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/staff.ahmt");
const SHORT_BOW_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/short_bow.ahmt");
const KITE_SHIELD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/kite_shield.ahmt");
const ROUND_SHIELD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/round_shield.ahmt");
const OPEN_HELM_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/open_helm.ahmt");
const CLOSED_HELM_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/closed_helm.ahmt");
const DRAPED_HOOD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/draped_hood.ahmt");
const LEATHER_HOOD_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/leather_hood.ahmt");
const POINTED_HAT_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/pointed_hat.ahmt");
const CROWN_CIRCLET_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/crown_circlet.ahmt");
const MAGE_ROBE_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/mage_robe.ahmt");
const LEATHER_TUNIC_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/leather_tunic.ahmt");
const FEMALE_LEATHER_TUNIC_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/female_leather_tunic.ahmt");
const FEMALE_LEATHER_PANTS_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/female_leather_pants.ahmt");
const TRAVELING_CLOAK_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/traveling_cloak.ahmt");
const DRAPED_CLOAK_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/cloak_draped.ahmt");
const LEATHER_BOOTS_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/leather_boots.ahmt");
const THIGH_HIGH_BOOTS_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/thigh_high_boots.ahmt");
const PLATE_PAULDRONS_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/plate_pauldrons.ahmt");
const LEATHER_GLOVES_BYTES: &[u8] =
    include_bytes!("../../assets/gear_templates/leather_gloves.ahmt");
const LEATHER_BELT_BYTES: &[u8] = include_bytes!("../../assets/gear_templates/leather_belt.ahmt");

static STRAIGHT_SWORD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static GREAT_SWORD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static DAGGER_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static HALBERD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static STAFF_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static SHORT_BOW_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static KITE_SHIELD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static ROUND_SHIELD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static OPEN_HELM_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static CLOSED_HELM_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static DRAPED_HOOD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static LEATHER_HOOD_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static POINTED_HAT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static CROWN_CIRCLET_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static MAGE_ROBE_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static LEATHER_TUNIC_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_LEATHER_TUNIC_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static FEMALE_LEATHER_PANTS_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static TRAVELING_CLOAK_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static DRAPED_CLOAK_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static LEATHER_BOOTS_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static THIGH_HIGH_BOOTS_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static PLATE_PAULDRONS_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static LEATHER_GLOVES_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();
static LEATHER_BELT_CACHE: OnceLock<Result<HumanoidTemplateData, String>> = OnceLock::new();

/// Loads and caches the embedded neutral-clay `.ahmt` silhouette for `template`.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::GearTemplate;
/// use acrux_terrain::procgen::load_builtin_gear_template;
///
/// let tmpl = load_builtin_gear_template(GearTemplate::StraightSword);
/// assert!(tmpl.is_some());
/// if let Some(data) = tmpl {
///     assert_eq!(data.lods.len(), 2);
/// }
/// ```
#[must_use]
pub fn load_builtin_gear_template(template: GearTemplate) -> Option<&'static HumanoidTemplateData> {
    let (cache, bytes): (&OnceLock<Result<HumanoidTemplateData, String>>, &[u8]) = match template {
        GearTemplate::StraightSword => (&STRAIGHT_SWORD_CACHE, STRAIGHT_SWORD_BYTES),
        GearTemplate::GreatSword => (&GREAT_SWORD_CACHE, GREAT_SWORD_BYTES),
        GearTemplate::Dagger => (&DAGGER_CACHE, DAGGER_BYTES),
        GearTemplate::Halberd => (&HALBERD_CACHE, HALBERD_BYTES),
        GearTemplate::Staff => (&STAFF_CACHE, STAFF_BYTES),
        GearTemplate::ShortBow => (&SHORT_BOW_CACHE, SHORT_BOW_BYTES),
        GearTemplate::KiteShield => (&KITE_SHIELD_CACHE, KITE_SHIELD_BYTES),
        GearTemplate::RoundShield => (&ROUND_SHIELD_CACHE, ROUND_SHIELD_BYTES),
        GearTemplate::OpenHelm => (&OPEN_HELM_CACHE, OPEN_HELM_BYTES),
        GearTemplate::ClosedHelm => (&CLOSED_HELM_CACHE, CLOSED_HELM_BYTES),
        GearTemplate::DrapedHood => (&DRAPED_HOOD_CACHE, DRAPED_HOOD_BYTES),
        GearTemplate::LeatherHood => (&LEATHER_HOOD_CACHE, LEATHER_HOOD_BYTES),
        GearTemplate::PointedHat => (&POINTED_HAT_CACHE, POINTED_HAT_BYTES),
        GearTemplate::CrownCirclet => (&CROWN_CIRCLET_CACHE, CROWN_CIRCLET_BYTES),
        GearTemplate::MageRobe => (&MAGE_ROBE_CACHE, MAGE_ROBE_BYTES),
        GearTemplate::LeatherTunic => (&LEATHER_TUNIC_CACHE, LEATHER_TUNIC_BYTES),
        GearTemplate::FemaleLeatherTunic => {
            (&FEMALE_LEATHER_TUNIC_CACHE, FEMALE_LEATHER_TUNIC_BYTES)
        }
        GearTemplate::FemaleLeatherPants => {
            (&FEMALE_LEATHER_PANTS_CACHE, FEMALE_LEATHER_PANTS_BYTES)
        }
        GearTemplate::TravelingCloak => (&TRAVELING_CLOAK_CACHE, TRAVELING_CLOAK_BYTES),
        GearTemplate::DrapedCloak => (&DRAPED_CLOAK_CACHE, DRAPED_CLOAK_BYTES),
        GearTemplate::LeatherBoots => (&LEATHER_BOOTS_CACHE, LEATHER_BOOTS_BYTES),
        GearTemplate::ThighHighBoots => (&THIGH_HIGH_BOOTS_CACHE, THIGH_HIGH_BOOTS_BYTES),
        GearTemplate::PlatePauldrons => (&PLATE_PAULDRONS_CACHE, PLATE_PAULDRONS_BYTES),
        GearTemplate::LeatherGloves => (&LEATHER_GLOVES_CACHE, LEATHER_GLOVES_BYTES),
        GearTemplate::LeatherBelt => (&LEATHER_BELT_CACHE, LEATHER_BELT_BYTES),
    };
    cache
        .get_or_init(|| parse_humanoid_template(bytes).map_err(|e| e.to_string()))
        .as_ref()
        .ok()
}

fn zone_surface_and_material(
    zone: u8,
    spec: &ProceduralGearSpec,
) -> (ProceduralSurfaceKind, &ActorMaterialSpec) {
    match zone {
        2 => (ProceduralSurfaceKind::ActorSecondary, &spec.secondary),
        3 => (ProceduralSurfaceKind::ActorTrim, &spec.trim),
        _ => (ProceduralSurfaceKind::ActorPrimary, &spec.primary),
    }
}

/// Generates a deterministic procedural gear [`ProcObjectMesh`] using the
/// built-in [`GearTemplate`] selected in `spec`.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{GearTemplate, ProceduralGearSpec};
/// use acrux_terrain::procgen::{ProcLod, generate_gear};
///
/// let spec = ProceduralGearSpec {
///     template: GearTemplate::KiteShield,
///     ..ProceduralGearSpec::default()
/// };
/// let mesh = generate_gear(&spec, 0, ProcLod::Lod0);
/// assert!(!mesh.is_empty());
/// ```
#[must_use]
pub fn generate_gear(spec: &ProceduralGearSpec, variant_index: u8, lod: ProcLod) -> ProcObjectMesh {
    generate_gear_with_template(spec, variant_index, lod, None)
}

/// Generates a deterministic procedural gear [`ProcObjectMesh`], optionally
/// overriding [`ProceduralGearSpec::template`] with a campaign-loaded
/// [`HumanoidTemplateData`].
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{GearTemplate, ProceduralGearSpec};
/// use acrux_terrain::procgen::{
///     ProcLod, generate_gear_with_template, load_builtin_gear_template,
/// };
///
/// let tmpl = load_builtin_gear_template(GearTemplate::OpenHelm);
/// let mesh = generate_gear_with_template(&ProceduralGearSpec::default(), 0, ProcLod::Lod0, tmpl);
/// assert!(!mesh.is_empty());
/// ```
#[must_use]
pub fn generate_gear_with_template(
    spec: &ProceduralGearSpec,
    _variant_index: u8,
    lod: ProcLod,
    custom_template: Option<&HumanoidTemplateData>,
) -> ProcObjectMesh {
    let Some(template) = custom_template.or_else(|| load_builtin_gear_template(spec.template))
    else {
        return ProcObjectMesh::empty();
    };
    if template.lods.is_empty() {
        return ProcObjectMesh::empty();
    }
    let lod_idx = match lod {
        ProcLod::Lod0 => 0,
        ProcLod::Lod1 => 1.min(template.lods.len().saturating_sub(1)),
    };
    let lod_mesh = &template.lods[lod_idx];
    if lod_mesh.vertices.is_empty() || lod_mesh.indices.is_empty() {
        return ProcObjectMesh::empty();
    }

    let s = spec.scale.clamp(0.10, 5.0);
    let axis = Vec3::new(
        spec.axis_scale[0].clamp(0.20, 4.0) * s,
        spec.axis_scale[1].clamp(0.20, 4.0) * s,
        spec.axis_scale[2].clamp(0.20, 4.0) * s,
    );
    let inv_axis = Vec3::new(1.0 / axis.x, 1.0 / axis.y, 1.0 / axis.z);

    let mut buckets: BTreeMap<ProceduralSurfaceKind, (ProcSubMesh, Vec<Option<u32>>)> =
        BTreeMap::new();
    let vert_count = lod_mesh.vertices.len();
    let mut bounds_min = [f32::INFINITY; 3];
    let mut bounds_max = [f32::NEG_INFINITY; 3];
    let mut has_verts = false;

    for tri in lod_mesh.indices.as_chunks::<3>().0 {
        let i0 = usize::from(tri[0]);
        let i1 = usize::from(tri[1]);
        let i2 = usize::from(tri[2]);
        if i0 >= vert_count || i1 >= vert_count || i2 >= vert_count {
            continue;
        }
        let (surface, mat) = zone_surface_and_material(lod_mesh.vertices[i0].zone, spec);
        let (sub, remap) = buckets.entry(surface).or_insert_with(|| {
            let mut sm = ProcSubMesh::new(surface);
            sm.base_color = mat.base_color;
            sm.roughness = mat.roughness.clamp(0.04, 1.0);
            sm.metallic = mat.metallic.clamp(0.0, 1.0);
            sm.emissive = mat.emissive;
            (sm, vec![None; vert_count])
        });

        for &vi in &[i0, i1, i2] {
            let out_idx = if let Some(existing) = remap[vi] {
                existing
            } else {
                let tv = lod_mesh.vertices[vi];
                let p = tv.position * axis;
                let n_raw = tv.normal * inv_axis;
                let n = if n_raw.length_squared() > 1e-10 {
                    n_raw.normalize()
                } else {
                    Vec3::Y
                };
                let shade = tv.ao.clamp(0.55, 1.0);
                has_verts = true;
                for c in 0..3 {
                    bounds_min[c] = bounds_min[c].min(p[c]);
                    bounds_max[c] = bounds_max[c].max(p[c]);
                }
                let next = sub.positions.len() as u32;
                sub.positions.push([p.x, p.y, p.z]);
                sub.normals.push([n.x, n.y, n.z]);
                sub.uvs.push(tv.uv);
                sub.wind_weights.push([0.0, 0.0]);
                sub.colors.push([shade, shade, shade, 1.0]);
                remap[vi] = Some(next);
                next
            };
            sub.indices.push(out_idx);
        }
    }

    if !has_verts {
        return ProcObjectMesh::empty();
    }
    let submeshes = buckets
        .into_values()
        .map(|(sm, _)| sm)
        .filter(|sm| !sm.indices.is_empty())
        .collect();

    ProcObjectMesh {
        submeshes,
        bounds_min,
        bounds_max,
    }
}

/// Computes `(translation, scale_xyz)` in `"head"`-bone local space to fit
/// a headgear mesh with bounds `(gear_min, gear_max)` onto a wearer's measured
/// skull bounds `(skull_min, skull_max)` without skull clipping or aspect blow-up.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::GearTemplate;
/// use acrux_terrain::procgen::compute_head_gear_fit;
/// use bevy_math::Vec3;
///
/// let (t, s) = compute_head_gear_fit(
///     Vec3::new(-0.08, 0.0, -0.09),
///     Vec3::new(0.08, 0.20, 0.09),
///     Vec3::new(-0.10, -0.05, -0.10),
///     Vec3::new(0.10, 0.15, 0.10),
///     Some(GearTemplate::OpenHelm),
/// );
/// assert!(s.min_element() > 0.5);
/// assert!(t.is_finite());
/// ```
#[must_use]
pub fn compute_head_gear_fit(
    skull_min: Vec3,
    skull_max: Vec3,
    gear_min: Vec3,
    gear_max: Vec3,
    template: Option<GearTemplate>,
) -> (Vec3, Vec3) {
    let skull_ext = (skull_max - skull_min).max(Vec3::splat(0.05));
    let skull_center = 0.5 * (skull_min + skull_max);
    let gear_ext = (gear_max - gear_min).max(Vec3::splat(0.02));
    let gear_center = 0.5 * (gear_min + gear_max);

    match template {
        Some(GearTemplate::DrapedHood) => {
            // Hood includes a shoulder cowl, so fit depth, height, and width with generous clearance
            // so slender/pointed ears remain tucked inside the cowl.
            let sx = (skull_ext.x * 2.10) / gear_ext.x;
            let sy = (skull_ext.y * 1.72) / gear_ext.y;
            let sz = (skull_ext.z * 1.56) / gear_ext.z;
            let s = Vec3::splat(sx.max(sy).max(sz));
            let target_top_y = skull_max.y + skull_ext.y * 0.16;
            let t = Vec3::new(
                skull_center.x - gear_center.x * s.x,
                target_top_y - gear_max.y * s.y,
                (skull_center.z - skull_ext.z * 0.06) - gear_center.z * s.z,
            );
            (t, s)
        }
        Some(GearTemplate::LeatherHood) => {
            // Compact fitted leather hood with short neck collar.
            let sx = (skull_ext.x * 1.58) / gear_ext.x;
            let sy = (skull_ext.y * 1.48) / gear_ext.y;
            let sz = (skull_ext.z * 1.42) / gear_ext.z;
            let s = Vec3::splat(sx.max(sy).max(sz));
            let target_top_y = skull_max.y + skull_ext.y * 0.14;
            let t = Vec3::new(
                skull_center.x - gear_center.x * s.x,
                target_top_y - gear_max.y * s.y,
                (skull_center.z - skull_ext.z * 0.04) - gear_center.z * s.z,
            );
            (t, s)
        }
        Some(GearTemplate::PointedHat) => {
            // Wide brim + tall cone: size brim to ~2.25x skull width and seat brim at brow height.
            let sx = (skull_ext.x * 2.25) / gear_ext.x;
            let sz = (skull_ext.z * 2.25) / gear_ext.z;
            let s = Vec3::splat(sx.max(sz));
            let brow_y = skull_min.y + skull_ext.y * 0.54;
            let t = Vec3::new(
                skull_center.x - gear_center.x * s.x,
                brow_y - gear_min.y * s.y,
                skull_center.z - gear_center.z * s.z,
            );
            (t, s)
        }
        Some(GearTemplate::CrownCirclet) => {
            let sx = (skull_ext.x * 1.12) / gear_ext.x;
            let sz = (skull_ext.z * 1.12) / gear_ext.z;
            let s = Vec3::splat(sx.max(sz));
            let brow_y = skull_min.y + skull_ext.y * 0.68;
            let t = Vec3::new(
                skull_center.x - gear_center.x * s.x,
                brow_y - gear_min.y * s.y,
                skull_center.z - gear_center.z * s.z,
            );
            (t, s)
        }
        _ => {
            // OpenHelm, ClosedHelm, or custom rigid helmet: preserve uniform proportions on
            // standard skulls while restraining Y/Z on broad round stout skulls (x/z > 0.94)
            // so dwarves do not get an oversized bobblehead helm.
            let effective_h = skull_ext.y.min(skull_ext.x.max(skull_ext.z) * 1.22);
            let s = if skull_ext.x > skull_ext.z * 0.94 {
                let sx = (skull_ext.x * 1.14) / gear_ext.x;
                let sy = (effective_h * 1.16) / gear_ext.y;
                let sz = (skull_ext.z * 1.16) / gear_ext.z;
                let yz = sy.max(sz);
                Vec3::new(sx, yz, yz)
            } else {
                let sx = (skull_ext.x * 1.22) / gear_ext.x;
                let sy = (effective_h * 1.14) / gear_ext.y;
                let sz = (skull_ext.z * 1.22) / gear_ext.z;
                Vec3::splat(sx.max(sy).max(sz))
            };
            let target_top_y = skull_max.y + effective_h * 0.10;
            let t = Vec3::new(
                skull_center.x - gear_center.x * s.x,
                target_top_y - gear_max.y * s.y,
                skull_center.z - gear_center.z * s.z,
            );
            (t, s)
        }
    }
}

/// Computes `(translation, rotation)` in `"back"` bone-local space to mount a
/// sheathed weapon diagonally across an actor's upper back when out of combat.
///
/// The canonical `"back"` bone sits on the upper back surface with identity
/// orientation (`+X` left, `+Y` up, `-Z` behind the actor). Bladed weapons are
/// angled diagonally with the hilt above the right shoulder (`-X, +Y`) and the
/// blade trailing down-left (`+X, -Y`); polearms and bows center diagonally on
/// the back clear of cloaks and the ground.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::GearTemplate;
/// use acrux_terrain::procgen::compute_back_weapon_transform;
/// use bevy_math::Vec3;
///
/// let (t, rot) = compute_back_weapon_transform(Some(GearTemplate::StraightSword));
/// let blade_dir = rot * Vec3::Y;
/// assert!(t.z < 0.0, "sheathed weapon must sit behind the back (-Z), got {t}");
/// assert!(blade_dir.y < -0.5, "sword blade should angle downward on the back, got {blade_dir}");
/// ```
#[must_use]
pub fn compute_back_weapon_transform(template: Option<GearTemplate>) -> (Vec3, Quat) {
    match template {
        Some(GearTemplate::ShortBow) => {
            // Bow limbs span +/-Y with curve in +/-X, so a pure Z diagonal tilt lays it flat
            // across the upper back behind any cloak without poking into the torso.
            let rot = Quat::from_rotation_x(-0.04) * Quat::from_rotation_z(0.52);
            (Vec3::new(0.0, -0.10, -0.068), rot.normalize())
        }
        Some(GearTemplate::Halberd | GearTemplate::Staff) => {
            // Keep axe/staff head high above the right shoulder and butt clear of the ground.
            let rot = Quat::from_rotation_x(-0.05) * Quat::from_rotation_z(0.42);
            (Vec3::new(-0.02, -0.22, -0.058), rot.normalize())
        }
        Some(GearTemplate::GreatSword) => {
            // Diagonal across the back with long hilt above the right shoulder.
            let rot = Quat::from_rotation_x(-0.05) * Quat::from_rotation_z(PI + 0.48);
            (Vec3::new(-0.12, 0.03, -0.044), rot.normalize())
        }
        Some(GearTemplate::Dagger) => {
            // Compact diagonal carry across the mid-back.
            let rot = Quat::from_rotation_x(-0.05) * Quat::from_rotation_z(PI + 0.72);
            (Vec3::new(-0.08, -0.12, -0.045), rot.normalize())
        }
        _ => {
            // StraightSword and custom weapons: hilt above right shoulder, blade down-left.
            let rot = Quat::from_rotation_x(-0.06) * Quat::from_rotation_z(PI + 0.56);
            (Vec3::new(-0.11, 0.02, -0.052), rot.normalize())
        }
    }
}

/// Computes `(translation, rotation)` in `"hand_r"` or `"hand_l"` bone-local space
/// for rigid held gear (weapons and shields).
///
/// Canonical Acrux arm bones point down the limb along `-Y` (`+Y` points back up
/// through the forearm toward the shoulder, `+Z` points forward out of the fist,
/// and `-X` points outward on the right arm). Weapon templates are authored upright
/// along `+Y` for ground pickups and previews, so mounting them onto `hand_r`
/// without rotating pitches the blade straight up inside the arm. This function
/// seats each weapon's grip inside the palm and rotates blades/polearms forward
/// along `+Z` (with vertical crossguard edges) so held weapons clear the arm and
/// body cleanly in idle, walk, and combat poses.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::GearTemplate;
/// use acrux_terrain::procgen::compute_hand_gear_transform;
/// use bevy_math::Vec3;
///
/// let (t, rot) = compute_hand_gear_transform(false, Some(GearTemplate::StraightSword));
/// let blade_dir = rot * Vec3::Y;
/// assert!(blade_dir.z > 0.9, "sword blade must point forward (+Z), got {blade_dir}");
/// assert!(t.y < 0.0, "grip should sit down in the palm below the wrist");
/// ```
#[must_use]
pub fn compute_hand_gear_transform(
    is_left_hand: bool,
    template: Option<GearTemplate>,
) -> (Vec3, Quat) {
    if is_left_hand {
        return match template {
            Some(GearTemplate::KiteShield | GearTemplate::RoundShield) => {
                // Seat shield slightly outside the left forearm so the rim clears the hip/pauldron.
                (Vec3::new(0.035, -0.020, 0.030), Quat::IDENTITY)
            }
            _ => (Vec3::new(0.015, -0.065, 0.025), Quat::IDENTITY),
        };
    }

    match template {
        Some(GearTemplate::ShortBow) => {
            // Bow limbs span +/-Y with curve in +/-X: turn curve into forward/back +/-Z,
            // tilt slightly forward so upper limb clears the shoulder, and seat outside the wrist.
            let rot = Quat::from_rotation_x(0.32) * Quat::from_rotation_y(FRAC_PI_2);
            (Vec3::new(-0.045, -0.065, 0.055), rot.normalize())
        }
        Some(GearTemplate::Halberd | GearTemplate::Staff) => {
            // Polearms/staves extend forward/back along +/-Z out of the right palm, clear of arm/shoulder.
            let rot = Quat::from_rotation_x(FRAC_PI_2 + 0.14);
            (Vec3::new(-0.025, -0.065, 0.025), rot.normalize())
        }
        Some(GearTemplate::KiteShield | GearTemplate::RoundShield) => {
            (Vec3::new(-0.035, -0.020, 0.030), Quat::IDENTITY)
        }
        _ => {
            // Swords, daggers, and custom upright weapons: spin crossguard/edge into vertical Y-Z
            // plane and pitch blade forward (+Z) slightly downward out of the right fist.
            let rot = Quat::from_rotation_x(FRAC_PI_2 + 0.22) * Quat::from_rotation_y(FRAC_PI_2);
            (Vec3::new(-0.015, -0.065, 0.025), rot.normalize())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_gear_all_builtin_templates_produce_valid_lods_and_bounds() {
        for template in GearTemplate::ALL {
            let spec = ProceduralGearSpec {
                template,
                ..ProceduralGearSpec::default()
            };
            let lod0 = generate_gear(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_gear(&spec, 0, ProcLod::Lod1);
            assert!(!lod0.is_empty(), "{template:?} LOD0 must not be empty");
            assert!(!lod1.is_empty(), "{template:?} LOD1 must not be empty");
            assert!(
                lod1.triangle_count() <= lod0.triangle_count(),
                "{template:?} LOD1 ({}) should not exceed LOD0 ({})",
                lod1.triangle_count(),
                lod0.triangle_count()
            );
            let extent_y = lod0.bounds_max[1] - lod0.bounds_min[1];
            assert!(
                extent_y > 0.025 && extent_y < 3.0,
                "{template:?} unexpected vertical extent {extent_y}"
            );
        }
    }

    #[test]
    fn test_compute_head_gear_fit_encloses_skull_across_all_humanoid_templates() {
        use crate::procgen::build_actor_rig;
        use acrux_domain::procedural::{
            BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec,
        };

        let headgear = [
            GearTemplate::OpenHelm,
            GearTemplate::ClosedHelm,
            GearTemplate::DrapedHood,
            GearTemplate::LeatherHood,
            GearTemplate::PointedHat,
            GearTemplate::CrownCirclet,
        ];
        for body_tmpl in HumanoidTemplate::BAKED_IN {
            let actor = ProceduralActorSpec {
                body_plan: BodyPlan::Biped(BipedSpec {
                    template: body_tmpl,
                    height_m: if matches!(
                        body_tmpl,
                        HumanoidTemplate::MaleStout | HumanoidTemplate::FemaleStout
                    ) {
                        1.50
                    } else {
                        1.80
                    },
                    ..BipedSpec::default()
                }),
                ..ProceduralActorSpec::default()
            };
            let rig = build_actor_rig(&actor, 0, ProcLod::Lod0);
            let Some((skull_min, skull_max)) = rig.head_bounds else {
                panic!("{body_tmpl:?} must report measured head_bounds");
            };
            for gear_tmpl in headgear {
                let mesh = generate_gear(
                    &ProceduralGearSpec {
                        template: gear_tmpl,
                        ..ProceduralGearSpec::default()
                    },
                    0,
                    ProcLod::Lod0,
                );
                let g_min = Vec3::from_array(mesh.bounds_min);
                let g_max = Vec3::from_array(mesh.bounds_max);
                let (t, s) =
                    compute_head_gear_fit(skull_min, skull_max, g_min, g_max, Some(gear_tmpl));
                let fit_min = g_min * s + t;
                let fit_max = g_max * s + t;
                assert!(
                    fit_max.x > skull_max.x && fit_min.x < skull_min.x,
                    "{gear_tmpl:?} on {body_tmpl:?} must enclose skull X"
                );
                assert!(
                    fit_max.z > skull_max.z && fit_min.z < skull_min.z,
                    "{gear_tmpl:?} on {body_tmpl:?} must enclose skull Z"
                );
                if gear_tmpl != GearTemplate::CrownCirclet {
                    assert!(
                        fit_max.y > skull_max.y,
                        "{gear_tmpl:?} on {body_tmpl:?} must clear skull crown Y"
                    );
                }
                if gear_tmpl == GearTemplate::OpenHelm {
                    if body_tmpl == HumanoidTemplate::MaleRegular {
                        assert!(
                            (s.x - s.y).abs() < 1e-5 && (s.y - s.z).abs() < 1e-5,
                            "MaleRegular OpenHelm must stay strictly uniform, got {s:?}"
                        );
                    }
                    if matches!(
                        body_tmpl,
                        HumanoidTemplate::MaleStout | HumanoidTemplate::FemaleStout
                    ) {
                        let helm_h = fit_max.y - fit_min.y;
                        assert!(
                            helm_h < 0.43,
                            "{body_tmpl:?} OpenHelm height ({helm_h:.3}m) must stay compact (< 0.43m)"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_skinned_boots_enclose_feet_across_all_humanoid_templates() {
        use crate::procgen::{MeshBuilder, build_actor_rig, build_skinned_gear_mesh};
        use acrux_domain::procedural::{
            BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec,
        };

        let boot_templates = [GearTemplate::LeatherBoots, GearTemplate::ThighHighBoots];
        for body_tmpl in HumanoidTemplate::BAKED_IN {
            let height_m = if matches!(
                body_tmpl,
                HumanoidTemplate::MaleStout | HumanoidTemplate::FemaleStout
            ) {
                1.50
            } else {
                1.80
            };
            let biped = BipedSpec {
                template: body_tmpl,
                height_m,
                ..BipedSpec::default()
            };
            let actor = ProceduralActorSpec {
                body_plan: BodyPlan::Biped(biped.clone()),
                ..ProceduralActorSpec::default()
            };
            let seed = MeshBuilder::derive_variant_seed(actor.seed, 0);
            let rig = build_actor_rig(&actor, 0, ProcLod::Lod0);
            let Some(ref body_skin) = rig.skinned_mesh else {
                panic!("{body_tmpl:?} must produce skinned_mesh");
            };
            let bone_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();

            let y_lo = 0.02 * height_m;
            let y_hi = 0.16 * height_m;

            for side_sign in [1.0_f32, -1.0_f32] {
                let mut f_min_x = f32::INFINITY;
                let mut f_max_x = f32::NEG_INFINITY;
                let mut f_min_z = f32::INFINITY;
                let mut f_max_z = f32::NEG_INFINITY;
                for sub in &body_skin.submeshes {
                    for p in &sub.positions {
                        if p[1] >= y_lo && p[1] <= y_hi && p[0] * side_sign > 0.01 * height_m {
                            f_min_x = f_min_x.min(p[0]);
                            f_max_x = f_max_x.max(p[0]);
                            f_min_z = f_min_z.min(p[2]);
                            f_max_z = f_max_z.max(p[2]);
                        }
                    }
                }
                assert!(
                    f_min_x < f_max_x,
                    "{body_tmpl:?} side {side_sign} must have foot vertices"
                );

                for boot_tmpl in boot_templates {
                    let Some(gear_data) = load_builtin_gear_template(boot_tmpl) else {
                        panic!("{boot_tmpl:?} must load");
                    };
                    let boot_mesh = build_skinned_gear_mesh(
                        gear_data,
                        &biped,
                        seed,
                        ProcLod::Lod0,
                        &bone_names,
                        &ActorMaterialSpec::default(),
                    );
                    let mut b_min_x = f32::INFINITY;
                    let mut b_max_x = f32::NEG_INFINITY;
                    let mut b_min_z = f32::INFINITY;
                    let mut b_max_z = f32::NEG_INFINITY;
                    for sub in &boot_mesh.submeshes {
                        for p in &sub.positions {
                            if p[1] >= y_lo && p[1] <= y_hi && p[0] * side_sign > 0.005 * height_m {
                                b_min_x = b_min_x.min(p[0]);
                                b_max_x = b_max_x.max(p[0]);
                                b_min_z = b_min_z.min(p[2]);
                                b_max_z = b_max_z.max(p[2]);
                            }
                        }
                    }
                    assert!(
                        b_min_x <= f_min_x && b_max_x >= f_max_x,
                        "{boot_tmpl:?} on {body_tmpl:?} side {side_sign}: boot X [{b_min_x:.3}, {b_max_x:.3}] must enclose foot X [{f_min_x:.3}, {f_max_x:.3}]"
                    );
                    assert!(
                        b_min_z <= f_min_z && b_max_z >= f_max_z,
                        "{boot_tmpl:?} on {body_tmpl:?} side {side_sign}: boot Z [{b_min_z:.3}, {b_max_z:.3}] must enclose foot Z [{f_min_z:.3}, {f_max_z:.3}]"
                    );
                }
            }
        }
    }

    #[test]
    fn test_compute_hand_gear_transform_orients_weapons_forward_out_of_arm() {
        let cases = [
            (false, Some(GearTemplate::StraightSword), 0.90),
            (false, Some(GearTemplate::GreatSword), 0.90),
            (false, Some(GearTemplate::Dagger), 0.90),
            (false, Some(GearTemplate::Halberd), 0.90),
            (false, Some(GearTemplate::Staff), 0.90),
            (false, Some(GearTemplate::ShortBow), 0.25),
            (false, None, 0.90),
        ];
        for (is_left, template, min_fwd_z) in cases {
            let (translation, rotation) = compute_hand_gear_transform(is_left, template);
            let blade_dir = rotation * Vec3::Y;
            assert!(
                blade_dir.z >= min_fwd_z,
                "{template:?} blade_dir={blade_dir:?} should project forward (+Z >= {min_fwd_z}), not up into the arm"
            );
            assert!(
                translation.y < 0.0,
                "{template:?} grip translation {translation:?} should seat inside palm below wrist"
            );
        }
    }

    #[test]
    fn test_mage_robe_sleeves_leave_hands_uncovered_across_all_humanoid_templates() {
        use crate::procgen::{MeshBuilder, build_actor_rig, build_skinned_gear_mesh};
        use acrux_domain::procedural::{
            BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec,
        };

        let Some(robe_data) = load_builtin_gear_template(GearTemplate::MageRobe) else {
            panic!("MageRobe template must load");
        };
        for body_tmpl in HumanoidTemplate::BAKED_IN {
            let biped = BipedSpec {
                template: body_tmpl,
                height_m: 1.80,
                ..BipedSpec::default()
            };
            let actor = ProceduralActorSpec {
                body_plan: BodyPlan::Biped(biped.clone()),
                ..ProceduralActorSpec::default()
            };
            let seed = MeshBuilder::derive_variant_seed(actor.seed, 0);
            let rig = build_actor_rig(&actor, 0, ProcLod::Lod0);
            let Some(ref body_skin) = rig.skinned_mesh else {
                panic!("{body_tmpl:?} must produce skinned_mesh");
            };
            let bone_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();
            let robe_mesh = build_skinned_gear_mesh(
                robe_data,
                &biped,
                seed,
                ProcLod::Lod0,
                &bone_names,
                &ActorMaterialSpec::default(),
            );
            let body_max_x = body_skin
                .submeshes
                .iter()
                .flat_map(|s| s.positions.iter())
                .map(|p| p[0].abs())
                .fold(0.0_f32, f32::max);
            let robe_max_x = robe_mesh
                .submeshes
                .iter()
                .flat_map(|s| s.positions.iter())
                .map(|p| p[0].abs())
                .fold(0.0_f32, f32::max);
            assert!(
                robe_max_x < body_max_x - 0.08,
                "{body_tmpl:?}: robe sleeve max |X| ({robe_max_x:.3}m) must stop well proximal to fingertips ({body_max_x:.3}m)"
            );
        }
    }

    #[test]
    fn test_bladed_weapon_templates_are_authored_hilt_down_tip_up() {
        let templates = [
            GearTemplate::StraightSword,
            GearTemplate::GreatSword,
            GearTemplate::Dagger,
        ];
        for template in templates {
            let mesh = generate_gear(
                &ProceduralGearSpec {
                    template,
                    ..ProceduralGearSpec::default()
                },
                0,
                ProcLod::Lod0,
            );
            let y_min = mesh.bounds_min[1];
            let y_max = mesh.bounds_max[1];
            let span = y_max - y_min;
            let mut bot_min_x = f32::INFINITY;
            let mut bot_max_x = f32::NEG_INFINITY;
            let mut top_min_x = f32::INFINITY;
            let mut top_max_x = f32::NEG_INFINITY;
            for sub in &mesh.submeshes {
                for p in &sub.positions {
                    if p[1] <= y_min + span * 0.28 {
                        bot_min_x = bot_min_x.min(p[0]);
                        bot_max_x = bot_max_x.max(p[0]);
                    }
                    if p[1] >= y_min + span * 0.72 {
                        top_min_x = top_min_x.min(p[0]);
                        top_max_x = top_max_x.max(p[0]);
                    }
                }
            }
            let hilt_width = bot_max_x - bot_min_x;
            let tip_width = top_max_x - top_min_x;
            assert!(
                hilt_width > tip_width,
                "{template:?} must be hilt-down (bot width {hilt_width:.3}m > tip width {tip_width:.3}m)"
            );
            assert!(
                y_min < 0.0 && y_max > -y_min * 2.0,
                "{template:?} grip origin y=0 must sit near hilt (bounds Y [{y_min:.3}, {y_max:.3}])"
            );
        }
    }

    #[test]
    fn test_second_skin_gear_and_body_mask_cover_all_humanoid_templates() {
        use crate::procgen::{
            BodyCoverageMask, MeshBuilder, build_actor_rig, build_masked_biped_body_mesh,
            build_second_skin_gear_mesh,
        };
        use acrux_domain::procedural::{
            BipedSpec, BodyPlan, HumanoidTemplate, ProceduralActorSpec,
        };

        let second_skin_templates = [
            GearTemplate::FemaleLeatherPants,
            GearTemplate::LeatherBoots,
            GearTemplate::ThighHighBoots,
            GearTemplate::LeatherGloves,
        ];
        let full_mask = BodyCoverageMask {
            hide_torso: true,
            hide_arms: true,
            hide_legs: true,
            hide_feet: true,
            hide_hands: true,
            suppress_waist_relief: true,
            suppress_boot_relief: true,
        };

        for body_tmpl in HumanoidTemplate::BAKED_IN {
            let biped = BipedSpec {
                template: body_tmpl,
                height_m: if matches!(
                    body_tmpl,
                    HumanoidTemplate::MaleStout | HumanoidTemplate::FemaleStout
                ) {
                    1.50
                } else {
                    1.80
                },
                ..BipedSpec::default()
            };
            let actor = ProceduralActorSpec {
                body_plan: BodyPlan::Biped(biped.clone()),
                ..ProceduralActorSpec::default()
            };
            let seed = MeshBuilder::derive_variant_seed(actor.seed, 0);
            let rig = build_actor_rig(&actor, 0, ProcLod::Lod0);
            let bone_names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();

            let Some(bare) = build_masked_biped_body_mesh(
                &actor,
                &biped,
                seed,
                ProcLod::Lod0,
                &bone_names,
                BodyCoverageMask::default(),
            ) else {
                panic!("{body_tmpl:?} bare body mesh must build");
            };
            let Some(masked) = build_masked_biped_body_mesh(
                &actor,
                &biped,
                seed,
                ProcLod::Lod0,
                &bone_names,
                full_mask,
            ) else {
                panic!("{body_tmpl:?} masked body mesh must build");
            };
            assert!(
                masked.triangle_count() < bare.triangle_count(),
                "{body_tmpl:?}: masked body ({}) must cull covered triangles from bare body ({})",
                masked.triangle_count(),
                bare.triangle_count()
            );

            for gear_tmpl in second_skin_templates {
                let Some(mesh) = build_second_skin_gear_mesh(
                    gear_tmpl,
                    &biped,
                    seed,
                    ProcLod::Lod0,
                    &bone_names,
                    &ActorMaterialSpec::default(),
                    &ActorMaterialSpec::default(),
                ) else {
                    panic!("{gear_tmpl:?} on {body_tmpl:?} must build second-skin mesh");
                };
                assert!(
                    !mesh.is_empty() && mesh.submeshes.iter().all(ProcSubMesh::is_skinned),
                    "{gear_tmpl:?} on {body_tmpl:?} must produce non-empty skinned submeshes"
                );
            }
        }
    }

    #[test]
    fn test_compute_back_weapon_transform_places_weapons_behind_back() {
        let cases = [
            (Some(GearTemplate::StraightSword), true),
            (Some(GearTemplate::GreatSword), true),
            (Some(GearTemplate::Dagger), true),
            (Some(GearTemplate::Halberd), false),
            (Some(GearTemplate::Staff), false),
            (Some(GearTemplate::ShortBow), false),
        ];
        for (template, blade_points_down) in cases {
            let (t, rot) = compute_back_weapon_transform(template);
            assert!(
                t.z < -0.03,
                "{template:?} must sit behind back (-Z), got {t:?}"
            );
            let dir = rot * Vec3::Y;
            if blade_points_down {
                assert!(
                    dir.y < -0.5,
                    "{template:?} blade should angle down-left on back, got {dir:?}"
                );
            } else {
                assert!(
                    dir.y > 0.5,
                    "{template:?} head should point up-right on back, got {dir:?}"
                );
            }
        }
    }
}
