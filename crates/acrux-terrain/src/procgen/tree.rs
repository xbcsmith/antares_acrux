// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural tree generator using Da Vinci area conservation, parallel-transport
//! limb extrusion, twig-anchored foliage clusters, spherical canopy normals, and
//! dual cluster/crown ambient occlusion.

use crate::procgen::builder::{MeshBuilder, ProcLod, ProcObjectMesh};
use acrux_domain::procedural::{
    BranchingStyle, LeafCardPattern, ProceduralSurfaceKind, ProceduralTreeSpec,
};
use bevy_math::{Quat, Vec3};
use rand::RngExt;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use std::f32::consts::TAU;

/// Golden angle in radians (`~137.508 deg`) for phyllotactic branch placement.
pub(crate) const GOLDEN_ANGLE_RAD: f32 = 2.399_963_2;

/// Equal-fork radius factor (`1 / sqrt(2)`) preserving cross-sectional area.
const EQUAL_FORK_RATIO: f32 = 0.707_106_77;

/// Leader radius ratio for hierarchical `TieredConical` and `Columnar` whorls.
const LEADER_RATIO: f32 = 0.85;

/// Remaining lateral bundle radius ratio (`sqrt(1 - 0.85^2)`).
const LATERAL_RATIO: f32 = 0.526_782_7;

/// Azimuth jitter half-range around golden-angle steps.
const AZIMUTH_JITTER_RAD: f32 = 0.18;

/// Normalized height threshold below which 5-lobe quadratic root flare applies.
const ROOT_FLARE_HEIGHT_RATIO: f32 = 0.15;

/// Trunk base sink depth expressed as a multiple of `trunk_radius_m`.
const ROOT_SINK_RADIUS_RATIO: f32 = 0.35;

/// Embed distance of child limb start points inside the parent axis.
const CHILD_EMBED_RADIUS_RATIO: f32 = 0.35;

/// Collar radius multiplier where a child limb emerges from its parent.
const COLLAR_RADIUS_SCALE: f32 = 1.18;

/// Minimum foliage cluster count emitted at `Lod0` for foliaged trees.
const MIN_CLUSTERS_LOD0: usize = 18;

/// Maximum foliage cluster count emitted at `Lod0` for foliaged trees.
const MAX_CLUSTERS_LOD0: usize = 45;

/// `Lod1` cluster retention ratio relative to `Lod0`.
const LOD1_CLUSTER_RATIO: f32 = 0.40;

/// `Lod1` cluster radius boost compensating for reduced cluster count.
const LOD1_RADIUS_SCALE: f32 = 1.35;

/// Width of the procedural leaf cutout atlas in texels (matches `acrux-client`).
const LEAF_ATLAS_WIDTH: f32 = 512.0;

/// Height of the procedural leaf cutout atlas in texels (matches `acrux-client`).
const LEAF_ATLAS_HEIGHT: f32 = 256.0;

/// Width of one `3x2` cell in the leaf atlas.
const LEAF_ATLAS_CELL_W: f32 = 170.0;

/// Height of one `3x2` cell in the leaf atlas.
const LEAF_ATLAS_CELL_H: f32 = 128.0;

/// Texel inset applied to each leaf atlas cell to avoid cross-cell bleeding.
const LEAF_ATLAS_INSET_TEXELS: f32 = 2.0;

#[derive(Clone, Copy)]
pub(crate) struct FoliageClusterAnchor {
    pub(crate) center: Vec3,
    pub(crate) radius: f32,
}

#[derive(Clone, Copy)]
struct LimbContext<'a> {
    spec: &'a ProceduralTreeSpec,
    lod: ProcLod,
    max_level: u8,
    trunk_sides: usize,
    limb_steps: usize,
}

struct SkeletonState {
    builder: MeshBuilder,
    terminal_anchors: Vec<FoliageClusterAnchor>,
    penultimate_anchors: Vec<FoliageClusterAnchor>,
    limb_points: Vec<(Vec3, Vec3, f32)>,
}

/// Returns the normalized UV sub-rectangle `[u_min, v_min, u_max, v_max]` for `pattern`
/// matching `acrux_client::foliage_material::leaf_atlas_uv_rect`.
#[must_use]
pub(crate) fn leaf_atlas_uv_rect(pattern: LeafCardPattern) -> [f32; 4] {
    let (col, row) = match pattern {
        LeafCardPattern::BroadCluster => (0_u32, 0_u32),
        LeafCardPattern::NeedleSpray => (1, 0),
        LeafCardPattern::SerratedSprig => (2, 0),
        LeafCardPattern::HangingCurtain => (0, 1),
        LeafCardPattern::PodCluster => (1, 1),
        LeafCardPattern::SculptedBlob | LeafCardPattern::None => (2, 1),
    };
    let u0 = (col as f32 * LEAF_ATLAS_CELL_W + LEAF_ATLAS_INSET_TEXELS) / LEAF_ATLAS_WIDTH;
    let v0 = (row as f32 * LEAF_ATLAS_CELL_H + LEAF_ATLAS_INSET_TEXELS) / LEAF_ATLAS_HEIGHT;
    let u1 = ((col + 1) as f32 * LEAF_ATLAS_CELL_W - LEAF_ATLAS_INSET_TEXELS) / LEAF_ATLAS_WIDTH;
    let v1 = ((row + 1) as f32 * LEAF_ATLAS_CELL_H - LEAF_ATLAS_INSET_TEXELS) / LEAF_ATLAS_HEIGHT;
    [u0, v0, u1, v1]
}

/// Generates a deterministic multi-surface procedural tree mesh for `spec`,
/// variant index `variant_index`, and detail tier `lod`.
///
/// Uses Da Vinci cross-sectional area conservation (`r_p^2 = sum(r_c^2)`),
/// quadratic 5-lobe basal root flare sunk below `y = 0`, parallel-transport
/// trunk and limb extrusion, twig-anchored multi-cluster foliage canopies,
/// spherical canopy normals, and dual cluster/crown ambient occlusion.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::{BranchingStyle, ProceduralTreeSpec};
/// use acrux_terrain::procgen::{generate_tree, ProcLod};
///
/// let spec = ProceduralTreeSpec {
///     branching: BranchingStyle::Spreading,
///     ..ProceduralTreeSpec::default()
/// };
/// let mesh = generate_tree(&spec, 0, ProcLod::Lod0);
/// assert!(mesh.bounds_min[1] < 0.0);
/// assert!(mesh.triangle_count() > 0);
/// ```
#[must_use]
pub fn generate_tree(spec: &ProceduralTreeSpec, variant_index: u8, lod: ProcLod) -> ProcObjectMesh {
    let seed = MeshBuilder::derive_variant_seed(spec.seed, variant_index);
    let mut rng = ChaCha8Rng::seed_from_u64(seed);

    let (trunk_sides, limb_steps) = match lod {
        ProcLod::Lod0 => (10_usize, 6_usize),
        ProcLod::Lod1 => (6_usize, 4_usize),
    };
    let ctx = LimbContext {
        spec,
        lod,
        max_level: spec.branch_levels.clamp(1, 4),
        trunk_sides,
        limb_steps,
    };

    let mut state = SkeletonState {
        builder: MeshBuilder::new(),
        terminal_anchors: Vec::new(),
        penultimate_anchors: Vec::new(),
        limb_points: Vec::new(),
    };
    state.builder.set_surface_material(
        ProceduralSurfaceKind::PrimaryBody,
        [1.0, 1.0, 1.0, 1.0],
        spec.body_roughness.clamp(0.04, 1.0),
        spec.body_metallic.clamp(0.0, 1.0),
        [0.0, 0.0, 0.0, 0.0],
    );

    let flare_phase = rng.random_range(0.0..TAU);
    let base_azimuth = rng.random_range(0.0..TAU);

    match spec.branching {
        BranchingStyle::Spreading => {
            build_spreading_skeleton(&ctx, &mut state, &mut rng, flare_phase, base_azimuth, false);
        }
        BranchingStyle::TieredConical => {
            build_tiered_skeleton(&ctx, &mut state, &mut rng, flare_phase, base_azimuth, false);
        }
        BranchingStyle::Columnar => {
            build_tiered_skeleton(&ctx, &mut state, &mut rng, flare_phase, base_azimuth, true);
        }
        BranchingStyle::Weeping => {
            build_weeping_skeleton(&ctx, &mut state, &mut rng, flare_phase, base_azimuth);
        }
        BranchingStyle::BareSkeletal => {
            build_spreading_skeleton(&ctx, &mut state, &mut rng, flare_phase, base_azimuth, true);
        }
    }

    let emits_foliage = spec.branching != BranchingStyle::BareSkeletal
        && spec.foliage_density > 0.0
        && spec.leaf_pattern != LeafCardPattern::None;

    if emits_foliage {
        let density_scale = spec.foliage_density.clamp(0.5, 2.0);
        let target_lod0 =
            ((24.0 * density_scale).round() as usize).clamp(MIN_CLUSTERS_LOD0, MAX_CLUSTERS_LOD0);

        // Grow real side-twig spurs off existing limbs if low branch_levels left fewer
        // than `target_lod0` anchors, so leaves are always physically twig-anchored.
        top_up_with_side_twigs(&ctx, &mut state, &mut rng, target_lod0);

        let mut candidates = state.terminal_anchors;
        candidates.extend(state.penultimate_anchors);

        let target_count = match lod {
            ProcLod::Lod0 => target_lod0.min(candidates.len()),
            ProcLod::Lod1 => ((target_lod0 as f32 * LOD1_CLUSTER_RATIO).round() as usize)
                .max(6)
                .min(candidates.len()),
        };
        let mut selected = select_evenly_spaced(&candidates, target_count);
        if lod == ProcLod::Lod1 {
            for anchor in &mut selected {
                anchor.radius *= LOD1_RADIUS_SCALE;
            }
        }

        if !selected.is_empty() {
            state.builder.set_surface_material(
                ProceduralSurfaceKind::Foliage,
                [1.0, 1.0, 1.0, 1.0],
                0.82,
                0.0,
                spec.foliage_emissive,
            );
            emit_foliage_clusters(
                &mut state.builder,
                &selected,
                spec.leaf_pattern,
                spec.foliage_color,
                spec.foliage_tip_color,
                spec.height_m,
                spec.crown_radius_m,
                lod,
                seed ^ 0x51A7_E9C3_B24D_110F,
            );
        }
    }

    state.builder.finish()
}

fn build_spreading_skeleton(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    flare_phase: f32,
    base_azimuth: f32,
    bare: bool,
) {
    let spec = ctx.spec;
    let trunk_top_y = spec.height_m * spec.branch_start_ratio.clamp(0.15, 0.85);
    let twist = if bare {
        spec.trunk_twist.max(0.45)
    } else {
        spec.trunk_twist
    };
    let (trunk_top, trunk_dir, trunk_top_r) = emit_trunk(
        ctx,
        state,
        rng,
        trunk_top_y,
        spec.trunk_radius_m * 0.72,
        twist,
        flare_phase,
    );

    let fork_count = if bare { 3_usize } else { 4_usize };
    let child_r = trunk_top_r / (fork_count as f32).sqrt();
    let fork_angle = spec.branch_angle_deg.to_radians();
    let droop = if bare {
        spec.gravity_droop * 0.45
    } else {
        spec.gravity_droop
    };
    let primary_len = (spec.height_m - trunk_top_y).max(spec.crown_radius_m * 0.55) * 0.58;

    for i in 0..fork_count {
        let az = base_azimuth
            + i as f32 * GOLDEN_ANGLE_RAD
            + rng.random_range(-AZIMUTH_JITTER_RAD..AZIMUTH_JITTER_RAD);
        let pitch = fork_angle + rng.random_range(-0.14..0.14);
        let dir = branch_dir_from_parent(trunk_dir, az, pitch);
        let len = primary_len * rng.random_range(0.84..1.14);
        grow_recursive_branch(
            ctx,
            state,
            rng,
            BranchRequest {
                origin: trunk_top,
                dir,
                length: len,
                start_radius: child_r,
                parent_radius: trunk_top_r,
                level: 1,
                droop,
                phototropism: spec.phototropism,
                twist,
                cap_end: bare,
                weeping: false,
            },
        );
    }
}

fn build_tiered_skeleton(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    flare_phase: f32,
    base_azimuth: f32,
    columnar: bool,
) {
    let spec = ctx.spec;
    let apex_y = if columnar {
        spec.height_m * 0.96
    } else {
        spec.height_m
    };
    let apex_r = (spec.trunk_radius_m * 0.14).max(0.02);
    let trunk_steps = match ctx.lod {
        ProcLod::Lod0 => 10_usize,
        ProcLod::Lod1 => 6_usize,
    };
    let sink_y = -ROOT_SINK_RADIUS_RATIO * spec.trunk_radius_m;
    let mut points = Vec::with_capacity(trunk_steps + 1);
    let mut radii = Vec::with_capacity(trunk_steps + 1);

    points.push(Vec3::new(0.0, sink_y, 0.0));
    radii.push(spec.trunk_radius_m);
    points.push(Vec3::new(0.0, 0.04 * spec.height_m, 0.0));
    radii.push(spec.trunk_radius_m * 0.94);

    let mut pos = points[1];
    let mut dir = Vec3::Y;
    let remain_h = (apex_y - pos.y).max(0.2);
    let step_len = remain_h / (trunk_steps - 1) as f32;
    let sway = spec.trunk_twist * if columnar { 0.05 } else { 0.09 };

    for step in 2..=trunk_steps {
        let t = (step - 1) as f32 / (trunk_steps - 1) as f32;
        let twist_jitter = Vec3::new(
            rng.random_range(-sway..sway),
            0.0,
            rng.random_range(-sway..sway),
        );
        dir = (dir + Vec3::Y * 0.25 + twist_jitter).normalize_or_zero();
        pos += dir * step_len;
        if step == trunk_steps {
            pos.y = apex_y;
        }
        points.push(pos);
        let r = spec.trunk_radius_m * (1.0 - t) + apex_r * t;
        radii.push(r.max(0.015));
    }

    push_flared_trunk_tube(
        ctx,
        state,
        &points,
        &radii,
        spec.body_color,
        spec.body_accent_color,
        spec.height_m,
        spec.root_flare,
        flare_phase,
        true,
    );

    let start_t = spec.branch_start_ratio.clamp(0.15, 0.78);
    let tier_count = match (columnar, ctx.max_level) {
        (true, _) => (5 + usize::from(ctx.max_level)).clamp(6, 8),
        (false, 1) => 4,
        (false, 2) => 5,
        (false, _) => 6,
    };
    let mut az = base_azimuth;
    let base_angle = if columnar {
        (spec.branch_angle_deg * 0.45)
            .clamp(12.0, 26.0)
            .to_radians()
    } else {
        spec.branch_angle_deg.clamp(42.0, 82.0).to_radians()
    };

    for tier in 0..tier_count {
        let tier_t = if tier_count > 1 {
            tier as f32 / (tier_count - 1) as f32
        } else {
            0.5
        };
        let h_norm = start_t + (0.93 - start_t) * tier_t;
        let (whorl_pos, whorl_r) = sample_polyline(&points, &radii, h_norm);

        let k = if columnar {
            4_usize
        } else if tier_t > 0.78 {
            3_usize
        } else {
            5_usize
        };
        // Exact Da Vinci split: leader keeps LEADER_RATIO, k laterals share the rest.
        let lateral_r = (whorl_r * LATERAL_RATIO / (k as f32).sqrt()).max(0.02);
        let cone_scale = if columnar {
            (0.55 + 0.40 * (1.0 - (tier_t - 0.35).abs() * 1.45)).clamp(0.28, 0.90)
        } else {
            (1.0 - 0.72 * tier_t).max(0.24)
        };
        let lateral_len = (spec.crown_radius_m * cone_scale).max(0.32);

        for _ in 0..k {
            az += GOLDEN_ANGLE_RAD + rng.random_range(-AZIMUTH_JITTER_RAD..AZIMUTH_JITTER_RAD);
            let pitch = if columnar {
                base_angle + rng.random_range(-0.08..0.08)
            } else {
                base_angle + (1.0 - tier_t) * 0.24 - tier_t * 0.26 + rng.random_range(-0.09..0.09)
            };
            let branch_dir = branch_dir_from_parent(Vec3::Y, az, pitch);
            let len = lateral_len * rng.random_range(0.86..1.12);
            let level_cap = ctx.max_level.min(2);
            let branch_level = if level_cap >= 2 && tier_t < 0.75 {
                1
            } else {
                ctx.max_level
            };
            grow_recursive_branch(
                ctx,
                state,
                rng,
                BranchRequest {
                    origin: whorl_pos,
                    dir: branch_dir,
                    length: len,
                    start_radius: lateral_r,
                    parent_radius: whorl_r.max(lateral_r / LEADER_RATIO),
                    level: branch_level,
                    droop: if columnar {
                        spec.gravity_droop * 0.15
                    } else {
                        spec.gravity_droop * (1.15 - 0.55 * tier_t)
                    },
                    phototropism: if columnar {
                        spec.phototropism.max(0.45)
                    } else {
                        spec.phototropism * 0.55
                    },
                    twist: spec.trunk_twist * 0.5,
                    cap_end: false,
                    weeping: false,
                },
            );
        }
    }

    // Leader apex anchor guarantees a clean crown tip.
    let apex_anchor = *points.last().unwrap_or(&Vec3::new(0.0, apex_y, 0.0));
    state.terminal_anchors.push(FoliageClusterAnchor {
        center: apex_anchor,
        radius: (spec.crown_radius_m * 0.24).clamp(0.28, 0.85),
    });
}

fn build_weeping_skeleton(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    flare_phase: f32,
    base_azimuth: f32,
) {
    let spec = ctx.spec;
    let trunk_top_y = spec.height_m * spec.branch_start_ratio.clamp(0.25, 0.72);
    let (trunk_top, trunk_dir, trunk_top_r) = emit_trunk(
        ctx,
        state,
        rng,
        trunk_top_y,
        spec.trunk_radius_m * 0.75,
        spec.trunk_twist,
        flare_phase,
    );

    let fork_count = 4_usize;
    let child_r = trunk_top_r / (fork_count as f32).sqrt();
    let base_pitch = spec.branch_angle_deg.clamp(30.0, 62.0).to_radians();
    let primary_len = spec.crown_radius_m.max(1.2) * 0.72;
    let weep_droop = spec.gravity_droop.max(0.70);

    for i in 0..fork_count {
        let az = base_azimuth
            + i as f32 * GOLDEN_ANGLE_RAD
            + rng.random_range(-AZIMUTH_JITTER_RAD..AZIMUTH_JITTER_RAD);
        let dir = branch_dir_from_parent(trunk_dir, az, base_pitch + rng.random_range(-0.10..0.10));
        let length = primary_len * rng.random_range(0.88..1.14);
        grow_recursive_branch(
            ctx,
            state,
            rng,
            BranchRequest {
                origin: trunk_top,
                dir,
                length,
                start_radius: child_r,
                parent_radius: trunk_top_r,
                level: 1,
                droop: weep_droop,
                phototropism: spec.phototropism * 0.35,
                twist: spec.trunk_twist * 0.6,
                cap_end: false,
                weeping: true,
            },
        );
    }
}

fn emit_trunk(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    top_y: f32,
    top_radius: f32,
    twist: f32,
    flare_phase: f32,
) -> (Vec3, Vec3, f32) {
    let spec = ctx.spec;
    let sink_y = -ROOT_SINK_RADIUS_RATIO * spec.trunk_radius_m;
    let steps = match ctx.lod {
        ProcLod::Lod0 => 7_usize,
        ProcLod::Lod1 => 4_usize,
    };
    let mut points = Vec::with_capacity(steps + 1);
    let mut radii = Vec::with_capacity(steps + 1);

    // Keep basal segment vertical so every ring-0 vertex remains strictly below y = 0.0.
    points.push(Vec3::new(0.0, sink_y, 0.0));
    radii.push(spec.trunk_radius_m);
    points.push(Vec3::new(
        0.0,
        (0.04 * spec.height_m).min(top_y * 0.25),
        0.0,
    ));
    radii.push(spec.trunk_radius_m * 0.94);

    let mut pos = points[1];
    let mut dir = Vec3::Y;
    let remain_h = (top_y - pos.y).max(0.15);
    let step_len = remain_h / (steps - 1) as f32;
    let sway = twist * 0.16;

    for s in 2..=steps {
        let t = (s - 1) as f32 / (steps - 1) as f32;
        let twist_jitter = Vec3::new(
            rng.random_range(-sway..sway),
            0.0,
            rng.random_range(-sway..sway),
        );
        dir = (dir + Vec3::Y * 0.20 + twist_jitter).normalize_or_zero();
        pos += dir * step_len;
        if s == steps {
            pos.y = top_y;
        }
        points.push(pos);
        radii.push(spec.trunk_radius_m * (1.0 - t) + top_radius * t);
    }

    push_flared_trunk_tube(
        ctx,
        state,
        &points,
        &radii,
        spec.body_color,
        spec.body_accent_color,
        spec.height_m,
        spec.root_flare,
        flare_phase,
        false,
    );

    let last = *points.last().unwrap_or(&Vec3::new(0.0, top_y, 0.0));
    let last_r = *radii.last().unwrap_or(&top_radius);
    (last, dir, last_r)
}

#[allow(clippy::too_many_arguments)]
fn push_flared_trunk_tube(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    points: &[Vec3],
    radii: &[f32],
    body_color: [f32; 4],
    accent_color: [f32; 4],
    height_m: f32,
    root_flare: f32,
    flare_phase: f32,
    cap_end: bool,
) {
    // Store upper trunk points as side-twig anchor sources when branch_levels is low.
    let start_idx = (points.len() / 2).max(1);
    for i in start_idx..points.len() {
        let t_dir = if i + 1 < points.len() {
            (points[i + 1] - points[i]).normalize_or_zero()
        } else {
            Vec3::Y
        };
        state.limb_points.push((points[i], t_dir, radii[i]));
    }

    let sides = ctx.trunk_sides;
    let ring_stride = sides + 1;
    let pre_verts = state
        .builder
        .finish_peek_vertex_count(ProceduralSurfaceKind::PrimaryBody);

    state.builder.push_parallel_transport_tube(
        ProceduralSurfaceKind::PrimaryBody,
        points,
        radii,
        sides,
        0.55,
        |t_along, angle| {
            bark_color(
                body_color,
                accent_color,
                t_along,
                angle,
                0.68 + 0.32 * t_along,
            )
        },
        |_t_along, pos| bark_wind_weight(pos.y, height_m),
        true,
        cap_end,
    );

    // Apply quadratic 5-lobe root flare below t = 0.15 directly to the trunk rings and start cap.
    let h_safe = height_m.max(0.2);
    state
        .builder
        .edit_surface_vertices(ProceduralSurfaceKind::PrimaryBody, |sub| {
            let n_pts = points.len();
            for (i, &center) in points.iter().enumerate() {
                let t = (center.y / h_safe).clamp(0.0, 1.0);
                if t >= ROOT_FLARE_HEIGHT_RATIO {
                    continue;
                }
                let flare_t = (1.0 - t / ROOT_FLARE_HEIGHT_RATIO).max(0.0);
                let flare_t2 = flare_t * flare_t;
                let ring_start = pre_verts + i * ring_stride;
                for s in 0..ring_stride {
                    let angle = if s == sides {
                        0.0
                    } else {
                        (s as f32 / sides as f32) * TAU
                    };
                    let flare = 1.0
                        + root_flare * (0.60 + 0.25 * (5.0 * angle + flare_phase).cos()) * flare_t2;
                    let idx = ring_start + s;
                    if let Some(pos_arr) = sub.positions.get_mut(idx) {
                        let p = Vec3::from_array(*pos_arr);
                        let flared = center + (p - center) * flare;
                        *pos_arr = [flared.x, flared.y, flared.z];
                        if let Some(w_arr) = sub.wind_weights.get_mut(idx) {
                            *w_arr = bark_wind_weight(flared.y, height_m);
                        }
                    }
                }
            }
            // Keep basal start cap perimeter welded to the flared ring 0.
            let ring0_start = pre_verts;
            let cap_perimeter_start = pre_verts + n_pts * ring_stride + 1;
            for s in 0..ring_stride {
                let src = ring0_start + s;
                let dst = cap_perimeter_start + s;
                if let (Some(&pos), Some(&w)) = (sub.positions.get(src), sub.wind_weights.get(src))
                {
                    if let Some(dst_pos) = sub.positions.get_mut(dst) {
                        *dst_pos = pos;
                    }
                    if let Some(dst_w) = sub.wind_weights.get_mut(dst) {
                        *dst_w = w;
                    }
                }
            }
        });
}

#[derive(Clone, Copy)]
struct BranchRequest {
    origin: Vec3,
    dir: Vec3,
    length: f32,
    start_radius: f32,
    parent_radius: f32,
    level: u8,
    droop: f32,
    phototropism: f32,
    twist: f32,
    cap_end: bool,
    weeping: bool,
}

fn grow_recursive_branch(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    req: BranchRequest,
) {
    let spec = ctx.spec;
    let steps = ctx.limb_steps.max(3);
    let sides = match (ctx.lod, req.level) {
        (ProcLod::Lod0, 1) => 6_usize,
        (ProcLod::Lod0, 2) => 5_usize,
        (ProcLod::Lod0, _) => 4_usize,
        (ProcLod::Lod1, 1) => 4_usize,
        (ProcLod::Lod1, _) => 3_usize,
    };

    let end_ratio = if req.level >= ctx.max_level {
        0.24
    } else {
        0.62
    };
    let r_end = (req.start_radius * end_ratio).max(0.012);
    let step_len = req.length.max(0.18) / steps as f32;
    let len_ratio = (req.length / spec.crown_radius_m.max(0.5)).clamp(0.25, 1.5);
    let step_weight = 1.0 / steps as f32;
    let jitter_amp = req.twist * 0.22;

    let mut points = Vec::with_capacity(steps + 2);
    let mut radii = Vec::with_capacity(steps + 2);

    // Embed child start 0.35 * r_parent inside parent axis with a 1.18 * r_child collar.
    let embed_start = req.origin - req.dir * (CHILD_EMBED_RADIUS_RATIO * req.parent_radius);
    points.push(embed_start);
    radii.push(req.start_radius * COLLAR_RADIUS_SCALE);

    let mut pos = req.origin;
    let mut dir = req.dir.normalize_or_zero();
    if dir.length_squared() < 1e-6 {
        dir = Vec3::Y;
    }
    points.push(pos);
    radii.push(req.start_radius * 1.08);

    for step in 1..=steps {
        let step_t = step as f32 / steps as f32;
        let twist_jitter = Vec3::new(
            rng.random_range(-jitter_amp..jitter_amp),
            rng.random_range(-jitter_amp * 0.5..jitter_amp * 0.5),
            rng.random_range(-jitter_amp..jitter_amp),
        );
        let droop_term = if req.weeping {
            req.droop * step_t * len_ratio * 1.15
        } else {
            req.droop * step_t * len_ratio * 0.55
        };
        dir = (dir + Vec3::Y * (req.phototropism * step_weight * 0.85)
            - Vec3::Y * (droop_term * step_weight)
            + twist_jitter)
            .normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            dir = Vec3::Y;
        }
        pos += dir * step_len;
        if req.weeping {
            pos.y = pos.y.max(0.35);
        }
        points.push(pos);
        let r = req.start_radius * (1.0 - step_t) + r_end * step_t;
        radii.push(r.max(0.01));

        if (0.45..=0.90).contains(&step_t) {
            state.limb_points.push((pos, dir, r));
        }
    }

    let base_ao = (0.76 + 0.08 * req.level as f32).min(0.96);
    state.builder.push_parallel_transport_tube(
        ProceduralSurfaceKind::PrimaryBody,
        &points,
        &radii,
        sides,
        0.75,
        |t_along, angle| {
            bark_color(
                spec.body_color,
                spec.body_accent_color,
                t_along,
                angle,
                base_ao + 0.10 * t_along,
            )
        },
        |_t_along, p| bark_wind_weight(p.y, spec.height_m),
        false,
        req.cap_end || req.level >= ctx.max_level,
    );

    let cluster_r_base = (spec.crown_radius_m * 0.28).clamp(0.30, 1.35);

    if req.level >= ctx.max_level {
        state.terminal_anchors.push(FoliageClusterAnchor {
            center: pos,
            radius: cluster_r_base * rng.random_range(0.82..1.18),
        });
        if points.len() >= 4 {
            let outer_idx = ((points.len() - 1) as f32 * 0.72).round() as usize;
            let outer_pt = points[outer_idx.min(points.len() - 1)];
            state.penultimate_anchors.push(FoliageClusterAnchor {
                center: outer_pt,
                radius: cluster_r_base * rng.random_range(0.76..1.04),
            });
        }
        return;
    }

    // Record outer 30% of penultimate limbs as secondary foliage anchor sites.
    if req.level + 1 == ctx.max_level && points.len() >= 4 {
        let idx75 = ((points.len() - 1) as f32 * 0.76).round() as usize;
        state.penultimate_anchors.push(FoliageClusterAnchor {
            center: points[idx75.min(points.len() - 1)],
            radius: cluster_r_base * rng.random_range(0.80..1.08),
        });
    }

    let fork_count = if req.level == 1 && ctx.max_level <= 2 {
        3_usize
    } else {
        2_usize
    };
    let child_r = if fork_count == 2 {
        r_end * EQUAL_FORK_RATIO
    } else {
        r_end / (fork_count as f32).sqrt()
    };
    let base_az = rng.random_range(0.0..TAU);
    let fork_angle = (spec.branch_angle_deg * 0.78)
        .clamp(18.0, 62.0)
        .to_radians();

    for i in 0..fork_count {
        let az = base_az
            + i as f32 * GOLDEN_ANGLE_RAD
            + rng.random_range(-AZIMUTH_JITTER_RAD..AZIMUTH_JITTER_RAD);
        let c_dir = branch_dir_from_parent(dir, az, fork_angle + rng.random_range(-0.12..0.12));
        let c_len = req.length * rng.random_range(0.66..0.82);
        grow_recursive_branch(
            ctx,
            state,
            rng,
            BranchRequest {
                origin: pos,
                dir: c_dir,
                length: c_len,
                start_radius: child_r.max(0.015),
                parent_radius: r_end,
                level: req.level + 1,
                droop: req.droop,
                phototropism: req.phototropism,
                twist: req.twist,
                cap_end: req.cap_end,
                weeping: req.weeping,
            },
        );
    }
}

fn top_up_with_side_twigs(
    ctx: &LimbContext<'_>,
    state: &mut SkeletonState,
    rng: &mut ChaCha8Rng,
    target_lod0: usize,
) {
    let existing = state.terminal_anchors.len() + state.penultimate_anchors.len();
    if existing >= target_lod0 || state.limb_points.is_empty() {
        return;
    }

    let needed = target_lod0 - existing;
    let source_len = state.limb_points.len();
    let cluster_r_base = (ctx.spec.crown_radius_m * 0.25).clamp(0.28, 1.15);
    let twig_len_base = (ctx.spec.crown_radius_m * 0.28).clamp(0.30, 1.25);

    for i in 0..needed {
        let src_idx = (i * 7 + rng.random_range(0..source_len)) % source_len;
        let (origin, parent_dir, parent_r) = state.limb_points[src_idx];
        let az =
            i as f32 * GOLDEN_ANGLE_RAD + rng.random_range(-AZIMUTH_JITTER_RAD..AZIMUTH_JITTER_RAD);
        let pitch = rng.random_range(0.45..1.15);
        let dir = branch_dir_from_parent(parent_dir, az, pitch);
        let len = twig_len_base * rng.random_range(0.75..1.25);
        let embed = origin - dir * (CHILD_EMBED_RADIUS_RATIO * parent_r);
        let mid = origin + dir * (len * 0.55);
        let tip = origin + dir * len;
        let r0 = (parent_r * 0.42).clamp(0.018, 0.09);
        let r1 = (r0 * 0.45).max(0.01);

        state.builder.push_parallel_transport_tube(
            ProceduralSurfaceKind::PrimaryBody,
            &[embed, origin, mid, tip],
            &[r0 * COLLAR_RADIUS_SCALE, r0, (r0 + r1) * 0.5, r1],
            4,
            0.8,
            |t_along, angle| {
                bark_color(
                    ctx.spec.body_color,
                    ctx.spec.body_accent_color,
                    t_along,
                    angle,
                    0.85 + 0.12 * t_along,
                )
            },
            |_t_along, p| bark_wind_weight(p.y, ctx.spec.height_m),
            false,
            true,
        );

        state.terminal_anchors.push(FoliageClusterAnchor {
            center: tip,
            radius: cluster_r_base * rng.random_range(0.84..1.16),
        });
    }
}

pub(crate) fn select_evenly_spaced(
    candidates: &[FoliageClusterAnchor],
    target: usize,
) -> Vec<FoliageClusterAnchor> {
    if candidates.len() <= target {
        return candidates.to_vec();
    }
    if target == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(target);
    let step = candidates.len() as f32 / target as f32;
    for i in 0..target {
        let idx = ((i as f32 * step).floor() as usize).min(candidates.len() - 1);
        out.push(candidates[idx]);
    }
    out
}

/// Emits pitched foliage cluster cards or sculpted icosphere blobs at `anchors`,
/// then overwrites every emitted vertex with exact spherical canopy normals,
/// dual cluster/crown AO baked into RGB and alpha, and canopy wind weights.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_foliage_clusters(
    builder: &mut MeshBuilder,
    anchors: &[FoliageClusterAnchor],
    pattern: LeafCardPattern,
    base_color: [f32; 4],
    tip_color: [f32; 4],
    total_height_m: f32,
    crown_radius_m: f32,
    lod: ProcLod,
    seed: u64,
) {
    if anchors.is_empty() {
        return;
    }

    let mut crown_sum = Vec3::ZERO;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for a in anchors {
        crown_sum += a.center;
        min_y = min_y.min(a.center.y - a.radius * 0.5);
        max_y = max_y.max(a.center.y + a.radius * 0.5);
    }
    let crown_center = crown_sum / anchors.len() as f32;
    let crown_span_y = (max_y - min_y).max(0.25);
    let mut crown_radius_eff = 0.25_f32;
    for a in anchors {
        crown_radius_eff = crown_radius_eff.max((a.center - crown_center).length() + a.radius);
    }
    let uv_rect = leaf_atlas_uv_rect(pattern);
    let h_safe = total_height_m.max(0.2);
    let cr_safe = crown_radius_m.max(0.2);

    for (idx, anchor) in anchors.iter().enumerate() {
        let cluster_seed = MeshBuilder::derive_variant_seed(seed, (idx % 256) as u8)
            ^ (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let v_start = builder.finish_peek_vertex_count(ProceduralSurfaceKind::Foliage);
        let base_wind = [0.5, 0.5];

        if pattern == LeafCardPattern::SculptedBlob {
            let subdiv = match lod {
                ProcLod::Lod0 => 1_u8,
                ProcLod::Lod1 => 0_u8,
            };
            builder.push_icosphere_blob(
                ProceduralSurfaceKind::Foliage,
                anchor.center,
                anchor.radius * 0.90,
                0.78,
                subdiv,
                0.22,
                cluster_seed,
                base_color,
                base_wind,
            );
        } else {
            builder.push_pitched_cluster_cards(
                ProceduralSurfaceKind::Foliage,
                anchor.center,
                anchor.radius,
                uv_rect,
                crown_center,
                base_color,
                tip_color,
                base_wind,
                lod,
                cluster_seed,
            );
        }

        builder.edit_surface_vertices(ProceduralSurfaceKind::Foliage, |sub| {
            let r_safe = anchor.radius.max(0.05);
            for i in v_start..sub.positions.len() {
                let pos = Vec3::from_array(sub.positions[i]);
                let local_vec = pos - anchor.center;
                let global_vec = pos - crown_center;

                // 100% spherical canopy normal blending local cluster dome and outer crown.
                let spherical = (0.70 * local_vec.normalize_or_zero()
                    + 0.30 * global_vec.normalize_or_zero()
                    + 0.15 * Vec3::Y)
                    .normalize_or_zero();
                let n = if spherical.length_squared() > 1e-6 {
                    spherical
                } else {
                    Vec3::Y
                };
                sub.normals[i] = [n.x, n.y, n.z];

                let local_r = (local_vec.length() / r_safe).clamp(0.0, 1.0);
                let global_r = (global_vec.length() / crown_radius_eff).clamp(0.0, 1.0);
                let height_t = ((pos.y - min_y) / crown_span_y).clamp(0.0, 1.0);

                let local_cluster_ao = 0.72 + 0.30 * local_r;
                let global_crown_ao = 0.52 + 0.42 * global_r + 0.12 * height_t;
                let ao = (local_cluster_ao * global_crown_ao).clamp(0.38, 1.05);

                let color_t = (0.55 * global_r + 0.45 * height_t).clamp(0.0, 1.0);
                let rgb = [
                    base_color[0] + (tip_color[0] - base_color[0]) * color_t,
                    base_color[1] + (tip_color[1] - base_color[1]) * color_t,
                    base_color[2] + (tip_color[2] - base_color[2]) * color_t,
                ];
                sub.colors[i] = [
                    (rgb[0] * ao).clamp(0.0, 1.0),
                    (rgb[1] * ao).clamp(0.0, 1.0),
                    (rgb[2] * ao).clamp(0.0, 1.0),
                    ao.clamp(0.38, 1.0),
                ];

                let pos_ht = (pos.y / h_safe).clamp(0.0, 1.0);
                let radial_t = (Vec3::new(pos.x, 0.0, pos.z).length() / cr_safe).clamp(0.0, 1.0);
                let tip_bend = (0.28 + 0.72 * pos_ht).clamp(0.12, 1.0);
                let flutter = (0.28 + 0.72 * (0.55 * local_r + 0.45 * radial_t)).clamp(0.22, 1.0);
                sub.wind_weights[i] = [tip_bend, flutter];
            }
        });
    }
}

fn branch_dir_from_parent(parent_dir: Vec3, azimuth: f32, pitch: f32) -> Vec3 {
    let axis = parent_dir.normalize_or_zero();
    let ref_vec = if axis.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = ref_vec.cross(axis).normalize_or_zero();
    let v = axis.cross(u).normalize_or_zero();
    let (sin_a, cos_a) = azimuth.sin_cos();
    let radial = u * cos_a + v * sin_a;
    let rot = Quat::from_axis_angle(radial.cross(axis).normalize_or_zero(), -pitch);
    let out = rot * axis;
    if out.length_squared() > 1e-6 {
        out.normalize()
    } else {
        axis
    }
}

fn sample_polyline(points: &[Vec3], radii: &[f32], t_norm: f32) -> (Vec3, f32) {
    if points.is_empty() {
        return (Vec3::ZERO, 0.05);
    }
    if points.len() == 1 {
        return (points[0], radii[0]);
    }
    let min_y = points[0].y;
    let max_y = points[points.len() - 1].y;
    let target_y = min_y + (max_y - min_y) * t_norm.clamp(0.0, 1.0);
    for i in 1..points.len() {
        let y0 = points[i - 1].y;
        let y1 = points[i].y;
        if target_y <= y1 || i == points.len() - 1 {
            let denom = (y1 - y0).max(1e-5);
            let f = ((target_y - y0) / denom).clamp(0.0, 1.0);
            let p = points[i - 1].lerp(points[i], f);
            let r = radii[i - 1] + (radii[i] - radii[i - 1]) * f;
            return (p, r);
        }
    }
    (points[points.len() - 1], radii[radii.len() - 1])
}

fn bark_color(primary: [f32; 4], accent: [f32; 4], t_along: f32, angle: f32, ao: f32) -> [f32; 4] {
    let furrow = 0.5 + 0.5 * (angle * 6.0 + t_along * 9.0).sin();
    let blend = furrow * 0.48;
    let ao_c = ao.clamp(0.45, 1.05);
    [
        ((primary[0] + (accent[0] - primary[0]) * blend) * ao_c).clamp(0.0, 1.0),
        ((primary[1] + (accent[1] - primary[1]) * blend) * ao_c).clamp(0.0, 1.0),
        ((primary[2] + (accent[2] - primary[2]) * blend) * ao_c).clamp(0.0, 1.0),
        1.0,
    ]
}

fn bark_wind_weight(pos_y: f32, height_m: f32) -> [f32; 2] {
    if pos_y <= 0.0 {
        return [0.0, 0.0];
    }
    let h_t = (pos_y / height_m.max(0.2)).clamp(0.0, 1.0);
    [h_t.powf(1.35) * 0.82, 0.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_tree_all_branching_styles_and_lods_invariants() {
        let cases = [
            (
                "spreading_broad",
                BranchingStyle::Spreading,
                LeafCardPattern::BroadCluster,
                3_u8,
                true,
            ),
            (
                "spreading_low_levels",
                BranchingStyle::Spreading,
                LeafCardPattern::BroadCluster,
                1_u8,
                true,
            ),
            (
                "tiered_conical",
                BranchingStyle::TieredConical,
                LeafCardPattern::NeedleSpray,
                3_u8,
                true,
            ),
            (
                "columnar",
                BranchingStyle::Columnar,
                LeafCardPattern::SerratedSprig,
                2_u8,
                true,
            ),
            (
                "weeping",
                BranchingStyle::Weeping,
                LeafCardPattern::HangingCurtain,
                3_u8,
                true,
            ),
            (
                "sculpted_blob",
                BranchingStyle::Spreading,
                LeafCardPattern::SculptedBlob,
                2_u8,
                true,
            ),
            (
                "bare_skeletal",
                BranchingStyle::BareSkeletal,
                LeafCardPattern::BroadCluster,
                3_u8,
                false,
            ),
        ];

        for (label, branching, leaf_pattern, branch_levels, expect_foliage) in cases {
            let spec = ProceduralTreeSpec {
                branching,
                leaf_pattern,
                branch_levels,
                seed: 42,
                ..ProceduralTreeSpec::default()
            };
            let lod0 = generate_tree(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_tree(&spec, 0, ProcLod::Lod1);

            assert!(!lod0.is_empty(), "{label}: Lod0 must not be empty");
            assert!(
                lod1.triangle_count() < lod0.triangle_count(),
                "{label}: Lod1 ({}) must have fewer triangles than Lod0 ({})",
                lod1.triangle_count(),
                lod0.triangle_count()
            );
            assert!(
                lod0.bounds_min[1] < -0.05 * spec.trunk_radius_m,
                "{label}: basal skirt must sink below ground, got {}",
                lod0.bounds_min[1]
            );

            let body = lod0
                .submeshes
                .iter()
                .find(|s| s.surface == ProceduralSurfaceKind::PrimaryBody)
                .unwrap_or_else(|| panic!("{label}: missing PrimaryBody submesh"));

            // Base ring radius (y <= 0.0) must exceed mid-trunk ring radius (root flare + taper).
            let trunk_sides = 10_usize;
            let stride = trunk_sides + 1;
            let base_ring_r = ring_avg_radius(&body.positions[0..stride]);
            let mid_ring_idx = 3 * stride;
            let mid_ring_r = ring_avg_radius(&body.positions[mid_ring_idx..mid_ring_idx + stride]);
            assert!(
                base_ring_r > mid_ring_r,
                "{label}: base radius ({base_ring_r}) must exceed mid radius ({mid_ring_r})"
            );

            let mut checked_base = 0_usize;
            for (pos, wind) in body.positions.iter().zip(&body.wind_weights) {
                if pos[1] <= 0.0 {
                    assert_eq!(
                        wind[0], 0.0,
                        "{label}: base vertex at y={} must have zero trunk bend weight",
                        pos[1]
                    );
                    checked_base += 1;
                }
            }
            assert!(
                checked_base > 0,
                "{label}: expected basal vertices at y <= 0.0"
            );

            let foliage = lod0
                .submeshes
                .iter()
                .find(|s| s.surface == ProceduralSurfaceKind::Foliage);
            if !expect_foliage {
                assert!(
                    foliage.is_none(),
                    "{label}: BareSkeletal must emit zero Foliage"
                );
                continue;
            }

            let foliage = foliage.unwrap_or_else(|| panic!("{label}: missing Foliage submesh"));
            let verts_per_cluster = if leaf_pattern == LeafCardPattern::SculptedBlob {
                42_usize
            } else {
                36_usize
            };
            let cluster_count = foliage.positions.len() / verts_per_cluster;
            assert!(
                cluster_count >= 15,
                "{label}: expected >= 15 foliage clusters, got {cluster_count}"
            );

            let mut crown_sum = Vec3::ZERO;
            for p in &foliage.positions {
                crown_sum += Vec3::from_array(*p);
            }
            let crown_center = crown_sum / foliage.positions.len() as f32;

            let mut dot_sum = 0.0_f32;
            let mut max_dist = 0.0_f32;
            for p in &foliage.positions {
                max_dist = max_dist.max((Vec3::from_array(*p) - crown_center).length());
            }
            let mut inner_luma = Vec::new();
            let mut outer_luma = Vec::new();

            for i in 0..foliage.positions.len() {
                let p = Vec3::from_array(foliage.positions[i]);
                let n = Vec3::from_array(foliage.normals[i]);
                let out_dir = (p - crown_center).normalize_or_zero();
                dot_sum += n.dot(out_dir);

                let rel = (p - crown_center).length() / max_dist.max(0.01);
                let luma = foliage.colors[i][0] + foliage.colors[i][1] + foliage.colors[i][2];
                if rel < 0.45 {
                    inner_luma.push(luma);
                } else if rel > 0.72 {
                    outer_luma.push(luma);
                }
                assert!(
                    foliage.wind_weights[i][1] > 0.0,
                    "{label}: foliage vertex must have positive flutter weight"
                );
            }
            let avg_dot = dot_sum / foliage.positions.len() as f32;
            assert!(
                avg_dot > 0.25,
                "{label}: expected outward spherical normals (avg dot > 0.25), got {avg_dot}"
            );

            if !inner_luma.is_empty() && !outer_luma.is_empty() {
                let inner_avg = inner_luma.iter().sum::<f32>() / inner_luma.len() as f32;
                let outer_avg = outer_luma.iter().sum::<f32>() / outer_luma.len() as f32;
                assert!(
                    inner_avg < outer_avg,
                    "{label}: interior AO ({inner_avg}) must be darker than exterior tips ({outer_avg})"
                );
            }
        }
    }

    fn ring_avg_radius(ring: &[[f32; 3]]) -> f32 {
        let mut center = Vec3::ZERO;
        for p in ring {
            center += Vec3::from_array(*p);
        }
        center /= ring.len() as f32;
        ring.iter()
            .map(|p| Vec3::from_array(*p).distance(center))
            .sum::<f32>()
            / ring.len() as f32
    }
}
