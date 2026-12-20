// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Split-grammar modular procedural building generator.
//!
//! Emits multi-surface rigid architecture with subterranean foundation skirts,
//! horizontal modular bays (`bay_width_m`), inter-story stringcourses and
//! setbacks/jetties, all [`BuildingMassing`], [`RoofStyle`], and
//! [`WallTrimStyle`] archetypes, continuous 3D-noise ruin collapse with fallen
//! rubble, recessed doorways and window glazing, and optional chimneys/vents.
//!
//! Vertex RGB stores baked per-bay variation (`+/-8%`) and crevice/eave/ledge
//! AO (`0.50..=1.0`). Every rigid submesh sets `base_color = [1.0; 4]` so
//! downstream weathering shaders tint cleanly without double-darkening.
//! Secondary vertex attribute `wind_weights` (`UV_1`) encodes
//! `[pos.y, bay_hash]` so subterranean skirts at `y < 0.0` receive full ground
//! weathering.

use crate::procgen::builder::{MeshBuilder, ProcLod, ProcObjectMesh, ProcSubMesh, value_noise_3d};
use acrux_domain::procedural::{
    BuildingMassing, ProceduralBuildingSpec, ProceduralSurfaceKind, RoofStyle, WallTrimStyle,
};
use bevy_math::{Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

const RUIN_NOISE_SALT: u64 = 0x517C_C1B7_2722_0A95;
const RUIN_HEIGHT_SALT: u64 = 0xD1B5_4A32_D192_ED03;
const RUBBLE_SALT: u64 = 0x94D0_49BB_1331_11EB;
const BAY_HASH_SALT: u64 = 0xBF58_476D_1CE4_E5B9;

const AO_MIN: f32 = 0.50;
const AO_CREVICE: f32 = 0.58;
const AO_UNDER_OVERHANG: f32 = 0.64;
const AO_GROUND_SPLASH: f32 = 0.76;
const AO_MID: f32 = 0.94;
const AO_TOP: f32 = 1.00;

/// Wing placement and split-grammar parameters for a single rectangular volume.
#[derive(Debug, Clone, Copy)]
struct WingParams {
    wing_id: u32,
    center_x: f32,
    center_z: f32,
    width: f32,
    depth: f32,
    wall_height_m: f32,
    roof_height_m: f32,
    roof_style: RoofStyle,
    ridge_along_x: bool,
    allow_door: bool,
    allow_chimney: bool,
    allow_windows: bool,
    taper_top: f32,
    gallery_collar: bool,
    stepped_plinth: bool,
    porch_allowed: bool,
}

/// Face-local coordinate frame where `right x Vec3::Y == outward`.
#[derive(Debug, Clone, Copy)]
struct FaceFrame {
    face_id: u32,
    outward: Vec3,
    right: Vec3,
    span_bot: f32,
    span_top: f32,
    dist_bot: f32,
    dist_top: f32,
}

impl FaceFrame {
    fn pos(self, cx: f32, cz: f32, u: f32, y: f32, d: f32) -> Vec3 {
        Vec3::new(cx, y, cz) + self.right * u + self.outward * d
    }

    fn dist_at(self, t: f32) -> f32 {
        lerp(self.dist_bot, self.dist_top, t)
    }

    fn span_at(self, t: f32) -> f32 {
        lerp(self.span_bot, self.span_top, t)
    }
}

/// Vertical story extents and ruin survival plan for one rectangular wing.
struct WingPlan {
    stories: usize,
    story_h: f32,
    face_bay_counts: [usize; 4],
    /// `[face][story][bay]` wall height fraction (`0.0` omitted, `0.25..=0.85` fractured, `1.0` intact).
    bay_height_ratio: [Vec<Vec<f32>>; 4],
    /// `[face][bay]` ground-to-top wall continuity for anchoring roofs/collars.
    top_bay_intact: [Vec<bool>; 4],
}

/// Footprints that may receive fallen interior rubble blocks.
#[derive(Debug, Clone, Copy)]
struct RubbleZone {
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
}

/// Generates a deterministic split-grammar procedural building mesh for `spec`,
/// variant index `variant_index`, and detail tier `lod`.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::ProceduralBuildingSpec;
/// use acrux_terrain::procgen::{generate_building, ProcLod};
///
/// let spec = ProceduralBuildingSpec::default();
/// let mesh = generate_building(&spec, 0, ProcLod::Lod0);
/// assert!(mesh.bounds_min[1] <= -spec.foundation_skirt_m + 1e-4);
/// assert!(mesh.triangle_count() > 0);
/// ```
#[must_use]
pub fn generate_building(
    spec: &ProceduralBuildingSpec,
    variant_index: u8,
    lod: ProcLod,
) -> ProcObjectMesh {
    let seed = MeshBuilder::derive_variant_seed(spec.seed, variant_index);
    let fp_x = spec.footprint_m[0].max(0.5);
    let fp_z = spec.footprint_m[1].max(0.5);
    let foundation_top = spec.foundation_height_m.max(0.0);

    let mut builder = MeshBuilder::new();
    configure_materials(&mut builder, spec);

    let mut rubble_zones: Vec<RubbleZone> = Vec::new();
    let is_single_pillar = spec.massing == BuildingMassing::Colonnade
        && fp_x <= 1.5
        && fp_z <= 1.5
        && spec.roof_style == RoofStyle::Open;

    match spec.massing {
        BuildingMassing::Rectilinear => {
            let wing = WingParams {
                wing_id: 0,
                center_x: 0.0,
                center_z: 0.0,
                width: fp_x,
                depth: fp_z,
                wall_height_m: spec.wall_height_m.max(0.4),
                roof_height_m: spec.roof_height_m.max(0.0),
                roof_style: spec.roof_style,
                ridge_along_x: fp_x >= fp_z,
                allow_door: spec.has_door,
                allow_chimney: spec.has_chimney_or_vent,
                allow_windows: true,
                taper_top: 1.0,
                gallery_collar: false,
                stepped_plinth: false,
                porch_allowed: true,
            };
            rubble_zones.push(wing_rubble_zone(wing));
            emit_wing(&mut builder, spec, wing, seed, lod);
        }
        BuildingMassing::LShape => {
            let roof_step = 0.15_f32.max(0.15 * spec.roof_height_m.max(0.0));
            let primary_wall_h = spec.wall_height_m.max(0.4);
            let primary_roof_h = spec.roof_height_m.max(0.0);
            let primary_eave = foundation_top + primary_wall_h;
            let primary_ridge = primary_eave + primary_roof_h;

            let ell_wall_drop = roof_step.min((primary_wall_h - 0.20).max(0.0));
            let ell_wall_h = (primary_wall_h - ell_wall_drop).max(0.20);
            let ell_eave = foundation_top + ell_wall_h;
            let ell_roof_h = (primary_ridge - roof_step - ell_eave).max(0.0);

            let primary = WingParams {
                wing_id: 0,
                center_x: -fp_x * 0.21,
                center_z: 0.0,
                width: fp_x * 0.58,
                depth: fp_z,
                wall_height_m: primary_wall_h,
                roof_height_m: primary_roof_h,
                roof_style: spec.roof_style,
                ridge_along_x: false,
                allow_door: spec.has_door,
                allow_chimney: spec.has_chimney_or_vent,
                allow_windows: true,
                taper_top: 1.0,
                gallery_collar: false,
                stepped_plinth: false,
                porch_allowed: true,
            };
            let ell_roof_style = match spec.roof_style {
                RoofStyle::FalseFront => RoofStyle::Gabled,
                RoofStyle::Dome => RoofStyle::FlatParapet,
                other => other,
            };
            let ell = WingParams {
                wing_id: 1,
                center_x: fp_x * 0.27,
                center_z: -fp_z * 0.20,
                width: fp_x * 0.46,
                depth: fp_z * 0.52,
                wall_height_m: ell_wall_h,
                roof_height_m: ell_roof_h,
                roof_style: ell_roof_style,
                ridge_along_x: true,
                allow_door: false,
                allow_chimney: false,
                allow_windows: true,
                taper_top: 1.0,
                gallery_collar: false,
                stepped_plinth: false,
                porch_allowed: false,
            };
            rubble_zones.push(wing_rubble_zone(primary));
            rubble_zones.push(wing_rubble_zone(ell));
            emit_wing(&mut builder, spec, primary, seed, lod);
            emit_wing(&mut builder, spec, ell, seed, lod);
        }
        BuildingMassing::Tower => {
            let tower = WingParams {
                wing_id: 0,
                center_x: 0.0,
                center_z: 0.0,
                width: fp_x,
                depth: fp_z,
                wall_height_m: spec.wall_height_m.max(0.4),
                roof_height_m: spec.roof_height_m.max(0.0),
                roof_style: spec.roof_style,
                ridge_along_x: fp_x >= fp_z,
                allow_door: spec.has_door,
                allow_chimney: spec.has_chimney_or_vent,
                allow_windows: true,
                taper_top: 0.84,
                gallery_collar: true,
                stepped_plinth: true,
                porch_allowed: false,
            };
            rubble_zones.push(wing_rubble_zone(tower));
            emit_wing(&mut builder, spec, tower, seed, lod);
        }
        BuildingMassing::Compound => {
            let hall = WingParams {
                wing_id: 0,
                center_x: 0.0,
                center_z: 0.0,
                width: fp_x * 0.68,
                depth: fp_z * 0.68,
                wall_height_m: spec.wall_height_m.max(0.4),
                roof_height_m: spec.roof_height_m.max(0.0),
                roof_style: spec.roof_style,
                ridge_along_x: fp_x >= fp_z,
                allow_door: spec.has_door,
                allow_chimney: spec.has_chimney_or_vent,
                allow_windows: true,
                taper_top: 1.0,
                gallery_collar: false,
                stepped_plinth: false,
                porch_allowed: true,
            };
            rubble_zones.push(wing_rubble_zone(hall));
            emit_wing(&mut builder, spec, hall, seed, lod);

            let bw = (fp_x * 0.34).max(0.5);
            let bd = (fp_z * 0.34).max(0.5);
            let bx = fp_x * 0.5 - bw * 0.5;
            let bz = fp_z * 0.5 - bd * 0.5;
            let bastion_roof = match spec.roof_style {
                RoofStyle::Dome | RoofStyle::FalseFront => RoofStyle::FlatParapet,
                other => other,
            };
            let bastion_wall_h = spec.wall_height_m.max(0.4) * 1.18;
            let bastion_roof_h = spec.roof_height_m.max(0.0) * 0.78;
            let corners = [(-bx, -bz), (bx, -bz), (bx, bz), (-bx, bz)];
            for (idx, (cx, cz)) in corners.into_iter().enumerate() {
                let bastion = WingParams {
                    wing_id: 1 + idx as u32,
                    center_x: cx,
                    center_z: cz,
                    width: bw,
                    depth: bd,
                    wall_height_m: bastion_wall_h,
                    roof_height_m: bastion_roof_h,
                    roof_style: bastion_roof,
                    ridge_along_x: bw >= bd,
                    allow_door: false,
                    allow_chimney: false,
                    allow_windows: true,
                    taper_top: 1.0,
                    gallery_collar: false,
                    stepped_plinth: false,
                    porch_allowed: false,
                };
                rubble_zones.push(wing_rubble_zone(bastion));
                emit_wing(&mut builder, spec, bastion, seed, lod);
            }
        }
        BuildingMassing::Colonnade => {
            if is_single_pillar {
                rubble_zones.push(RubbleZone {
                    center_x: 0.0,
                    center_z: 0.0,
                    half_x: fp_x * 0.42,
                    half_z: fp_z * 0.42,
                });
                emit_single_pillar(&mut builder, spec, [fp_x, fp_z], seed, lod);
            } else {
                rubble_zones.push(RubbleZone {
                    center_x: 0.0,
                    center_z: 0.0,
                    half_x: fp_x * 0.36,
                    half_z: fp_z * 0.36,
                });
                emit_colonnade_pavilion(&mut builder, spec, [fp_x, fp_z], seed, lod);
            }
        }
    }

    if spec.ruin_factor > 0.0 && !rubble_zones.is_empty() {
        emit_interior_rubble(&mut builder, spec, &rubble_zones, seed);
    }

    let mut mesh = builder.finish();
    bake_exact_height_wind_x(&mut mesh);
    mesh
}

fn configure_materials(builder: &mut MeshBuilder, spec: &ProceduralBuildingSpec) {
    let wall_rough = spec.wall_roughness.clamp(0.04, 1.0);
    let wall_metal = spec.wall_metallic.clamp(0.0, 1.0);
    let roof_rough = spec.roof_roughness.clamp(0.04, 1.0);
    let roof_metal = spec.roof_metallic.clamp(0.0, 1.0);
    let glazing_emissive = if spec.window_glow {
        spec.window_emissive
    } else {
        [0.0; 4]
    };

    builder.set_surface_material(
        ProceduralSurfaceKind::StructuralWall,
        [1.0; 4],
        wall_rough,
        wall_metal,
        [0.0; 4],
    );
    builder.set_surface_material(
        ProceduralSurfaceKind::Trim,
        [1.0; 4],
        wall_rough,
        wall_metal,
        [0.0; 4],
    );
    builder.set_surface_material(
        ProceduralSurfaceKind::Foundation,
        [1.0; 4],
        wall_rough,
        0.0,
        [0.0; 4],
    );
    builder.set_surface_material(
        ProceduralSurfaceKind::Roof,
        [1.0; 4],
        roof_rough,
        roof_metal,
        [0.0; 4],
    );
    builder.set_surface_material(ProceduralSurfaceKind::Metal, [1.0; 4], 0.35, 0.85, [0.0; 4]);
    builder.set_surface_material(
        ProceduralSurfaceKind::Glazing,
        [1.0; 4],
        0.12,
        0.15,
        glazing_emissive,
    );
}

fn wing_rubble_zone(wing: WingParams) -> RubbleZone {
    RubbleZone {
        center_x: wing.center_x,
        center_z: wing.center_z,
        half_x: (wing.width * 0.36).max(0.18),
        half_z: (wing.depth * 0.36).max(0.18),
    }
}

fn bay_count_for_span(span: f32, bay_width_m: f32) -> usize {
    ((span / bay_width_m.max(0.5)).round() as usize).max(1)
}

fn emit_plinth(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    center: [f32; 2],
    size: [f32; 2],
    stepped: bool,
    seed: u64,
    wing_id: u32,
) {
    let [cx, cz] = center;
    let [width, depth] = size;
    let skirt_bot = -spec.foundation_skirt_m.max(0.0);
    let top_y = spec.foundation_height_m.max(0.0);
    if top_y - skirt_bot < 0.001 {
        return;
    }

    let hash = bay_hash_01(seed, wing_id, 99, 0, 0);
    let pad = if width <= 1.5 && depth <= 1.5 {
        0.06
    } else {
        0.08
    };
    let plinth_col_bot = shade_color(spec.foundation_color, hash, AO_CREVICE);
    let plinth_col_top = shade_color(spec.foundation_color, hash, AO_MID);

    if stepped && top_y > 0.16 {
        let lower_top = top_y * 0.62;
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(cx, skirt_bot, cz),
            Vec3::new(
                width * 0.5 + pad + 0.10,
                lower_top,
                depth * 0.5 + pad + 0.10,
            ),
            plinth_col_bot,
            plinth_col_top,
            hash,
            true,
        );
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(cx, lower_top, cz),
            Vec3::new(width * 0.5 + pad, top_y, depth * 0.5 + pad),
            shade_color(spec.foundation_color, hash, AO_GROUND_SPLASH),
            shade_color(spec.foundation_color, hash, AO_TOP),
            hash,
            true,
        );
    } else {
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(cx, skirt_bot, cz),
            Vec3::new(width * 0.5 + pad, top_y, depth * 0.5 + pad),
            plinth_col_bot,
            plinth_col_top,
            hash,
            true,
        );
    }
}

fn story_extents(
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    s: usize,
    stories: usize,
) -> (f32, f32, f32, f32) {
    let t_bot = s as f32 / stories as f32;
    let t_top = (s + 1) as f32 / stories as f32;
    let taper_bot = lerp(1.0, wing.taper_top, t_bot);
    let taper_top = lerp(1.0, wing.taper_top, t_top);

    let step_delta = if stories >= 2 && s >= 1 {
        match spec.wall_trim {
            WallTrimStyle::TimberFrame => 0.12,
            WallTrimStyle::CornerQuoins | WallTrimStyle::RibbedPanels => -0.15,
            WallTrimStyle::None | WallTrimStyle::HorizontalSiding => 0.0,
        }
    } else {
        0.0
    };

    let hw_bot = (wing.width * 0.5 * taper_bot + step_delta).max(0.20);
    let hd_bot = (wing.depth * 0.5 * taper_bot + step_delta).max(0.20);
    let hw_top = (wing.width * 0.5 * taper_top + step_delta).max(0.20);
    let hd_top = (wing.depth * 0.5 * taper_top + step_delta).max(0.20);
    (hw_bot, hd_bot, hw_top, hd_top)
}

fn face_frame(face_id: u32, hw_bot: f32, hd_bot: f32, hw_top: f32, hd_top: f32) -> FaceFrame {
    match face_id {
        0 => FaceFrame {
            face_id,
            outward: Vec3::Z,
            right: Vec3::X,
            span_bot: hw_bot * 2.0,
            span_top: hw_top * 2.0,
            dist_bot: hd_bot,
            dist_top: hd_top,
        },
        1 => FaceFrame {
            face_id,
            outward: Vec3::X,
            right: -Vec3::Z,
            span_bot: hd_bot * 2.0,
            span_top: hd_top * 2.0,
            dist_bot: hw_bot,
            dist_top: hw_top,
        },
        2 => FaceFrame {
            face_id,
            outward: -Vec3::Z,
            right: -Vec3::X,
            span_bot: hw_bot * 2.0,
            span_top: hw_top * 2.0,
            dist_bot: hd_bot,
            dist_top: hd_top,
        },
        _ => FaceFrame {
            face_id: 3,
            outward: -Vec3::X,
            right: Vec3::Z,
            span_bot: hd_bot * 2.0,
            span_top: hd_top * 2.0,
            dist_bot: hw_bot,
            dist_top: hw_top,
        },
    }
}

fn build_wing_plan(
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    foundation_top: f32,
    seed: u64,
) -> WingPlan {
    let stories = spec.stories.max(1) as usize;
    let story_h = wing.wall_height_m / stories as f32;
    let bays_x = bay_count_for_span(wing.width, spec.bay_width_m);
    let bays_z = bay_count_for_span(wing.depth, spec.bay_width_m);
    let face_bay_counts = [bays_x, bays_z, bays_x, bays_z];

    let mut bay_height_ratio: [Vec<Vec<f32>>; 4] = [
        vec![vec![1.0; bays_x]; stories],
        vec![vec![1.0; bays_z]; stories],
        vec![vec![1.0; bays_x]; stories],
        vec![vec![1.0; bays_z]; stories],
    ];
    let mut top_bay_intact: [Vec<bool>; 4] = [
        vec![true; bays_x],
        vec![true; bays_z],
        vec![true; bays_x],
        vec![true; bays_z],
    ];

    if spec.ruin_factor > 0.0 {
        let ruin = spec.ruin_factor.clamp(0.0, 1.0);
        for face_id in 0..4_usize {
            let count = face_bay_counts[face_id];
            let door_bay = count / 2;
            for b in 0..count {
                let mut lower_collapsed = false;
                for (s, story_ratios) in bay_height_ratio[face_id]
                    .iter_mut()
                    .enumerate()
                    .take(stories)
                {
                    if lower_collapsed {
                        story_ratios[b] = 0.0;
                        top_bay_intact[face_id][b] = false;
                        continue;
                    }
                    let (hw_bot, hd_bot, hw_top, hd_top) = story_extents(spec, wing, s, stories);
                    let frame = face_frame(face_id as u32, hw_bot, hd_bot, hw_top, hd_top);
                    let u_norm = (b as f32 + 0.5) / count as f32 - 0.5;
                    let mid_y = foundation_top + (s as f32 + 0.5) * story_h;
                    let bay_center = frame.pos(
                        wing.center_x,
                        wing.center_z,
                        u_norm * frame.span_at(0.5),
                        mid_y,
                        frame.dist_at(0.5),
                    );
                    let is_door_bay = wing.allow_door && face_id == 0 && s == 0 && b == door_bay;
                    let noise = value_noise_3d(
                        bay_center * 0.55
                            + Vec3::new(wing.wing_id as f32 * 3.7, s as f32 * 1.9, b as f32 * 1.3),
                        seed ^ RUIN_NOISE_SALT,
                    );
                    let threshold = if is_door_bay && ruin < 0.85 {
                        ruin * 0.55
                    } else {
                        ruin
                    };
                    if noise < threshold {
                        let frac_noise = value_noise_3d(
                            bay_center * 1.13 + Vec3::new(7.1, 2.3, 4.9),
                            seed ^ RUIN_HEIGHT_SALT,
                        );
                        story_ratios[b] = 0.25 + 0.60 * frac_noise;
                        lower_collapsed = true;
                        top_bay_intact[face_id][b] = false;
                    }
                }
            }
        }
    }

    WingPlan {
        stories,
        story_h,
        face_bay_counts,
        bay_height_ratio,
        top_bay_intact,
    }
}

fn emit_wing(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    seed: u64,
    lod: ProcLod,
) {
    let foundation_top = spec.foundation_height_m.max(0.0);
    emit_plinth(
        builder,
        spec,
        [wing.center_x, wing.center_z],
        [wing.width, wing.depth],
        wing.stepped_plinth,
        seed,
        wing.wing_id,
    );

    let plan = build_wing_plan(spec, wing, foundation_top, seed);
    let wall_thick = (wing.width.min(wing.depth) * 0.08).clamp(0.14, 0.34);

    // Track which bays receive window rows across stories.
    let window_story_rows =
        distribute_window_rows(spec.window_rows as usize, plan.stories, wing.allow_door);

    for (s, &story_win_rows) in window_story_rows.iter().enumerate().take(plan.stories) {
        let y0 = foundation_top + s as f32 * plan.story_h;
        let y1 = y0 + plan.story_h;
        let (hw_bot, hd_bot, hw_top, hd_top) = story_extents(spec, wing, s, plan.stories);
        let is_top_story = s + 1 == plan.stories;

        // Emit inter-story stringcourse ledge or jetty soffit between stories.
        if s >= 1 {
            emit_inter_story_ledge(builder, spec, wing, y0, hw_bot, hd_bot, &plan, s, seed, lod);
        }

        // Emit corner posts/quoins/pilasters along the 4 vertical edges.
        emit_story_corners(
            builder, spec, wing, s, y0, y1, hw_bot, hd_bot, hw_top, hd_top, &plan, seed, lod,
        );

        let rows_this_story = if wing.allow_windows {
            story_win_rows
        } else {
            0
        };

        for face_id in 0..4_usize {
            let frame = face_frame(face_id as u32, hw_bot, hd_bot, hw_top, hd_top);
            let bay_count = plan.face_bay_counts[face_id];
            let door_bay = bay_count / 2;
            let has_door_here = wing.allow_door && face_id == 0 && s == 0;
            let win_plan = distribute_window_cols(spec.window_cols as usize, bay_count);

            for (b, &win_cols_in_bay) in win_plan.iter().enumerate().take(bay_count) {
                let h_ratio = plan.bay_height_ratio[face_id][s][b];
                if h_ratio <= 0.0 {
                    continue;
                }
                let collapsed = h_ratio < 0.999;
                let hash = bay_hash_01(seed, wing.wing_id, face_id as u32, s as u32, b as u32);
                let bay_top_ao = if is_top_story && !collapsed {
                    AO_UNDER_OVERHANG
                } else if !collapsed {
                    AO_GROUND_SPLASH + 0.14
                } else {
                    AO_MID
                };
                let bay_bot_ao = if s == 0 {
                    AO_GROUND_SPLASH
                } else {
                    AO_UNDER_OVERHANG + 0.08
                };

                let u0_frac = b as f32 / bay_count as f32 - 0.5;
                let u1_frac = (b + 1) as f32 / bay_count as f32 - 0.5;

                if collapsed {
                    emit_fractured_wall_bay(
                        builder, spec, wing, frame, u0_frac, u1_frac, y0, y1, h_ratio, wall_thick,
                        bay_bot_ao, hash, seed, s, b,
                    );
                } else {
                    let bot_col = shade_color(spec.wall_color, hash, bay_bot_ao);
                    let top_col = shade_color(spec.wall_color, hash, bay_top_ao);
                    push_face_slab(
                        builder,
                        ProceduralSurfaceKind::StructuralWall,
                        wing.center_x,
                        wing.center_z,
                        frame,
                        u0_frac,
                        u1_frac,
                        0.0,
                        1.0,
                        y0,
                        y1,
                        -wall_thick,
                        0.0,
                        bot_col,
                        top_col,
                        hash,
                    );

                    // Emit facade trim detailing on intact bays.
                    emit_bay_trim(
                        builder, spec, wing, frame, u0_frac, u1_frac, y0, y1, hash, lod,
                    );

                    // Emit recessed doorway or windows on intact bays only.
                    if has_door_here && b == door_bay {
                        emit_door_opening(
                            builder,
                            spec,
                            wing,
                            frame,
                            u0_frac,
                            u1_frac,
                            y0,
                            y1,
                            foundation_top,
                            hash,
                        );
                    } else if rows_this_story > 0 && win_cols_in_bay > 0 {
                        emit_bay_windows(
                            builder,
                            spec,
                            wing,
                            frame,
                            u0_frac,
                            u1_frac,
                            y0,
                            y1,
                            rows_this_story,
                            win_cols_in_bay,
                            hash,
                            lod,
                        );
                    }
                }
            }
        }
    }

    // Determine top eave footprint.
    let (_, _, mut roof_hw, mut roof_hd) =
        story_extents(spec, wing, plan.stories - 1, plan.stories);
    let eave_y = foundation_top + wing.wall_height_m;
    let mut roof_base_y = eave_y;

    if wing.gallery_collar {
        let collar_h = (wing.wall_height_m * 0.08).clamp(0.28, 0.65);
        let collar_out = (wing.width.min(wing.depth) * 0.10).clamp(0.24, 0.42);
        let hash = bay_hash_01(seed, wing.wing_id, 55, plan.stories as u32, 0);
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(
                wing.center_x - roof_hw - collar_out,
                eave_y - collar_h * 0.45,
                wing.center_z - roof_hd - collar_out,
            ),
            Vec3::new(
                wing.center_x + roof_hw + collar_out,
                eave_y + collar_h * 0.55,
                wing.center_z + roof_hd + collar_out,
            ),
            shade_color(spec.foundation_color, hash, AO_UNDER_OVERHANG),
            shade_color(spec.foundation_color, hash, AO_TOP),
            hash,
            true,
        );
        if lod == ProcLod::Lod0 {
            emit_gallery_corbels(
                builder,
                spec,
                wing,
                eave_y - collar_h * 0.45,
                roof_hw,
                roof_hd,
                collar_out,
                hash,
            );
        }
        roof_hw += collar_out;
        roof_hd += collar_out;
        roof_base_y = eave_y + collar_h * 0.55;
    }

    // Emit flat interior floor slab so heavily ruined roofs never reveal hollow bottomless voids.
    if spec.ruin_factor > 0.0 {
        let hash = bay_hash_01(seed, wing.wing_id, 77, 0, 0);
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(
                wing.center_x - wing.width * 0.48,
                foundation_top - 0.08,
                wing.center_z - wing.depth * 0.48,
            ),
            Vec3::new(
                wing.center_x + wing.width * 0.48,
                foundation_top + 0.02,
                wing.center_z + wing.depth * 0.48,
            ),
            shade_color(spec.foundation_color, hash, AO_CREVICE),
            shade_color(spec.foundation_color, hash, AO_GROUND_SPLASH),
            hash,
            true,
        );
    }

    emit_roof(
        builder,
        spec,
        wing,
        roof_base_y,
        roof_hw,
        roof_hd,
        wall_thick,
        &plan,
        seed,
        lod,
    );

    if wing.allow_chimney && spec.has_chimney_or_vent {
        emit_chimney_or_vent(
            builder,
            spec,
            wing,
            roof_base_y,
            roof_hw,
            roof_hd,
            seed,
            lod,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_fractured_wall_bay(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    frame: FaceFrame,
    u0_frac: f32,
    u1_frac: f32,
    y0: f32,
    y1: f32,
    h_ratio: f32,
    wall_thick: f32,
    bay_bot_ao: f32,
    hash: f32,
    seed: u64,
    story: usize,
    bay: usize,
) {
    let sub_cols = 3_usize;
    let span_frac = u1_frac - u0_frac;
    let story_h = y1 - y0;
    for c in 0..sub_cols {
        let su0 = u0_frac + span_frac * (c as f32 / sub_cols as f32);
        let su1 = u0_frac + span_frac * ((c + 1) as f32 / sub_cols as f32);
        let jitter = value_noise_3d(
            Vec3::new(
                wing.wing_id as f32 * 2.1 + frame.face_id as f32 * 1.7,
                story as f32 * 3.1 + c as f32 * 1.4,
                bay as f32 * 2.7,
            ),
            seed ^ RUIN_HEIGHT_SALT,
        );
        let sub_ratio = (h_ratio + (jitter - 0.5) * 0.28).clamp(0.25, 0.85);
        let sub_y1 = y0 + story_h * sub_ratio;
        let t_top = sub_ratio;
        let bot_col = shade_color(spec.wall_color, hash, bay_bot_ao);
        let top_col = shade_color(spec.wall_color, hash, (AO_MID * 0.90).max(AO_MIN));
        push_face_slab(
            builder,
            ProceduralSurfaceKind::StructuralWall,
            wing.center_x,
            wing.center_z,
            frame,
            su0,
            su1,
            0.0,
            t_top,
            y0,
            sub_y1,
            -wall_thick,
            0.0,
            bot_col,
            top_col,
            hash,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_inter_story_ledge(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    y0: f32,
    hw_bot: f32,
    hd_bot: f32,
    plan: &WingPlan,
    story: usize,
    seed: u64,
    lod: ProcLod,
) {
    let ledge_h = match spec.wall_trim {
        WallTrimStyle::TimberFrame => 0.14,
        WallTrimStyle::CornerQuoins => 0.13,
        WallTrimStyle::RibbedPanels => 0.11,
        WallTrimStyle::HorizontalSiding => 0.08,
        WallTrimStyle::None => return,
    };
    let out_ext = match lod {
        ProcLod::Lod0 => 0.09,
        ProcLod::Lod1 => 0.05,
    };
    let surf = if spec.wall_trim == WallTrimStyle::CornerQuoins {
        ProceduralSurfaceKind::Foundation
    } else {
        ProceduralSurfaceKind::Trim
    };
    let base_col = if surf == ProceduralSurfaceKind::Foundation {
        spec.foundation_color
    } else {
        spec.trim_color
    };

    for face_id in 0..4_usize {
        let frame = face_frame(face_id as u32, hw_bot, hd_bot, hw_bot, hd_bot);
        let bay_count = plan.face_bay_counts[face_id];
        for b in 0..bay_count {
            // Skip ledges under missing upper bays when ruined.
            if plan.bay_height_ratio[face_id][story][b] <= 0.0
                && plan.bay_height_ratio[face_id][story - 1][b] < 0.999
            {
                continue;
            }
            let hash = bay_hash_01(
                seed,
                wing.wing_id,
                face_id as u32,
                story as u32 + 40,
                b as u32,
            );
            let u0 = b as f32 / bay_count as f32 - 0.5;
            let u1 = (b + 1) as f32 / bay_count as f32 - 0.5;
            push_face_slab(
                builder,
                surf,
                wing.center_x,
                wing.center_z,
                frame,
                u0,
                u1,
                0.0,
                0.0,
                y0 - ledge_h * 0.5,
                y0 + ledge_h * 0.5,
                -0.18,
                out_ext,
                shade_color(base_col, hash, AO_UNDER_OVERHANG),
                shade_color(base_col, hash, AO_MID),
                hash,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_story_corners(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    story: usize,
    y0: f32,
    y1: f32,
    hw_bot: f32,
    hd_bot: f32,
    hw_top: f32,
    hd_top: f32,
    plan: &WingPlan,
    seed: u64,
    lod: ProcLod,
) {
    if spec.wall_trim == WallTrimStyle::None {
        return;
    }
    if spec.wall_trim == WallTrimStyle::HorizontalSiding && lod == ProcLod::Lod1 {
        return;
    }

    let corners = [(-1.0_f32, -1.0_f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for (ci, (sx, sz)) in corners.into_iter().enumerate() {
        // Check adjacent corner bays to avoid floating corner trim on collapsed corners.
        let adj_face_a = match ci {
            0 => (2_usize, plan.face_bay_counts[2].saturating_sub(1)),
            1 => (2_usize, 0_usize),
            2 => (0_usize, plan.face_bay_counts[0].saturating_sub(1)),
            _ => (0_usize, 0_usize),
        };
        let adj_ratio = plan.bay_height_ratio[adj_face_a.0][story][adj_face_a.1];
        if adj_ratio <= 0.0 {
            continue;
        }
        let col_y1 = y0 + (y1 - y0) * adj_ratio;
        let hash = bay_hash_01(seed, wing.wing_id, 88, story as u32, ci as u32);
        let x = wing.center_x + sx * lerp(hw_bot, hw_top, 0.5);
        let z = wing.center_z + sz * lerp(hd_bot, hd_top, 0.5);

        match spec.wall_trim {
            WallTrimStyle::CornerQuoins if lod == ProcLod::Lod0 => {
                let blocks = ((col_y1 - y0) / 0.36).round().max(2.0) as usize;
                let bh = (col_y1 - y0) / blocks as f32;
                for k in 0..blocks {
                    let long_x = k % 2 == 0;
                    let hx = if long_x { 0.22 } else { 0.13 };
                    let hz = if long_x { 0.13 } else { 0.22 };
                    let by0 = y0 + k as f32 * bh + 0.01;
                    let by1 = by0 + bh - 0.02;
                    let col_b = shade_color(spec.trim_color, hash, AO_GROUND_SPLASH);
                    let col_t = shade_color(spec.trim_color, hash, AO_MID);
                    push_solid_box_ao(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        Vec3::new(x - sx * 0.04, by0, z - sz * 0.04),
                        Vec3::new(x + sx * hx, by1, z + sz * hz),
                        col_b,
                        col_t,
                        hash,
                        true,
                    );
                }
            }
            WallTrimStyle::CornerQuoins
            | WallTrimStyle::TimberFrame
            | WallTrimStyle::RibbedPanels
            | WallTrimStyle::HorizontalSiding => {
                let half_p = match spec.wall_trim {
                    WallTrimStyle::TimberFrame => 0.11,
                    WallTrimStyle::CornerQuoins => 0.12,
                    WallTrimStyle::RibbedPanels => 0.09,
                    WallTrimStyle::HorizontalSiding => 0.07,
                    WallTrimStyle::None => 0.0,
                };
                push_solid_box_ao(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(x - half_p, y0, z - half_p),
                    Vec3::new(x + half_p, col_y1, z + half_p),
                    shade_color(spec.trim_color, hash, AO_GROUND_SPLASH),
                    shade_color(spec.trim_color, hash, AO_MID),
                    hash,
                    true,
                );
            }
            WallTrimStyle::None => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_bay_trim(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    frame: FaceFrame,
    u0_frac: f32,
    u1_frac: f32,
    y0: f32,
    y1: f32,
    hash: f32,
    lod: ProcLod,
) {
    let story_h = y1 - y0;
    let bay_w = (u1_frac - u0_frac) * frame.span_at(0.5);
    let col_dark = shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG);
    let col_lit = shade_color(spec.trim_color, hash, AO_MID);

    match spec.wall_trim {
        WallTrimStyle::None => {}
        WallTrimStyle::TimberFrame => {
            let stud_u = (0.075 / frame.span_at(0.5).max(0.5)).min(0.08);
            let plate_h = 0.12_f32.min(story_h * 0.12);
            // Bottom sill plate & top wall plate (both LODs simplified on Lod1).
            if lod == ProcLod::Lod0 {
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u1_frac,
                    0.0,
                    plate_h / story_h,
                    y0,
                    y0 + plate_h,
                    -0.02,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u1_frac,
                    1.0 - plate_h / story_h,
                    1.0,
                    y1 - plate_h,
                    y1,
                    -0.02,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                // Vertical bay framing posts.
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u0_frac + stud_u,
                    0.0,
                    1.0,
                    y0,
                    y1,
                    -0.02,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u1_frac - stud_u,
                    u1_frac,
                    0.0,
                    1.0,
                    y0,
                    y1,
                    -0.02,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                // Corner knee braces staying clear of centered windows.
                if bay_w >= 1.2 && story_h >= 1.4 {
                    let brace_span = (bay_w * 0.20).clamp(0.18, 0.42);
                    let u_left = (u0_frac + stud_u) * frame.span_at(0.85);
                    let u_right = (u1_frac - stud_u) * frame.span_at(0.85);
                    let d_top = frame.dist_at(0.85) + 0.038;
                    let a0 =
                        frame.pos(wing.center_x, wing.center_z, u_left, y1 - brace_span, d_top);
                    let a1 = frame.pos(
                        wing.center_x,
                        wing.center_z,
                        u_left + brace_span,
                        y1 - plate_h * 0.5,
                        d_top,
                    );
                    let b0 = frame.pos(
                        wing.center_x,
                        wing.center_z,
                        u_right,
                        y1 - brace_span,
                        d_top,
                    );
                    let b1 = frame.pos(
                        wing.center_x,
                        wing.center_z,
                        u_right - brace_span,
                        y1 - plate_h * 0.5,
                        d_top,
                    );
                    push_beam(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        a0,
                        a1,
                        0.045,
                        col_lit,
                        hash,
                    );
                    push_beam(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        b0,
                        b1,
                        0.045,
                        col_lit,
                        hash,
                    );
                }
            }
        }
        WallTrimStyle::CornerQuoins => {
            if lod == ProcLod::Lod0 {
                let band_h = 0.10_f32.min(story_h * 0.12);
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u1_frac,
                    0.0,
                    band_h / story_h,
                    y0,
                    y0 + band_h,
                    -0.02,
                    0.06,
                    col_dark,
                    col_lit,
                    hash,
                );
            }
        }
        WallTrimStyle::RibbedPanels => {
            if lod == ProcLod::Lod0 {
                let rib_u = (0.06 / frame.span_at(0.5).max(0.5)).min(0.06);
                let flange_h = 0.09_f32.min(story_h * 0.10);
                // Bay edge ribs.
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u0_frac + rib_u,
                    0.0,
                    1.0,
                    y0,
                    y1,
                    -0.01,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u1_frac - rib_u,
                    u1_frac,
                    0.0,
                    1.0,
                    y0,
                    y1,
                    -0.01,
                    0.075,
                    col_dark,
                    col_lit,
                    hash,
                );
                // Top and bottom panel flanges.
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0_frac,
                    u1_frac,
                    1.0 - flange_h / story_h,
                    1.0,
                    y1 - flange_h,
                    y1,
                    -0.01,
                    0.065,
                    col_dark,
                    col_lit,
                    hash,
                );
            }
        }
        WallTrimStyle::HorizontalSiding => {
            if lod == ProcLod::Lod0 {
                let courses = ((story_h / 0.45).round() as usize).clamp(3, 7);
                let ch = story_h / courses as f32;
                for c in 0..courses {
                    let cy0 = y0 + c as f32 * ch + ch * 0.12;
                    let cy1 = cy0 + ch * 0.72;
                    let t0 = (cy0 - y0) / story_h;
                    let t1 = (cy1 - y0) / story_h;
                    let c_hash = ((hash * 37.0 + c as f32 * 0.19).fract()).clamp(0.0, 1.0);
                    push_face_slab(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        wing.center_x,
                        wing.center_z,
                        frame,
                        u0_frac,
                        u1_frac,
                        t0,
                        t1,
                        cy0,
                        cy1,
                        -0.01,
                        0.028,
                        shade_color(spec.trim_color, c_hash, AO_UNDER_OVERHANG + 0.08),
                        shade_color(spec.trim_color, c_hash, AO_MID),
                        hash,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_door_opening(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    frame: FaceFrame,
    u0_frac: f32,
    u1_frac: f32,
    y0: f32,
    y1: f32,
    foundation_top: f32,
    hash: f32,
) {
    let bay_w = (u1_frac - u0_frac) * frame.span_bot;
    let story_h = y1 - y0;
    let door_w = (bay_w * 0.48).clamp(0.65, 1.25).min(bay_w * 0.80);
    let door_h = (story_h * 0.74).clamp(0.9, 2.25).min(story_h * 0.90);
    let mid_u_frac = 0.5 * (u0_frac + u1_frac);
    let span_bot = frame.span_bot.max(0.5);
    let du_frac = (door_w * 0.5) / span_bot;
    let jamb_u = (0.09 / span_bot).min(du_frac * 0.35);

    let d_leaf = 0.042;
    let d_frame = 0.098;
    let door_col_b = shade_color(spec.trim_color, hash * 0.8, AO_CREVICE);
    let door_col_t = shade_color(spec.trim_color, hash * 0.8, AO_UNDER_OVERHANG + 0.08);

    // Recessed door leaf.
    push_face_slab(
        builder,
        ProceduralSurfaceKind::Trim,
        wing.center_x,
        wing.center_z,
        frame,
        mid_u_frac - du_frac,
        mid_u_frac + du_frac,
        0.0,
        door_h / story_h,
        y0,
        y0 + door_h,
        0.0,
        d_leaf,
        door_col_b,
        door_col_t,
        hash,
    );

    // Left jamb, right jamb, and top lintel framing the recessed reveal.
    let frame_b = shade_color(spec.trim_color, hash, AO_GROUND_SPLASH);
    let frame_t = shade_color(spec.trim_color, hash, AO_MID);
    push_face_slab(
        builder,
        ProceduralSurfaceKind::Trim,
        wing.center_x,
        wing.center_z,
        frame,
        mid_u_frac - du_frac - jamb_u,
        mid_u_frac - du_frac,
        0.0,
        (door_h + 0.11) / story_h,
        y0,
        y0 + door_h + 0.11,
        0.0,
        d_frame,
        frame_b,
        frame_t,
        hash,
    );
    push_face_slab(
        builder,
        ProceduralSurfaceKind::Trim,
        wing.center_x,
        wing.center_z,
        frame,
        mid_u_frac + du_frac,
        mid_u_frac + du_frac + jamb_u,
        0.0,
        (door_h + 0.11) / story_h,
        y0,
        y0 + door_h + 0.11,
        0.0,
        d_frame,
        frame_b,
        frame_t,
        hash,
    );
    push_face_slab(
        builder,
        ProceduralSurfaceKind::Trim,
        wing.center_x,
        wing.center_z,
        frame,
        mid_u_frac - du_frac - jamb_u * 1.3,
        mid_u_frac + du_frac + jamb_u * 1.3,
        door_h / story_h,
        (door_h + 0.13) / story_h,
        y0 + door_h,
        y0 + door_h + 0.13,
        0.0,
        d_frame + 0.03,
        shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG),
        frame_t,
        hash,
    );

    // Proud masonry threshold step sitting at foundation height.
    let step_bot = (foundation_top - 0.18).max(-spec.foundation_skirt_m);
    let step_top = foundation_top + 0.10;
    push_face_slab(
        builder,
        ProceduralSurfaceKind::Foundation,
        wing.center_x,
        wing.center_z,
        frame,
        mid_u_frac - du_frac - jamb_u * 1.4,
        mid_u_frac + du_frac + jamb_u * 1.4,
        0.0,
        0.0,
        step_bot,
        step_top,
        -0.02,
        0.34,
        shade_color(spec.foundation_color, hash, AO_CREVICE),
        shade_color(spec.foundation_color, hash, AO_MID),
        hash,
    );
}

fn distribute_window_rows(window_rows: usize, stories: usize, allow_door: bool) -> Vec<usize> {
    let mut rows = vec![0_usize; stories];
    if window_rows == 0 || stories == 0 {
        return rows;
    }
    if window_rows < stories {
        for r in 0..window_rows {
            // Favor upper stories when a ground-floor doorway exists.
            let target = if allow_door && stories > 1 {
                stories - 1 - ((r * (stories - 1)) / window_rows.max(1)).min(stories - 1)
            } else {
                ((r * stories) / window_rows.max(1)).min(stories - 1)
            };
            rows[target] += 1;
        }
    } else {
        let base = window_rows / stories;
        let rem = window_rows % stories;
        for (s, count) in rows.iter_mut().enumerate() {
            *count = base + usize::from(s < rem);
        }
    }
    rows
}

fn distribute_window_cols(window_cols: usize, bay_count: usize) -> Vec<usize> {
    let mut cols = vec![0_usize; bay_count];
    if window_cols == 0 || bay_count == 0 {
        return cols;
    }
    if window_cols <= bay_count {
        for c in 0..window_cols {
            let idx = ((c as f32 + 0.5) * bay_count as f32 / window_cols as f32).floor() as usize;
            cols[idx.min(bay_count - 1)] = 1;
        }
    } else {
        let base = window_cols / bay_count;
        let rem = window_cols % bay_count;
        for (b, count) in cols.iter_mut().enumerate() {
            *count = base + usize::from(b < rem);
        }
    }
    cols
}

#[allow(clippy::too_many_arguments)]
fn emit_bay_windows(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    frame: FaceFrame,
    u0_frac: f32,
    u1_frac: f32,
    y0: f32,
    y1: f32,
    rows_in_story: usize,
    cols_in_bay: usize,
    hash: f32,
    lod: ProcLod,
) {
    let story_h = y1 - y0;
    let bay_span_frac = u1_frac - u0_frac;
    let cell_w_frac = bay_span_frac / cols_in_bay as f32;
    let cell_h = story_h / rows_in_story as f32;
    let span_mid = frame.span_at(0.5).max(0.5);
    let cell_w_m = cell_w_frac * span_mid;
    if cell_w_m < 0.35 || cell_h < 0.35 {
        return;
    }

    let win_w_frac = (cell_w_frac * 0.44)
        .clamp(0.24 / span_mid, 1.05 / span_mid)
        .min(cell_w_frac * 0.72);
    let win_h = (cell_h * 0.46).clamp(0.28, 1.25).min(cell_h * 0.70);
    let jamb_u = (0.065 / span_mid).min(win_w_frac * 0.32);
    let sill_h = 0.08_f32.min(cell_h * 0.14);

    let glass_col = if spec.window_glow {
        [0.92, 0.86, 0.74, 1.0]
    } else {
        [0.10, 0.14, 0.20, 1.0]
    };
    let frame_dark = shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG);
    let frame_lit = shade_color(spec.trim_color, hash, AO_MID);

    for r in 0..rows_in_story {
        let cy = y0 + (r as f32 + 0.54) * cell_h;
        let wy0 = (cy - win_h * 0.5).max(y0 + 0.10);
        let wy1 = (wy0 + win_h).min(y1 - 0.10);
        if wy1 - wy0 < 0.18 {
            continue;
        }
        let t0 = (wy0 - y0) / story_h;
        let t1 = (wy1 - y0) / story_h;
        let d_glass_0 = frame.dist_at(t0) + 0.042;
        let d_glass_1 = frame.dist_at(t1) + 0.042;

        for c in 0..cols_in_bay {
            let cu_frac = u0_frac + (c as f32 + 0.5) * cell_w_frac;
            let wu0 = cu_frac - win_w_frac * 0.5;
            let wu1 = cu_frac + win_w_frac * 0.5;

            // Inset glazing quad facing strictly outward.
            let p0 = frame.pos(
                wing.center_x,
                wing.center_z,
                wu0 * frame.span_at(t0),
                wy0,
                d_glass_0,
            );
            let p1 = frame.pos(
                wing.center_x,
                wing.center_z,
                wu1 * frame.span_at(t0),
                wy0,
                d_glass_0,
            );
            let p2 = frame.pos(
                wing.center_x,
                wing.center_z,
                wu1 * frame.span_at(t1),
                wy1,
                d_glass_1,
            );
            let p3 = frame.pos(
                wing.center_x,
                wing.center_z,
                wu0 * frame.span_at(t1),
                wy1,
                d_glass_1,
            );
            builder.push_quad(
                ProceduralSurfaceKind::Glazing,
                p0,
                p1,
                p2,
                p3,
                [0.0, 0.0, 1.0, 1.0],
                glass_col,
                [0.0, hash],
            );

            // Outer reveal sill, lintel, and side jambs (sill/lintel kept on both LODs; jambs at Lod0).
            push_face_slab(
                builder,
                ProceduralSurfaceKind::Trim,
                wing.center_x,
                wing.center_z,
                frame,
                wu0 - jamb_u * 1.25,
                wu1 + jamb_u * 1.25,
                t0 - sill_h / story_h,
                t0,
                wy0 - sill_h,
                wy0,
                0.0,
                0.125,
                frame_dark,
                frame_lit,
                hash,
            );
            push_face_slab(
                builder,
                ProceduralSurfaceKind::Trim,
                wing.center_x,
                wing.center_z,
                frame,
                wu0 - jamb_u * 1.20,
                wu1 + jamb_u * 1.20,
                t1,
                t1 + sill_h / story_h,
                wy1,
                wy1 + sill_h,
                0.0,
                0.105,
                frame_dark,
                frame_lit,
                hash,
            );
            if lod == ProcLod::Lod0 {
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    wu0 - jamb_u,
                    wu0,
                    t0,
                    t1,
                    wy0,
                    wy1,
                    0.0,
                    0.095,
                    frame_dark,
                    frame_lit,
                    hash,
                );
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    wu1,
                    wu1 + jamb_u,
                    t0,
                    t1,
                    wy0,
                    wy1,
                    0.0,
                    0.095,
                    frame_dark,
                    frame_lit,
                    hash,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_gallery_corbels(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    collar_bot_y: f32,
    hw: f32,
    hd: f32,
    collar_out: f32,
    hash: f32,
) {
    let col = shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG);
    for face_id in 0..4_usize {
        let frame = face_frame(face_id as u32, hw, hd, hw, hd);
        let count = bay_count_for_span(frame.span_bot, 0.9).max(3);
        let step_u = frame.span_bot / count as f32;
        for i in 0..count {
            let u = -frame.span_bot * 0.5 + (i as f32 + 0.5) * step_u;
            let u0 = (u - 0.06) / frame.span_bot;
            let u1 = (u + 0.06) / frame.span_bot;
            push_face_slab(
                builder,
                ProceduralSurfaceKind::Trim,
                wing.center_x,
                wing.center_z,
                frame,
                u0,
                u1,
                0.0,
                0.0,
                collar_bot_y - 0.24,
                collar_bot_y,
                -0.05,
                collar_out * 0.72,
                shade_color(spec.trim_color, hash, AO_CREVICE),
                col,
                hash,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    hw: f32,
    hd: f32,
    wall_thick: f32,
    plan: &WingPlan,
    seed: u64,
    lod: ProcLod,
) {
    let overhang = spec.eave_overhang_m.max(0.0);
    let roof_h = wing.roof_height_m.max(0.0);

    match wing.roof_style {
        RoofStyle::Gabled => {
            emit_gabled_roof(
                builder,
                spec,
                wing,
                eave_y,
                hw + overhang,
                hd + overhang,
                roof_h.max(0.15),
                seed,
                lod,
            );
        }
        RoofStyle::Hipped => {
            emit_hipped_roof(
                builder,
                spec,
                wing,
                eave_y,
                hw + overhang,
                hd + overhang,
                roof_h.max(0.15),
                seed,
                lod,
            );
        }
        RoofStyle::FlatParapet => {
            emit_flat_parapet_roof(
                builder, spec, wing, eave_y, hw, hd, wall_thick, false, plan, seed, lod,
            );
        }
        RoofStyle::Crenellated => {
            emit_flat_parapet_roof(
                builder, spec, wing, eave_y, hw, hd, wall_thick, true, plan, seed, lod,
            );
        }
        RoofStyle::FalseFront => {
            emit_false_front_roof(builder, spec, wing, eave_y, hw, hd, wall_thick, seed, lod);
        }
        RoofStyle::Dome => {
            emit_dome_roof(
                builder,
                spec,
                wing,
                eave_y,
                hw,
                hd,
                roof_h.max(0.35),
                seed,
                lod,
            );
        }
        RoofStyle::Open => {
            if lod == ProcLod::Lod0 {
                // Finished masonry coping rim along intact wall tops.
                for face_id in 0..4_usize {
                    let frame = face_frame(face_id as u32, hw, hd, hw, hd);
                    let bay_count = plan.face_bay_counts[face_id];
                    for (b, &intact) in plan.top_bay_intact[face_id]
                        .iter()
                        .enumerate()
                        .take(bay_count)
                    {
                        if !intact {
                            continue;
                        }
                        let bh = bay_hash_01(seed, wing.wing_id, face_id as u32, 99, b as u32);
                        let u0 = b as f32 / bay_count as f32 - 0.5;
                        let u1 = (b + 1) as f32 / bay_count as f32 - 0.5;
                        push_face_slab(
                            builder,
                            ProceduralSurfaceKind::Foundation,
                            wing.center_x,
                            wing.center_z,
                            frame,
                            u0,
                            u1,
                            0.0,
                            0.0,
                            eave_y,
                            eave_y + 0.09,
                            -wall_thick - 0.03,
                            0.04,
                            shade_color(spec.foundation_color, bh, AO_GROUND_SPLASH),
                            shade_color(spec.foundation_color, bh, AO_TOP),
                            bh,
                        );
                    }
                }
            }
        }
    }
}

fn roof_module_survives(ruin_factor: f32, pos: Vec3, seed: u64, salt: u64) -> bool {
    if ruin_factor <= 0.0 {
        return true;
    }
    let noise = value_noise_3d(pos * 0.52, seed ^ RUIN_NOISE_SALT ^ salt);
    noise >= ruin_factor * 1.15
}

#[allow(clippy::too_many_arguments)]
fn emit_gabled_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    rhx: f32,
    rhz: f32,
    roof_h: f32,
    seed: u64,
    lod: ProcLod,
) {
    let bay_span = if wing.ridge_along_x {
        rhx * 2.0
    } else {
        rhz * 2.0
    };
    let modules = if spec.ruin_factor > 0.0 {
        bay_count_for_span(bay_span, spec.bay_width_m).max(2)
    } else {
        1
    };

    let mut any_intact = false;
    for m in 0..modules {
        let t0 = m as f32 / modules as f32;
        let t1 = (m + 1) as f32 / modules as f32;
        let tm = 0.5 * (t0 + t1);
        let (mod_cx, mod_cz, mod_hx, mod_hz) = if wing.ridge_along_x {
            let cx = wing.center_x + (tm - 0.5) * rhx * 2.0;
            (cx, wing.center_z, rhx / modules as f32, rhz)
        } else {
            let cz = wing.center_z + (tm - 0.5) * rhz * 2.0;
            (wing.center_x, cz, rhx, rhz / modules as f32)
        };
        let mod_pos = Vec3::new(mod_cx, eave_y + roof_h * 0.5, mod_cz);
        if !roof_module_survives(spec.ruin_factor, mod_pos, seed, m as u64 + 17) {
            continue;
        }
        any_intact = true;
        let hash = bay_hash_01(seed, wing.wing_id, 62, 0, m as u32);
        let roof_col = shade_color(spec.roof_color, hash, AO_MID);

        builder.push_prism_roof(
            ProceduralSurfaceKind::Roof,
            Vec3::new(mod_cx, eave_y, mod_cz),
            mod_hx,
            mod_hz,
            roof_h,
            wing.ridge_along_x,
            roof_col,
            [0.0, hash],
        );

        if lod == ProcLod::Lod0 {
            let trim_col = shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG + 0.08);
            if wing.ridge_along_x {
                // Ridge beam and front/back eave fascias.
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(mod_cx - mod_hx, eave_y + roof_h + 0.02, mod_cz),
                    Vec3::new(mod_cx + mod_hx, eave_y + roof_h + 0.02, mod_cz),
                    0.075,
                    trim_col,
                    hash,
                );
                for sz in [-1.0_f32, 1.0_f32] {
                    push_beam(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        Vec3::new(mod_cx - mod_hx, eave_y, mod_cz + sz * mod_hz),
                        Vec3::new(mod_cx + mod_hx, eave_y, mod_cz + sz * mod_hz),
                        0.06,
                        trim_col,
                        hash,
                    );
                }
            } else {
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(mod_cx, eave_y + roof_h + 0.02, mod_cz - mod_hz),
                    Vec3::new(mod_cx, eave_y + roof_h + 0.02, mod_cz + mod_hz),
                    0.075,
                    trim_col,
                    hash,
                );
                for sx in [-1.0_f32, 1.0_f32] {
                    push_beam(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        Vec3::new(mod_cx + sx * mod_hx, eave_y, mod_cz - mod_hz),
                        Vec3::new(mod_cx + sx * mod_hx, eave_y, mod_cz + mod_hz),
                        0.06,
                        trim_col,
                        hash,
                    );
                }
            }
        }
    }

    if any_intact && lod == ProcLod::Lod0 && spec.ruin_factor <= 0.0 {
        // Gable end bargeboards framing both triangular ends.
        let hash = bay_hash_01(seed, wing.wing_id, 63, 0, 0);
        let trim_col = shade_color(spec.trim_color, hash, AO_MID);
        if wing.ridge_along_x {
            for sx in [-1.0_f32, 1.0_f32] {
                let x = wing.center_x + sx * rhx;
                let apex = Vec3::new(x, eave_y + roof_h, wing.center_z);
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(x, eave_y, wing.center_z - rhz),
                    apex,
                    0.055,
                    trim_col,
                    hash,
                );
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(x, eave_y, wing.center_z + rhz),
                    apex,
                    0.055,
                    trim_col,
                    hash,
                );
            }
        } else {
            for sz in [-1.0_f32, 1.0_f32] {
                let z = wing.center_z + sz * rhz;
                let apex = Vec3::new(wing.center_x, eave_y + roof_h, z);
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(wing.center_x - rhx, eave_y, z),
                    apex,
                    0.055,
                    trim_col,
                    hash,
                );
                push_beam(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(wing.center_x + rhx, eave_y, z),
                    apex,
                    0.055,
                    trim_col,
                    hash,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_hipped_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    rhx: f32,
    rhz: f32,
    roof_h: f32,
    seed: u64,
    lod: ProcLod,
) {
    let ridge_along_x = rhx >= rhz;
    let ridge_half = if ridge_along_x {
        (rhx - rhz * 0.85).max(0.0)
    } else {
        (rhz - rhx * 0.85).max(0.0)
    };
    let cx = wing.center_x;
    let cz = wing.center_z;
    let b00 = Vec3::new(cx - rhx, eave_y, cz - rhz);
    let b10 = Vec3::new(cx + rhx, eave_y, cz - rhz);
    let b11 = Vec3::new(cx + rhx, eave_y, cz + rhz);
    let b01 = Vec3::new(cx - rhx, eave_y, cz + rhz);
    let (r0, r1) = if ridge_along_x {
        (
            Vec3::new(cx - ridge_half, eave_y + roof_h, cz),
            Vec3::new(cx + ridge_half, eave_y + roof_h, cz),
        )
    } else {
        (
            Vec3::new(cx, eave_y + roof_h, cz - ridge_half),
            Vec3::new(cx, eave_y + roof_h, cz + ridge_half),
        )
    };

    let slopes: [(Vec3, Vec3, Vec3, Vec3, u64); 4] = if ridge_along_x {
        [
            (b01, b11, r1, r0, 1),
            (b10, b00, r0, r1, 2),
            (b00, b01, r0, r0, 3),
            (b11, b10, r1, r1, 4),
        ]
    } else {
        [
            (b11, b10, r0, r1, 1),
            (b00, b01, r1, r0, 2),
            (b10, b00, r0, r0, 3),
            (b01, b11, r1, r1, 4),
        ]
    };

    let hash = bay_hash_01(seed, wing.wing_id, 64, 0, 0);
    let mut emitted_any = false;
    for (p0, p1, p2, p3, sid) in slopes {
        let mid = (p0 + p1 + p2 + p3) * 0.25;
        if !roof_module_survives(spec.ruin_factor, mid, seed, sid * 13) {
            continue;
        }
        emitted_any = true;
        let s_hash = bay_hash_01(seed, wing.wing_id, 64, 0, sid as u32);
        let col_bot = shade_color(spec.roof_color, s_hash, AO_UNDER_OVERHANG + 0.14);
        let col_top = shade_color(spec.roof_color, s_hash, AO_TOP);
        if (p2 - p3).length_squared() < 1e-6 {
            push_double_sided_tri(
                builder,
                ProceduralSurfaceKind::Roof,
                p0,
                p1,
                p2,
                col_bot,
                col_top,
                s_hash,
            );
        } else {
            push_double_sided_quad(
                builder,
                ProceduralSurfaceKind::Roof,
                p0,
                p1,
                p2,
                p3,
                col_bot,
                col_top,
                s_hash,
            );
        }
    }

    if emitted_any && spec.ruin_factor <= 0.0 {
        // Close soffit underside so low camera angles never see inside the roof.
        let soffit = shade_color(spec.roof_color, hash, AO_CREVICE);
        builder.push_quad(
            ProceduralSurfaceKind::Roof,
            b00,
            b10,
            b11,
            b01,
            [0.0, 0.0, 1.0, 1.0],
            soffit,
            [0.0, hash],
        );
    }

    if emitted_any && lod == ProcLod::Lod0 {
        let trim_col = shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG + 0.12);
        let hip_pairs = if ridge_along_x {
            [(b00, r0), (b01, r0), (b10, r1), (b11, r1)]
        } else {
            [(b00, r0), (b10, r0), (b01, r1), (b11, r1)]
        };
        for (a, b) in hip_pairs {
            push_beam(
                builder,
                ProceduralSurfaceKind::Trim,
                a,
                b,
                0.055,
                trim_col,
                hash,
            );
        }
        if (r1 - r0).length_squared() > 0.0025 {
            push_beam(
                builder,
                ProceduralSurfaceKind::Trim,
                r0,
                r1,
                0.07,
                trim_col,
                hash,
            );
        }
        for (a, b) in [(b00, b10), (b10, b11), (b11, b01), (b01, b00)] {
            push_beam(
                builder,
                ProceduralSurfaceKind::Trim,
                a,
                b,
                0.055,
                trim_col,
                hash,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_flat_parapet_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    hw: f32,
    hd: f32,
    wall_thick: f32,
    crenellated: bool,
    plan: &WingPlan,
    seed: u64,
    lod: ProcLod,
) {
    let parapet_h = wing.roof_height_m.clamp(0.32, 0.85);
    let deck_hash = bay_hash_01(seed, wing.wing_id, 65, 0, 0);

    // Modular roof deck slabs so ruin_factor opens believable holes.
    let nx = if spec.ruin_factor > 0.0 {
        bay_count_for_span(hw * 2.0, spec.bay_width_m).max(2)
    } else {
        1
    };
    let nz = if spec.ruin_factor > 0.0 {
        bay_count_for_span(hd * 2.0, spec.bay_width_m).max(2)
    } else {
        1
    };
    let dx = (hw * 2.0) / nx as f32;
    let dz = (hd * 2.0) / nz as f32;
    for ix in 0..nx {
        for iz in 0..nz {
            let x0 = wing.center_x - hw + ix as f32 * dx;
            let z0 = wing.center_z - hd + iz as f32 * dz;
            let mid = Vec3::new(x0 + dx * 0.5, eave_y, z0 + dz * 0.5);
            if !roof_module_survives(spec.ruin_factor, mid, seed, (ix * 11 + iz) as u64 + 5) {
                continue;
            }
            push_solid_box_ao(
                builder,
                ProceduralSurfaceKind::Roof,
                Vec3::new(x0, eave_y - 0.14, z0),
                Vec3::new(x0 + dx, eave_y + 0.02, z0 + dz),
                shade_color(spec.roof_color, deck_hash, AO_UNDER_OVERHANG),
                shade_color(spec.roof_color, deck_hash, AO_MID),
                deck_hash,
                true,
            );
        }
    }

    // Perimeter parapet wall segments + optional alternating merlons.
    for face_id in 0..4_usize {
        let frame = face_frame(face_id as u32, hw, hd, hw, hd);
        let bay_count = plan.face_bay_counts[face_id];
        for (b, &intact) in plan.top_bay_intact[face_id]
            .iter()
            .enumerate()
            .take(bay_count)
        {
            if !intact && spec.ruin_factor > 0.0 {
                continue;
            }
            let bh = bay_hash_01(seed, wing.wing_id, face_id as u32, 66, b as u32);
            let u0 = b as f32 / bay_count as f32 - 0.5;
            let u1 = (b + 1) as f32 / bay_count as f32 - 0.5;
            let mid = frame.pos(
                wing.center_x,
                wing.center_z,
                0.5 * (u0 + u1) * frame.span_bot,
                eave_y + parapet_h * 0.5,
                frame.dist_bot,
            );
            if !roof_module_survives(spec.ruin_factor, mid, seed, (face_id * 19 + b) as u64 + 31) {
                continue;
            }
            push_face_slab(
                builder,
                ProceduralSurfaceKind::StructuralWall,
                wing.center_x,
                wing.center_z,
                frame,
                u0,
                u1,
                0.0,
                0.0,
                eave_y,
                eave_y + parapet_h,
                -wall_thick,
                0.04,
                shade_color(spec.wall_color, bh, AO_GROUND_SPLASH + 0.10),
                shade_color(spec.wall_color, bh, AO_TOP),
                bh,
            );
            if lod == ProcLod::Lod0 {
                push_face_slab(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    wing.center_x,
                    wing.center_z,
                    frame,
                    u0,
                    u1,
                    0.0,
                    0.0,
                    eave_y + parapet_h,
                    eave_y + parapet_h + 0.09,
                    -wall_thick - 0.04,
                    0.08,
                    shade_color(spec.trim_color, bh, AO_UNDER_OVERHANG + 0.10),
                    shade_color(spec.trim_color, bh, AO_TOP),
                    bh,
                );
            }

            if crenellated {
                let merlon_count =
                    ((frame.span_bot / bay_count as f32) / 1.1).round().max(1.0) as usize;
                let mu_span = (u1 - u0) / merlon_count as f32;
                let merlon_h = (parapet_h * 0.92).clamp(0.35, 0.72);
                for k in 0..merlon_count {
                    let mu0 = u0 + (k as f32 + 0.14) * mu_span;
                    let mu1 = u0 + (k as f32 + 0.72) * mu_span;
                    let mh =
                        bay_hash_01(seed, wing.wing_id, face_id as u32, 67, (b * 8 + k) as u32);
                    push_face_slab(
                        builder,
                        ProceduralSurfaceKind::StructuralWall,
                        wing.center_x,
                        wing.center_z,
                        frame,
                        mu0,
                        mu1,
                        0.0,
                        0.0,
                        eave_y + parapet_h,
                        eave_y + parapet_h + merlon_h,
                        -wall_thick,
                        0.04,
                        shade_color(spec.wall_color, mh, AO_MID),
                        shade_color(spec.wall_color, mh, AO_TOP),
                        mh,
                    );
                    if lod == ProcLod::Lod0 {
                        push_face_slab(
                            builder,
                            ProceduralSurfaceKind::Trim,
                            wing.center_x,
                            wing.center_z,
                            frame,
                            mu0 - 0.008,
                            mu1 + 0.008,
                            0.0,
                            0.0,
                            eave_y + parapet_h + merlon_h,
                            eave_y + parapet_h + merlon_h + 0.08,
                            -wall_thick - 0.04,
                            0.08,
                            shade_color(spec.trim_color, mh, AO_UNDER_OVERHANG + 0.12),
                            shade_color(spec.trim_color, mh, AO_TOP),
                            mh,
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_false_front_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    hw: f32,
    hd: f32,
    wall_thick: f32,
    seed: u64,
    lod: ProcLod,
) {
    let hash = bay_hash_01(seed, wing.wing_id, 68, 0, 0);
    let overhang = spec.eave_overhang_m.max(0.0);

    // Behind the stepped facade: lower pitched roof hidden behind the false front.
    emit_gabled_roof(
        builder,
        spec,
        WingParams {
            ridge_along_x: false,
            ..wing
        },
        eave_y,
        hw + overhang * 0.6,
        hd - 0.10,
        (wing.roof_height_m * 0.72).max(0.35),
        seed,
        lod,
    );

    // Stepped frontier false-front parapet along +Z facade.
    let front = face_frame(0, hw, hd, hw, hd);
    let center_extra = (wing.roof_height_m * 1.15).max(0.75);
    let side_extra = (center_extra * 0.50).max(0.38);
    let sections = [
        (-0.52_f32, -0.24_f32, side_extra, 1_u64),
        (-0.24_f32, 0.24_f32, center_extra, 2_u64),
        (0.24_f32, 0.52_f32, side_extra, 3_u64),
    ];
    for (u0, u1, extra_h, sid) in sections {
        let mid = front.pos(
            wing.center_x,
            wing.center_z,
            0.5 * (u0 + u1) * front.span_bot,
            eave_y + extra_h * 0.5,
            front.dist_bot,
        );
        if !roof_module_survives(spec.ruin_factor, mid, seed, sid * 23) {
            continue;
        }
        push_face_slab(
            builder,
            ProceduralSurfaceKind::StructuralWall,
            wing.center_x,
            wing.center_z,
            front,
            u0,
            u1,
            0.0,
            0.0,
            eave_y,
            eave_y + extra_h,
            -wall_thick,
            0.06,
            shade_color(spec.wall_color, hash, AO_MID),
            shade_color(spec.wall_color, hash, AO_TOP),
            hash,
        );
        if lod == ProcLod::Lod0 {
            push_face_slab(
                builder,
                ProceduralSurfaceKind::Trim,
                wing.center_x,
                wing.center_z,
                front,
                u0 - 0.015,
                u1 + 0.015,
                0.0,
                0.0,
                eave_y + extra_h,
                eave_y + extra_h + 0.14,
                -wall_thick - 0.04,
                0.18,
                shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG),
                shade_color(spec.trim_color, hash, AO_TOP),
                hash,
            );
        }
    }

    // Front +Z timber boardwalk porch deck, posts, and awning.
    if !wing.porch_allowed {
        return;
    }
    let foundation_top = spec.foundation_height_m.max(0.0);
    let porch_depth = (wing.depth * 0.28).clamp(1.1, 2.2);
    let deck_bot = -spec.foundation_skirt_m.min(0.8);
    let deck_top = (foundation_top * 0.85).max(0.18);
    let porch_z0 = wing.center_z + hd;
    let porch_z1 = porch_z0 + porch_depth;

    push_solid_box_ao(
        builder,
        ProceduralSurfaceKind::Foundation,
        Vec3::new(wing.center_x - hw, deck_bot, porch_z0 - 0.05),
        Vec3::new(wing.center_x + hw, deck_top - 0.06, porch_z1),
        shade_color(spec.foundation_color, hash, AO_CREVICE),
        shade_color(spec.foundation_color, hash, AO_GROUND_SPLASH),
        hash,
        true,
    );
    push_solid_box_ao(
        builder,
        ProceduralSurfaceKind::Trim,
        Vec3::new(wing.center_x - hw - 0.04, deck_top - 0.06, porch_z0 - 0.02),
        Vec3::new(wing.center_x + hw + 0.04, deck_top, porch_z1 + 0.05),
        shade_color(spec.trim_color, hash, AO_GROUND_SPLASH),
        shade_color(spec.trim_color, hash, AO_MID),
        hash,
        true,
    );

    if wing.wall_height_m >= 1.2 {
        let awning_front_y =
            (foundation_top + (wing.wall_height_m * 0.72).clamp(1.1, 2.6)).min(eave_y - 0.30);
        let awning_back_y = (awning_front_y + 0.38).min(eave_y - 0.04);
        let post_count = (bay_count_for_span(hw * 2.0, spec.bay_width_m) + 1).max(2);
        let post_z = porch_z1 - 0.14;
        for i in 0..post_count {
            let px = wing.center_x - hw
                + 0.14
                + (i as f32 / (post_count - 1) as f32) * (hw * 2.0 - 0.28);
            let p_pos = Vec3::new(px, (deck_top + awning_front_y) * 0.5, post_z);
            if !roof_module_survives(spec.ruin_factor, p_pos, seed, i as u64 + 71) {
                continue;
            }
            push_solid_box_ao(
                builder,
                ProceduralSurfaceKind::Trim,
                Vec3::new(px - 0.075, deck_top, post_z - 0.075),
                Vec3::new(px + 0.075, awning_front_y, post_z + 0.075),
                shade_color(spec.trim_color, hash, AO_GROUND_SPLASH),
                shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG + 0.10),
                hash,
                true,
            );
        }

        if roof_module_survives(
            spec.ruin_factor,
            Vec3::new(wing.center_x, awning_front_y, porch_z0 + porch_depth * 0.5),
            seed,
            97,
        ) {
            let ax0 = wing.center_x - hw - 0.10;
            let ax1 = wing.center_x + hw + 0.10;
            let p0 = Vec3::new(ax0, awning_front_y, porch_z1 + 0.18);
            let p1 = Vec3::new(ax1, awning_front_y, porch_z1 + 0.18);
            let p2 = Vec3::new(ax1, awning_back_y, porch_z0 - 0.04);
            let p3 = Vec3::new(ax0, awning_back_y, porch_z0 - 0.04);
            push_double_sided_quad(
                builder,
                ProceduralSurfaceKind::Roof,
                p0,
                p1,
                p2,
                p3,
                shade_color(spec.roof_color, hash, AO_UNDER_OVERHANG + 0.12),
                shade_color(spec.roof_color, hash, AO_TOP),
                hash,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_dome_roof(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    eave_y: f32,
    hw: f32,
    hd: f32,
    dome_h: f32,
    seed: u64,
    lod: ProcLod,
) {
    let hash = bay_hash_01(seed, wing.wing_id, 69, 0, 0);
    let drum_h = (dome_h * 0.22).clamp(0.18, 0.55);
    let rx = hw * 0.92;
    let rz = hd * 0.92;

    // Drum collar beneath dome.
    push_solid_box_ao(
        builder,
        ProceduralSurfaceKind::Foundation,
        Vec3::new(
            wing.center_x - hw * 0.98,
            eave_y - 0.04,
            wing.center_z - hd * 0.98,
        ),
        Vec3::new(
            wing.center_x + hw * 0.98,
            eave_y + drum_h,
            wing.center_z + hd * 0.98,
        ),
        shade_color(spec.foundation_color, hash, AO_UNDER_OVERHANG),
        shade_color(spec.foundation_color, hash, AO_MID),
        hash,
        true,
    );

    let dome_base_y = eave_y + drum_h;
    let (segs, rings) = match lod {
        ProcLod::Lod0 => (14_usize, 6_usize),
        ProcLod::Lod1 => (8_usize, 3_usize),
    };
    let dome_col = shade_color(spec.roof_color, hash, AO_MID);

    if spec.ruin_factor <= 0.0 {
        builder.push_dome(
            ProceduralSurfaceKind::Roof,
            Vec3::new(wing.center_x, dome_base_y, wing.center_z),
            rx,
            rz,
            dome_h,
            segs,
            rings,
            dome_col,
            [0.0, hash],
        );

        if lod == ProcLod::Lod0 {
            let rib_col = shade_color(spec.trim_color, hash, AO_TOP);
            for k in 0..4_usize {
                let theta = k as f32 * FRAC_PI_2;
                let (sin_t, cos_t) = theta.sin_cos();
                let mut prev = Vec3::new(
                    wing.center_x + cos_t * (rx + 0.03),
                    dome_base_y,
                    wing.center_z + sin_t * (rz + 0.03),
                );
                for r in 1..=rings {
                    let phi = (r as f32 / rings as f32) * FRAC_PI_2;
                    let (sin_p, cos_p) = phi.sin_cos();
                    let next = Vec3::new(
                        wing.center_x + cos_p * cos_t * (rx + 0.03),
                        dome_base_y + sin_p * (dome_h + 0.03),
                        wing.center_z + cos_p * sin_t * (rz + 0.03),
                    );
                    push_beam(
                        builder,
                        ProceduralSurfaceKind::Trim,
                        prev,
                        next,
                        0.04,
                        rib_col,
                        hash,
                    );
                    prev = next;
                }
            }
            push_solid_box_ao(
                builder,
                ProceduralSurfaceKind::Metal,
                Vec3::new(
                    wing.center_x - 0.07,
                    dome_base_y + dome_h - 0.04,
                    wing.center_z - 0.07,
                ),
                Vec3::new(
                    wing.center_x + 0.07,
                    dome_base_y + dome_h + 0.42,
                    wing.center_z + 0.07,
                ),
                shade_color(spec.metal_color, hash, AO_MID),
                shade_color(spec.metal_color, hash, AO_TOP),
                hash,
                true,
            );
        }
    } else {
        // Ruined dome: emit modular double-sided wedges, omitting collapsed ones.
        let wedge_count = 6_usize;
        let segs_per_wedge = (segs / wedge_count).max(2);
        let center = Vec3::new(wing.center_x, dome_base_y, wing.center_z);
        for w in 0..wedge_count {
            let a0 = w as f32 / wedge_count as f32 * TAU;
            let a1 = (w + 1) as f32 / wedge_count as f32 * TAU;
            let am = 0.5 * (a0 + a1);
            let test_pos =
                center + Vec3::new(am.cos() * rx * 0.6, dome_h * 0.5, am.sin() * rz * 0.6);
            if !roof_module_survives(spec.ruin_factor, test_pos, seed, w as u64 + 53) {
                continue;
            }
            let wh = bay_hash_01(seed, wing.wing_id, 69, 1, w as u32);
            let col_b = shade_color(spec.roof_color, wh, AO_UNDER_OVERHANG + 0.10);
            let col_t = shade_color(spec.roof_color, wh, AO_TOP);
            for s in 0..segs_per_wedge {
                let t0 = lerp(a0, a1, s as f32 / segs_per_wedge as f32);
                let t1 = lerp(a0, a1, (s + 1) as f32 / segs_per_wedge as f32);
                for r in 0..rings {
                    let phi0 = (r as f32 / rings as f32) * FRAC_PI_2;
                    let phi1 = ((r + 1) as f32 / rings as f32) * FRAC_PI_2;
                    let pt = |phi: f32, theta: f32| {
                        let (sp, cp) = phi.sin_cos();
                        let (st, ct) = theta.sin_cos();
                        center + Vec3::new(cp * ct * rx, sp * dome_h, cp * st * rz)
                    };
                    let p0 = pt(phi0, t0);
                    let p1 = pt(phi0, t1);
                    let p2 = pt(phi1, t1);
                    let p3 = pt(phi1, t0);
                    if r + 1 == rings {
                        push_double_sided_tri(
                            builder,
                            ProceduralSurfaceKind::Roof,
                            p0,
                            p1,
                            p2,
                            col_b,
                            col_t,
                            wh,
                        );
                    } else {
                        push_double_sided_quad(
                            builder,
                            ProceduralSurfaceKind::Roof,
                            p0,
                            p1,
                            p2,
                            p3,
                            col_b,
                            col_t,
                            wh,
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_chimney_or_vent(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    wing: WingParams,
    roof_base_y: f32,
    roof_hw: f32,
    roof_hd: f32,
    seed: u64,
    lod: ProcLod,
) {
    let hash = bay_hash_01(seed, wing.wing_id, 91, 0, 0);
    let cx = wing.center_x + roof_hw * 0.42;
    let cz = wing.center_z - roof_hd * 0.34;
    let base_y = roof_base_y - 0.15;
    let top_y = roof_base_y + wing.roof_height_m + 0.58;
    let stack_r = (wing.width.min(wing.depth) * 0.08).clamp(0.16, 0.38);

    let industrial = spec.roof_metallic > 0.25 || spec.wall_metallic > 0.25;
    if industrial {
        let sides = match lod {
            ProcLod::Lod0 => 10,
            ProcLod::Lod1 => 6,
        };
        let col_b = shade_color(spec.metal_color, hash, AO_UNDER_OVERHANG + 0.12);
        let col_t = shade_color(spec.metal_color, hash, AO_TOP);
        builder.push_parallel_transport_tube(
            ProceduralSurfaceKind::Metal,
            &[Vec3::new(cx, base_y, cz), Vec3::new(cx, top_y, cz)],
            &[stack_r, stack_r * 0.90],
            sides,
            0.5,
            |t, _| lerp_rgba(col_b, col_t, t),
            |_, _| [0.0, hash],
            false,
            true,
        );
        // Rain cap disk.
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Metal,
            Vec3::new(cx - stack_r * 1.35, top_y + 0.10, cz - stack_r * 1.35),
            Vec3::new(cx + stack_r * 1.35, top_y + 0.16, cz + stack_r * 1.35),
            col_b,
            col_t,
            hash,
            true,
        );
    } else {
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(cx - stack_r, base_y, cz - stack_r),
            Vec3::new(cx + stack_r, top_y - 0.12, cz + stack_r),
            shade_color(spec.foundation_color, hash, AO_GROUND_SPLASH),
            shade_color(spec.foundation_color, hash, AO_MID),
            hash,
            true,
        );
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(cx - stack_r * 1.25, top_y - 0.12, cz - stack_r * 1.25),
            Vec3::new(cx + stack_r * 1.25, top_y, cz + stack_r * 1.25),
            shade_color(spec.foundation_color, hash, AO_UNDER_OVERHANG),
            shade_color(spec.foundation_color, hash, AO_TOP),
            hash,
            true,
        );
        // Metallic flue pot.
        let pot_sides = match lod {
            ProcLod::Lod0 => 8,
            ProcLod::Lod1 => 6,
        };
        let pot_col = shade_color(spec.metal_color, hash, AO_MID);
        builder.push_parallel_transport_tube(
            ProceduralSurfaceKind::Metal,
            &[Vec3::new(cx, top_y, cz), Vec3::new(cx, top_y + 0.24, cz)],
            &[stack_r * 0.45, stack_r * 0.38],
            pot_sides,
            1.0,
            |_, _| pot_col,
            |_, _| [0.0, hash],
            false,
            true,
        );
    }
}

fn emit_single_pillar(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    size: [f32; 2],
    seed: u64,
    lod: ProcLod,
) {
    let [fp_x, fp_z] = size;
    emit_plinth(builder, spec, [0.0, 0.0], size, true, seed, 0);
    let foundation_top = spec.foundation_height_m.max(0.0);
    let hash = bay_hash_01(seed, 0, 12, 0, 0);
    let radius = (fp_x.min(fp_z) * 0.34).clamp(0.16, 0.48);

    // Moulded base pad.
    let base_h = 0.14_f32.min(spec.wall_height_m * 0.20);
    push_solid_box_ao(
        builder,
        ProceduralSurfaceKind::Trim,
        Vec3::new(-radius * 1.32, foundation_top, -radius * 1.32),
        Vec3::new(radius * 1.32, foundation_top + base_h, radius * 1.32),
        shade_color(spec.trim_color, hash, AO_GROUND_SPLASH),
        shade_color(spec.trim_color, hash, AO_MID),
        hash,
        true,
    );

    let full_shaft_h = (spec.wall_height_m - base_h).max(0.25);
    let fractured = if spec.ruin_factor > 0.0 {
        let n = value_noise_3d(Vec3::new(0.4, 1.1, 0.7), seed ^ RUIN_NOISE_SALT);
        n < spec.ruin_factor
    } else {
        false
    };
    let h_ratio = if fractured {
        let fn_h = value_noise_3d(Vec3::new(1.7, 2.3, 0.9), seed ^ RUIN_HEIGHT_SALT);
        0.25 + 0.60 * fn_h
    } else {
        1.0
    };
    let shaft_y0 = foundation_top + base_h;
    let shaft_y1 = shaft_y0 + full_shaft_h * h_ratio;

    let sides = match lod {
        ProcLod::Lod0 => 16_usize,
        ProcLod::Lod1 => 8_usize,
    };
    let fluted = lod == ProcLod::Lod0;
    emit_column_shaft(
        builder,
        ProceduralSurfaceKind::StructuralWall,
        0.0,
        0.0,
        shaft_y0,
        shaft_y1,
        radius,
        radius * 0.92,
        sides,
        fluted,
        fractured,
        spec.wall_color,
        hash,
        seed,
    );

    if !fractured {
        let cap_h = 0.16_f32.min(spec.wall_height_m * 0.18);
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Trim,
            Vec3::new(-radius * 1.28, shaft_y1, -radius * 1.28),
            Vec3::new(radius * 1.28, shaft_y1 + cap_h, radius * 1.28),
            shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG),
            shade_color(spec.trim_color, hash, AO_TOP),
            hash,
            true,
        );
    }
}

fn emit_colonnade_pavilion(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    size: [f32; 2],
    seed: u64,
    lod: ProcLod,
) {
    let [fp_x, fp_z] = size;
    emit_plinth(builder, spec, [0.0, 0.0], size, true, seed, 0);
    let foundation_top = spec.foundation_height_m.max(0.0);
    let hw = fp_x * 0.5;
    let hd = fp_z * 0.5;
    let wall_h = spec.wall_height_m.max(0.4);
    let col_r = (fp_x.min(fp_z) * 0.055).clamp(0.14, 0.34);
    let ent_h = (wall_h * 0.14).clamp(0.22, 0.52);
    let col_top_y = foundation_top + wall_h - ent_h;
    let nx = bay_count_for_span(fp_x, spec.bay_width_m).max(1) + 1;
    let nz = bay_count_for_span(fp_z, spec.bay_width_m).max(1) + 1;
    let sides = match lod {
        ProcLod::Lod0 => 8_usize,
        ProcLod::Lod1 => 6_usize,
    };

    for ix in 0..nx {
        let px = -hw + col_r * 1.4 + (ix as f32 / (nx - 1) as f32) * (fp_x - col_r * 2.8);
        for iz in 0..nz {
            if ix > 0 && ix + 1 < nx && iz > 0 && iz + 1 < nz {
                continue;
            }
            let pz = -hd + col_r * 1.4 + (iz as f32 / (nz - 1) as f32) * (fp_z - col_r * 2.8);
            let hash = bay_hash_01(seed, 0, 21, ix as u32, iz as u32);
            let fractured = if spec.ruin_factor > 0.0 {
                let n = value_noise_3d(
                    Vec3::new(px * 0.6, foundation_top + 1.0, pz * 0.6),
                    seed ^ RUIN_NOISE_SALT,
                );
                n < spec.ruin_factor
            } else {
                false
            };
            let h_ratio = if fractured {
                let fn_h =
                    value_noise_3d(Vec3::new(px * 1.2, 2.5, pz * 1.2), seed ^ RUIN_HEIGHT_SALT);
                0.25 + 0.60 * fn_h
            } else {
                1.0
            };
            let cy1 = foundation_top + (col_top_y - foundation_top) * h_ratio;

            push_solid_box_ao(
                builder,
                ProceduralSurfaceKind::Foundation,
                Vec3::new(px - col_r * 1.3, foundation_top, pz - col_r * 1.3),
                Vec3::new(px + col_r * 1.3, foundation_top + 0.12, pz + col_r * 1.3),
                shade_color(spec.foundation_color, hash, AO_GROUND_SPLASH),
                shade_color(spec.foundation_color, hash, AO_MID),
                hash,
                true,
            );
            emit_column_shaft(
                builder,
                ProceduralSurfaceKind::StructuralWall,
                px,
                pz,
                foundation_top + 0.12,
                cy1,
                col_r,
                col_r * 0.88,
                sides,
                false,
                fractured,
                spec.wall_color,
                hash,
                seed,
            );
            if !fractured {
                push_solid_box_ao(
                    builder,
                    ProceduralSurfaceKind::Trim,
                    Vec3::new(px - col_r * 1.28, cy1 - 0.10, pz - col_r * 1.28),
                    Vec3::new(px + col_r * 1.28, cy1 + 0.02, pz + col_r * 1.28),
                    shade_color(spec.trim_color, hash, AO_UNDER_OVERHANG),
                    shade_color(spec.trim_color, hash, AO_TOP),
                    hash,
                    true,
                );
            }
        }
    }

    // Perimeter entablature beams (omitted per bay when ruined).
    let ent_y0 = col_top_y;
    let ent_y1 = foundation_top + wall_h;
    let beam_hw = col_r * 1.15;
    let edge_bays = [
        (
            Vec3::new(-hw, ent_y0, hd - col_r * 1.4),
            Vec3::new(hw, ent_y0, hd - col_r * 1.4),
            nx - 1,
        ),
        (
            Vec3::new(hw - col_r * 1.4, ent_y0, hd),
            Vec3::new(hw - col_r * 1.4, ent_y0, -hd),
            nz - 1,
        ),
        (
            Vec3::new(hw, ent_y0, -hd + col_r * 1.4),
            Vec3::new(-hw, ent_y0, -hd + col_r * 1.4),
            nx - 1,
        ),
        (
            Vec3::new(-hw + col_r * 1.4, ent_y0, -hd),
            Vec3::new(-hw + col_r * 1.4, ent_y0, hd),
            nz - 1,
        ),
    ];
    for (ei, (a, b, segs)) in edge_bays.into_iter().enumerate() {
        for s in 0..segs {
            let p0 = a.lerp(b, s as f32 / segs as f32);
            let p1 = a.lerp(b, (s + 1) as f32 / segs as f32);
            let mid = (p0 + p1) * 0.5;
            if !roof_module_survives(spec.ruin_factor, mid, seed, (ei * 17 + s) as u64 + 41) {
                continue;
            }
            let bh = bay_hash_01(seed, 0, 22, ei as u32, s as u32);
            let min_p = Vec3::new(p0.x.min(p1.x) - beam_hw, ent_y0, p0.z.min(p1.z) - beam_hw);
            let max_p = Vec3::new(p0.x.max(p1.x) + beam_hw, ent_y1, p0.z.max(p1.z) + beam_hw);
            push_solid_box_ao(
                builder,
                ProceduralSurfaceKind::Trim,
                min_p,
                max_p,
                shade_color(spec.trim_color, bh, AO_UNDER_OVERHANG),
                shade_color(spec.trim_color, bh, AO_TOP),
                bh,
                true,
            );
        }
    }

    // Threshold step on +Z when has_door is enabled.
    if spec.has_door {
        let hash = bay_hash_01(seed, 0, 23, 0, 0);
        push_solid_box_ao(
            builder,
            ProceduralSurfaceKind::Foundation,
            Vec3::new(
                -0.75,
                (foundation_top - 0.16).max(-spec.foundation_skirt_m),
                hd,
            ),
            Vec3::new(0.75, foundation_top + 0.08, hd + 0.36),
            shade_color(spec.foundation_color, hash, AO_CREVICE),
            shade_color(spec.foundation_color, hash, AO_MID),
            hash,
            true,
        );
    }

    let wing = WingParams {
        wing_id: 0,
        center_x: 0.0,
        center_z: 0.0,
        width: fp_x,
        depth: fp_z,
        wall_height_m: wall_h,
        roof_height_m: spec.roof_height_m.max(0.0),
        roof_style: spec.roof_style,
        ridge_along_x: fp_x >= fp_z,
        allow_door: false,
        allow_chimney: spec.has_chimney_or_vent,
        allow_windows: false,
        taper_top: 1.0,
        gallery_collar: false,
        stepped_plinth: true,
        porch_allowed: false,
    };
    let plan = WingPlan {
        stories: 1,
        story_h: wall_h,
        face_bay_counts: [nx - 1, nz - 1, nx - 1, nz - 1],
        bay_height_ratio: [
            vec![vec![1.0; nx - 1]],
            vec![vec![1.0; nz - 1]],
            vec![vec![1.0; nx - 1]],
            vec![vec![1.0; nz - 1]],
        ],
        top_bay_intact: [
            vec![true; nx - 1],
            vec![true; nz - 1],
            vec![true; nx - 1],
            vec![true; nz - 1],
        ],
    };
    emit_roof(
        builder,
        spec,
        wing,
        ent_y1,
        hw,
        hd,
        col_r * 2.0,
        &plan,
        seed,
        lod,
    );
    if spec.has_chimney_or_vent {
        emit_chimney_or_vent(builder, spec, wing, ent_y1, hw, hd, seed, lod);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_column_shaft(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    cx: f32,
    cz: f32,
    y0: f32,
    y1: f32,
    r0: f32,
    r1: f32,
    sides: usize,
    fluted: bool,
    jagged_top: bool,
    base_color: [f32; 4],
    hash: f32,
    seed: u64,
) {
    let sides = sides.max(4);
    let col_b = shade_color(base_color, hash, AO_GROUND_SPLASH);
    let col_t = shade_color(base_color, hash, AO_TOP);

    builder.edit_surface_vertices(surface, |sub| {
        let mut ring0 = Vec::with_capacity(sides + 1);
        let mut ring1 = Vec::with_capacity(sides + 1);
        for s in 0..=sides {
            let angle = if s == sides {
                0.0
            } else {
                s as f32 / sides as f32 * TAU
            };
            let (sa, ca) = angle.sin_cos();
            let flute_mul = if fluted && s % 2 == 1 { 0.88 } else { 1.0 };
            let top_jag = if jagged_top {
                let n = value_noise_3d(Vec3::new(ca * 2.0, 0.5, sa * 2.0), seed ^ RUIN_HEIGHT_SALT);
                (n - 0.5) * 0.14
            } else {
                0.0
            };
            let p0 = Vec3::new(cx + ca * r0 * flute_mul, y0, cz + sa * r0 * flute_mul);
            let p1 = Vec3::new(
                cx + ca * r1 * flute_mul,
                (y1 + top_jag).max(y0 + 0.08),
                cz + sa * r1 * flute_mul,
            );
            let n = Vec3::new(ca, 0.0, sa).normalize_or_zero();
            let u = s as f32 / sides as f32;
            ring0.push(push_raw_vertex(sub, p0, n, [u, 0.0], [0.0, hash], col_b));
            ring1.push(push_raw_vertex(sub, p1, n, [u, 1.0], [0.0, hash], col_t));
        }
        for s in 0..sides {
            let a = ring0[s];
            let b = ring0[s + 1];
            let c = ring1[s + 1];
            let d = ring1[s];
            sub.indices.extend_from_slice(&[a, d, c, a, c, b]);
        }
        // Top cap closing broken or capped shafts.
        let top_center = push_raw_vertex(
            sub,
            Vec3::new(cx, y1, cz),
            Vec3::Y,
            [0.5, 0.5],
            [0.0, hash],
            col_t,
        );
        for s in 0..sides {
            sub.indices
                .extend_from_slice(&[top_center, ring1[s + 1], ring1[s]]);
        }
    });
}

fn emit_interior_rubble(
    builder: &mut MeshBuilder,
    spec: &ProceduralBuildingSpec,
    zones: &[RubbleZone],
    seed: u64,
) {
    let ruin = spec.ruin_factor.clamp(0.0, 1.0);
    let count = (2.0 + ruin * 6.0).round().clamp(2.0, 8.0) as usize;
    let floor_y = spec.foundation_height_m.max(0.0);

    for i in 0..count {
        let zone = zones[i % zones.len()];
        let h0 = hash_01(seed ^ RUBBLE_SALT, i as u64 * 3 + 1);
        let h1 = hash_01(seed ^ RUBBLE_SALT, i as u64 * 3 + 2);
        let h2 = hash_01(seed ^ RUBBLE_SALT, i as u64 * 3 + 3);
        let h3 = hash_01(seed ^ RUBBLE_SALT, i as u64 * 5 + 7);
        let rx = zone.center_x + (h0 * 2.0 - 1.0) * zone.half_x;
        let rz = zone.center_z + (h1 * 2.0 - 1.0) * zone.half_z;
        let is_beam = i % 3 == 2;
        let rot = Quat::from_euler(
            bevy_math::EulerRot::YXZ,
            h2 * TAU,
            (h3 - 0.5) * 0.45,
            (h0 - 0.5) * 0.35,
        );

        let (surf, half_extents, color) = if is_beam {
            let max_len = (zone.half_x.min(zone.half_z) * 0.65).clamp(0.18, 0.72);
            (
                ProceduralSurfaceKind::Trim,
                Vec3::new(max_len, 0.06, 0.08),
                shade_color(spec.trim_color, h2, AO_GROUND_SPLASH),
            )
        } else {
            let s = (0.14 + h3 * 0.24)
                .min(zone.half_x.min(zone.half_z) * 0.85)
                .max(0.10);
            (
                ProceduralSurfaceKind::Foundation,
                Vec3::new(s, s * 0.62, s * 0.84),
                shade_color(spec.foundation_color, h2, AO_GROUND_SPLASH),
            )
        };
        let cy = floor_y + half_extents.y * 0.55;
        builder.push_box_oriented(
            surf,
            Vec3::new(rx, cy, rz),
            half_extents,
            rot,
            color,
            [0.0, h2],
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_face_slab(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    cx: f32,
    cz: f32,
    frame: FaceFrame,
    u0_frac: f32,
    u1_frac: f32,
    t_bot: f32,
    t_top: f32,
    y0: f32,
    y1: f32,
    d_in: f32,
    d_out: f32,
    col_bot: [f32; 4],
    col_top: [f32; 4],
    hash: f32,
) {
    let sp0 = frame.span_at(t_bot);
    let sp1 = frame.span_at(t_top);
    let db = frame.dist_at(t_bot);
    let dt = frame.dist_at(t_top);

    let b_i0 = frame.pos(cx, cz, u0_frac * sp0, y0, db + d_in);
    let b_i1 = frame.pos(cx, cz, u1_frac * sp0, y0, db + d_in);
    let b_o1 = frame.pos(cx, cz, u1_frac * sp0, y0, db + d_out);
    let b_o0 = frame.pos(cx, cz, u0_frac * sp0, y0, db + d_out);

    let t_i0 = frame.pos(cx, cz, u0_frac * sp1, y1, dt + d_in);
    let t_i1 = frame.pos(cx, cz, u1_frac * sp1, y1, dt + d_in);
    let t_o1 = frame.pos(cx, cz, u1_frac * sp1, y1, dt + d_out);
    let t_o0 = frame.pos(cx, cz, u0_frac * sp1, y1, dt + d_out);

    let u_len = (b_o1 - b_o0).length().max(0.1) * 0.5;
    let v_len = (y1 - y0).abs().max(0.1) * 0.5;

    builder.edit_surface_vertices(surface, |sub| {
        // Outward face
        push_quad_ao(
            sub,
            b_o0,
            b_o1,
            t_o1,
            t_o0,
            [0.0, 0.0, u_len, v_len],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // Inward face
        push_quad_ao(
            sub,
            b_i1,
            b_i0,
            t_i0,
            t_i1,
            [0.0, 0.0, u_len, v_len],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // Right side
        push_quad_ao(
            sub,
            b_o1,
            b_i1,
            t_i1,
            t_o1,
            [0.0, 0.0, 0.25, v_len],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // Left side
        push_quad_ao(
            sub,
            b_i0,
            b_o0,
            t_o0,
            t_i0,
            [0.0, 0.0, 0.25, v_len],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // Top cap
        push_quad_ao(
            sub,
            t_o0,
            t_o1,
            t_i1,
            t_i0,
            [0.0, 0.0, u_len, 0.25],
            col_top,
            col_top,
            col_top,
            col_top,
            hash,
        );
        // Bottom cap
        push_quad_ao(
            sub,
            b_i0,
            b_i1,
            b_o1,
            b_o0,
            [0.0, 0.0, u_len, 0.25],
            col_bot,
            col_bot,
            col_bot,
            col_bot,
            hash,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn push_solid_box_ao(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    min: Vec3,
    max: Vec3,
    col_bot: [f32; 4],
    col_top: [f32; 4],
    hash: f32,
    include_bottom: bool,
) {
    let x0 = min.x.min(max.x);
    let y0 = min.y.min(max.y);
    let z0 = min.z.min(max.z);
    let x1 = min.x.max(max.x);
    let y1 = min.y.max(max.y);
    let z1 = min.z.max(max.z);
    if x1 - x0 < 1e-4 || y1 - y0 < 1e-4 || z1 - z0 < 1e-4 {
        return;
    }

    let p000 = Vec3::new(x0, y0, z0);
    let p100 = Vec3::new(x1, y0, z0);
    let p101 = Vec3::new(x1, y0, z1);
    let p001 = Vec3::new(x0, y0, z1);
    let p010 = Vec3::new(x0, y1, z0);
    let p110 = Vec3::new(x1, y1, z0);
    let p111 = Vec3::new(x1, y1, z1);
    let p011 = Vec3::new(x0, y1, z1);

    let ux = (x1 - x0) * 0.5;
    let uz = (z1 - z0) * 0.5;
    let vy = (y1 - y0) * 0.5;

    builder.edit_surface_vertices(surface, |sub| {
        // +Z
        push_quad_ao(
            sub,
            p001,
            p101,
            p111,
            p011,
            [0.0, 0.0, ux, vy],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // -Z
        push_quad_ao(
            sub,
            p100,
            p000,
            p010,
            p110,
            [0.0, 0.0, ux, vy],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // +X
        push_quad_ao(
            sub,
            p101,
            p100,
            p110,
            p111,
            [0.0, 0.0, uz, vy],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // -X
        push_quad_ao(
            sub,
            p000,
            p001,
            p011,
            p010,
            [0.0, 0.0, uz, vy],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        // +Y
        push_quad_ao(
            sub,
            p011,
            p111,
            p110,
            p010,
            [0.0, 0.0, ux, uz],
            col_top,
            col_top,
            col_top,
            col_top,
            hash,
        );
        if include_bottom {
            // -Y
            push_quad_ao(
                sub,
                p000,
                p100,
                p101,
                p001,
                [0.0, 0.0, ux, uz],
                col_bot,
                col_bot,
                col_bot,
                col_bot,
                hash,
            );
        }
    });
}

fn push_beam(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    a: Vec3,
    b: Vec3,
    thickness: f32,
    color: [f32; 4],
    hash: f32,
) {
    let delta = b - a;
    let len = delta.length();
    if len < 0.01 {
        return;
    }
    let dir = delta / len;
    let rot = Quat::from_rotation_arc(Vec3::X, dir);
    let mid = (a + b) * 0.5;
    let half = thickness * 0.5;
    builder.push_box_oriented(
        surface,
        mid,
        Vec3::new(len * 0.5, half, half),
        rot,
        color,
        [0.0, hash],
    );
}

#[allow(clippy::too_many_arguments)]
fn push_double_sided_quad(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    col_bot: [f32; 4],
    col_top: [f32; 4],
    hash: f32,
) {
    builder.edit_surface_vertices(surface, |sub| {
        push_quad_ao(
            sub,
            p0,
            p1,
            p2,
            p3,
            [0.0, 0.0, 1.0, 1.0],
            col_bot,
            col_bot,
            col_top,
            col_top,
            hash,
        );
        push_quad_ao(
            sub,
            p0,
            p3,
            p2,
            p1,
            [0.0, 0.0, 1.0, 1.0],
            darken_rgb(col_bot, 0.72),
            darken_rgb(col_top, 0.72),
            darken_rgb(col_top, 0.72),
            darken_rgb(col_bot, 0.72),
            hash,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn push_double_sided_tri(
    builder: &mut MeshBuilder,
    surface: ProceduralSurfaceKind,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    col_bot: [f32; 4],
    col_top: [f32; 4],
    hash: f32,
) {
    builder.edit_surface_vertices(surface, |sub| {
        let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        let i0 = push_raw_vertex(sub, p0, n, [0.0, 1.0], [0.0, hash], col_bot);
        let i1 = push_raw_vertex(sub, p1, n, [1.0, 1.0], [0.0, hash], col_bot);
        let i2 = push_raw_vertex(sub, p2, n, [0.5, 0.0], [0.0, hash], col_top);
        sub.indices.extend_from_slice(&[i0, i1, i2]);
        let j0 = push_raw_vertex(
            sub,
            p0,
            -n,
            [0.0, 1.0],
            [0.0, hash],
            darken_rgb(col_bot, 0.72),
        );
        let j1 = push_raw_vertex(
            sub,
            p2,
            -n,
            [0.5, 0.0],
            [0.0, hash],
            darken_rgb(col_top, 0.72),
        );
        let j2 = push_raw_vertex(
            sub,
            p1,
            -n,
            [1.0, 1.0],
            [0.0, hash],
            darken_rgb(col_bot, 0.72),
        );
        sub.indices.extend_from_slice(&[j0, j1, j2]);
    });
}

#[allow(clippy::too_many_arguments)]
fn push_quad_ao(
    sub: &mut ProcSubMesh,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    uv_rect: [f32; 4],
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    c3: [f32; 4],
    hash: f32,
) {
    let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero();
    let n = if normal.length_squared() > 1e-6 {
        normal
    } else {
        Vec3::Y
    };
    let [u0, v0, u1, v1] = uv_rect;
    let i0 = push_raw_vertex(sub, p0, n, [u0, v1], [0.0, hash], c0);
    let i1 = push_raw_vertex(sub, p1, n, [u1, v1], [0.0, hash], c1);
    let i2 = push_raw_vertex(sub, p2, n, [u1, v0], [0.0, hash], c2);
    let i3 = push_raw_vertex(sub, p3, n, [u0, v0], [0.0, hash], c3);
    sub.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
}

fn push_raw_vertex(
    sub: &mut ProcSubMesh,
    pos: Vec3,
    normal: Vec3,
    uv: [f32; 2],
    wind: [f32; 2],
    color: [f32; 4],
) -> u32 {
    let idx = sub.positions.len() as u32;
    sub.positions.push([pos.x, pos.y, pos.z]);
    sub.normals.push([normal.x, normal.y, normal.z]);
    sub.uvs.push(uv);
    sub.wind_weights.push(wind);
    sub.colors.push(color);
    idx
}

fn bake_exact_height_wind_x(mesh: &mut ProcObjectMesh) {
    for sub in &mut mesh.submeshes {
        for (pos, wind) in sub.positions.iter().zip(sub.wind_weights.iter_mut()) {
            wind[0] = pos[1];
        }
    }
}

fn shade_color(base: [f32; 4], bay_hash: f32, ao: f32) -> [f32; 4] {
    let bay_mul = 1.0 + (bay_hash.clamp(0.0, 1.0) - 0.5) * 0.16;
    let k = bay_mul * ao.clamp(AO_MIN, AO_TOP);
    [
        (base[0] * k).clamp(0.0, 1.0),
        (base[1] * k).clamp(0.0, 1.0),
        (base[2] * k).clamp(0.0, 1.0),
        base[3].clamp(0.0, 1.0),
    ]
}

fn darken_rgb(color: [f32; 4], factor: f32) -> [f32; 4] {
    let k = factor.clamp(AO_MIN, 1.0);
    [
        (color[0] * k).clamp(0.0, 1.0),
        (color[1] * k).clamp(0.0, 1.0),
        (color[2] * k).clamp(0.0, 1.0),
        color[3],
    ]
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgba(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
        lerp(a[3], b[3], t),
    ]
}

fn hash_01(seed: u64, index: u64) -> f32 {
    let mut z = seed
        .wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / ((1_u64 << 24) - 1) as f32
}

fn bay_hash_01(seed: u64, wing_id: u32, face_id: u32, story: u32, bay: u32) -> f32 {
    let key = u64::from(wing_id).wrapping_mul(1_000_003)
        ^ u64::from(face_id).wrapping_mul(100_003)
        ^ u64::from(story).wrapping_mul(1_009)
        ^ u64::from(bay).wrapping_mul(37);
    hash_01(seed ^ BAY_HASH_SALT, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_submesh(mesh: &ProcObjectMesh, surface: ProceduralSurfaceKind) -> Option<&ProcSubMesh> {
        mesh.submeshes.iter().find(|s| s.surface == surface)
    }

    fn assert_building_invariants(
        mesh: &ProcObjectMesh,
        spec: &ProceduralBuildingSpec,
        label: &str,
    ) {
        assert!(!mesh.is_empty(), "{label}: mesh must not be empty");
        assert!(
            mesh.bounds_min[1] <= -spec.foundation_skirt_m + 1e-4,
            "{label}: skirt min y {} must reach <= -{}",
            mesh.bounds_min[1],
            spec.foundation_skirt_m
        );
        for sub in &mesh.submeshes {
            let n = sub.positions.len();
            assert_eq!(sub.normals.len(), n, "{label}: normal len mismatch");
            assert_eq!(sub.uvs.len(), n, "{label}: uv len mismatch");
            assert_eq!(sub.wind_weights.len(), n, "{label}: wind len mismatch");
            assert_eq!(sub.colors.len(), n, "{label}: color len mismatch");
            assert_eq!(sub.indices.len() % 3, 0, "{label}: indices multiple of 3");
            assert_eq!(
                sub.base_color,
                [1.0, 1.0, 1.0, 1.0],
                "{label}: {:?} base_color must be white for shader tint",
                sub.surface
            );
            for i in 0..n {
                let p = sub.positions[i];
                let w = sub.wind_weights[i];
                assert!(
                    p.iter().all(|v| v.is_finite()) && sub.normals[i].iter().all(|v| v.is_finite()),
                    "{label}: non-finite vertex at {i}"
                );
                assert!(
                    (w[0] - p[1]).abs() < 1e-5,
                    "{label}: UV_1.x {} != pos.y {} at {:?}",
                    w[0],
                    p[1],
                    sub.surface
                );
                assert!(
                    (0.0..=1.0).contains(&w[1]),
                    "{label}: UV_1.y {} out of range",
                    w[1]
                );
                for c in sub.colors[i] {
                    assert!(
                        c.is_finite() && (0.0..=1.0).contains(&c),
                        "{label}: vertex color {c} out of [0,1]"
                    );
                }
            }
            for &idx in &sub.indices {
                assert!((idx as usize) < n, "{label}: index {idx} >= {n}");
            }
        }
    }

    #[test]
    fn test_generate_building_split_grammars_skirt_and_ruin_invariants() {
        let base = ProceduralBuildingSpec {
            seed: 42,
            footprint_m: [6.0, 4.5],
            bay_width_m: 2.0,
            wall_height_m: 4.8,
            roof_height_m: 1.8,
            stories: 2,
            foundation_height_m: 0.35,
            foundation_skirt_m: 1.25,
            has_door: true,
            window_rows: 2,
            window_cols: 3,
            has_chimney_or_vent: true,
            window_glow: true,
            ..ProceduralBuildingSpec::default()
        };

        // 1. All 5 BuildingMassing variants (+ single-pillar Colonnade).
        let massings = [
            (
                "rectilinear",
                BuildingMassing::Rectilinear,
                RoofStyle::Gabled,
                [6.0, 4.5],
                true,
            ),
            (
                "l_shape",
                BuildingMassing::LShape,
                RoofStyle::Gabled,
                [8.0, 6.0],
                true,
            ),
            (
                "tower",
                BuildingMassing::Tower,
                RoofStyle::Crenellated,
                [4.0, 4.0],
                true,
            ),
            (
                "compound",
                BuildingMassing::Compound,
                RoofStyle::Hipped,
                [10.0, 8.0],
                true,
            ),
            (
                "colonnade_pavilion",
                BuildingMassing::Colonnade,
                RoofStyle::Open,
                [6.0, 4.0],
                false,
            ),
            (
                "stone_ruin_pillar",
                BuildingMassing::Colonnade,
                RoofStyle::Open,
                [1.0, 1.0],
                false,
            ),
        ];
        for (label, massing, roof_style, footprint_m, expect_glazing) in massings {
            let spec = ProceduralBuildingSpec {
                massing,
                roof_style,
                footprint_m,
                ..base.clone()
            };
            let lod0 = generate_building(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_building(&spec, 0, ProcLod::Lod1);
            assert_building_invariants(&lod0, &spec, label);
            assert_building_invariants(&lod1, &spec, label);
            assert_eq!(
                lod0,
                generate_building(&spec, 0, ProcLod::Lod0),
                "{label}: determinism failed"
            );
            assert!(
                lod1.triangle_count() < lod0.triangle_count(),
                "{label}: expected lod1 ({}) < lod0 ({})",
                lod1.triangle_count(),
                lod0.triangle_count()
            );
            assert_eq!(
                find_submesh(&lod0, ProceduralSurfaceKind::Glazing).is_some(),
                expect_glazing,
                "{label}: unexpected Glazing presence"
            );
            if expect_glazing {
                let Some(glazing) = find_submesh(&lod0, ProceduralSurfaceKind::Glazing) else {
                    panic!("{label}: missing Glazing submesh");
                };
                assert_eq!(
                    glazing.emissive, spec.window_emissive,
                    "{label}: glazing emissive"
                );
            }
            if label != "stone_ruin_pillar" {
                assert!(
                    find_submesh(&lod0, ProceduralSurfaceKind::Metal).is_some(),
                    "{label}: expected Metal chimney/vent"
                );
            }
            if massing == BuildingMassing::LShape {
                let Some(roof) = find_submesh(&lod0, ProceduralSurfaceKind::Roof) else {
                    panic!("l_shape: missing Roof submesh");
                };
                let mut prim_min = f32::INFINITY;
                let mut prim_max = f32::NEG_INFINITY;
                let mut ell_min = f32::INFINITY;
                let mut ell_max = f32::NEG_INFINITY;
                for p in &roof.positions {
                    if p[0] < -0.5 {
                        prim_min = prim_min.min(p[1]);
                        prim_max = prim_max.max(p[1]);
                    } else if p[0] > 1.5 {
                        ell_min = ell_min.min(p[1]);
                        ell_max = ell_max.max(p[1]);
                    }
                }
                let required_step = 0.15_f32.max(0.15 * spec.roof_height_m) - 1e-3;
                assert!(
                    prim_min - ell_min >= required_step,
                    "l_shape roof eave step too small: prim={prim_min}, ell={ell_min}"
                );
                assert!(
                    prim_max - ell_max >= required_step,
                    "l_shape roof ridge step too small: prim={prim_max}, ell={ell_max}"
                );
            }
        }

        // 2. All 7 RoofStyle variants.
        let roofs = [
            (RoofStyle::Gabled, true),
            (RoofStyle::Hipped, true),
            (RoofStyle::FlatParapet, true),
            (RoofStyle::Crenellated, true),
            (RoofStyle::FalseFront, true),
            (RoofStyle::Dome, true),
            (RoofStyle::Open, false),
        ];
        for (roof_style, expect_roof) in roofs {
            let spec = ProceduralBuildingSpec {
                roof_style,
                window_glow: false,
                ..base.clone()
            };
            let mesh = generate_building(&spec, 1, ProcLod::Lod0);
            assert_building_invariants(&mesh, &spec, &format!("roof_{roof_style:?}"));
            assert_eq!(
                find_submesh(&mesh, ProceduralSurfaceKind::Roof).is_some(),
                expect_roof,
                "roof_{roof_style:?}: unexpected Roof presence"
            );
            if let Some(glazing) = find_submesh(&mesh, ProceduralSurfaceKind::Glazing) {
                assert_eq!(
                    glazing.emissive, [0.0; 4],
                    "window_glow=false must clear emissive"
                );
            }
        }

        // 3. All 5 WallTrimStyle variants.
        let trims = [
            (WallTrimStyle::None, false),
            (WallTrimStyle::TimberFrame, true),
            (WallTrimStyle::CornerQuoins, true),
            (WallTrimStyle::RibbedPanels, true),
            (WallTrimStyle::HorizontalSiding, true),
        ];
        for (wall_trim, expect_more_tris_than_none) in trims {
            let spec = ProceduralBuildingSpec {
                wall_trim,
                has_door: false,
                window_rows: 0,
                window_cols: 0,
                has_chimney_or_vent: false,
                roof_style: RoofStyle::Open,
                ..base.clone()
            };
            let lod0 = generate_building(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_building(&spec, 0, ProcLod::Lod1);
            assert_building_invariants(&lod0, &spec, &format!("trim_{wall_trim:?}"));
            assert_eq!(
                find_submesh(&lod0, ProceduralSurfaceKind::Trim).is_some(),
                expect_more_tris_than_none,
                "trim_{wall_trim:?}: unexpected Trim submesh"
            );
            if expect_more_tris_than_none {
                assert!(
                    lod1.triangle_count() < lod0.triangle_count(),
                    "trim_{wall_trim:?}: lod1 should simplify trim"
                );
            }
        }

        // 4. Multi-bay subdivision produces more wall geometry than single bay.
        let single_bay = ProceduralBuildingSpec {
            footprint_m: [2.5, 2.5],
            bay_width_m: 2.5,
            stories: 1,
            has_door: false,
            window_rows: 0,
            window_cols: 0,
            roof_style: RoofStyle::Open,
            wall_trim: WallTrimStyle::None,
            ..base.clone()
        };
        let multi_bay = ProceduralBuildingSpec {
            footprint_m: [10.0, 5.0],
            ..single_bay.clone()
        };
        let single_wall_tris = find_submesh(
            &generate_building(&single_bay, 0, ProcLod::Lod0),
            ProceduralSurfaceKind::StructuralWall,
        )
        .map_or(0, |s| s.indices.len() / 3);
        let multi_wall_tris = find_submesh(
            &generate_building(&multi_bay, 0, ProcLod::Lod0),
            ProceduralSurfaceKind::StructuralWall,
        )
        .map_or(0, |s| s.indices.len() / 3);
        assert!(
            multi_wall_tris > single_wall_tris * 2,
            "expected multi-bay wall tris ({multi_wall_tris}) >> single-bay ({single_wall_tris})"
        );

        // 5. Continuous 3D-noise ruin collapse disables collapsed glazing & scatters rubble.
        let intact_spec = ProceduralBuildingSpec {
            ruin_factor: 0.0,
            footprint_m: [8.0, 6.0],
            ..base.clone()
        };
        let partial_ruin = ProceduralBuildingSpec {
            ruin_factor: 0.60,
            ..intact_spec.clone()
        };
        let total_ruin = ProceduralBuildingSpec {
            ruin_factor: 1.0,
            ..intact_spec.clone()
        };
        let intact_mesh = generate_building(&intact_spec, 0, ProcLod::Lod0);
        let partial_mesh = generate_building(&partial_ruin, 0, ProcLod::Lod0);
        let total_mesh = generate_building(&total_ruin, 0, ProcLod::Lod0);
        assert_building_invariants(&partial_mesh, &partial_ruin, "partial_ruin");
        assert_building_invariants(&total_mesh, &total_ruin, "total_ruin");

        let roof_tris = |m: &ProcObjectMesh| {
            find_submesh(m, ProceduralSurfaceKind::Roof).map_or(0, |s| s.indices.len() / 3)
        };
        assert!(
            roof_tris(&partial_mesh) < roof_tris(&intact_mesh),
            "partial ruin should collapse roof modules: {} vs {}",
            roof_tris(&partial_mesh),
            roof_tris(&intact_mesh)
        );
        assert_eq!(
            roof_tris(&total_mesh),
            0,
            "total ruin should omit all roof modules"
        );
        assert!(
            find_submesh(&total_mesh, ProceduralSurfaceKind::Glazing).is_none(),
            "total ruin must disable glazing on collapsed bays"
        );
        let foundation_tris = |m: &ProcObjectMesh| {
            find_submesh(m, ProceduralSurfaceKind::Foundation).map_or(0, |s| s.indices.len() / 3)
        };
        assert!(
            foundation_tris(&total_mesh) > foundation_tris(&intact_mesh),
            "ruin must scatter fallen interior masonry rubble"
        );
    }
}
