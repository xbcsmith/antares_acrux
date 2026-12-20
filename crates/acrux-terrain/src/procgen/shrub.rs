// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural shrub generator with golden-angle woody stems and overlapping
//! twig-tip foliage clusters sharing spherical canopy normals and dual AO.

use crate::procgen::builder::{MeshBuilder, ProcLod, ProcObjectMesh};
use crate::procgen::tree::{
    FoliageClusterAnchor, GOLDEN_ANGLE_RAD, emit_foliage_clusters, select_evenly_spaced,
};
use acrux_domain::procedural::{LeafCardPattern, ProceduralShrubSpec, ProceduralSurfaceKind};
use bevy_math::Vec3;
use rand::RngExt;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use std::f32::consts::TAU;

/// Generates a deterministic multi-surface procedural shrub mesh for `spec`,
/// variant index `variant_index`, and detail tier `lod`.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::ProceduralShrubSpec;
/// use acrux_terrain::procgen::{generate_shrub, ProcLod};
///
/// let mesh = generate_shrub(&ProceduralShrubSpec::default(), 0, ProcLod::Lod0);
/// assert!(mesh.bounds_min[1] < 0.0);
/// assert!(mesh.triangle_count() > 0);
/// ```
#[must_use]
pub fn generate_shrub(
    spec: &ProceduralShrubSpec,
    variant_index: u8,
    lod: ProcLod,
) -> ProcObjectMesh {
    let seed = MeshBuilder::derive_variant_seed(spec.seed, variant_index);
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut builder = MeshBuilder::new();

    builder.set_surface_material(
        ProceduralSurfaceKind::PrimaryBody,
        [1.0, 1.0, 1.0, 1.0],
        0.88,
        0.0,
        [0.0, 0.0, 0.0, 0.0],
    );

    let stem_count = spec.stem_count.max(1) as usize;
    let (sides, steps) = match lod {
        ProcLod::Lod0 => (6_usize, 5_usize),
        ProcLod::Lod1 => (4_usize, 3_usize),
    };
    let sink_y = -(spec.height_m * 0.12).clamp(0.03, 0.16);
    let base_r = (spec.radius_m * 0.055).clamp(0.018, 0.075);
    let tip_r = (base_r * 0.35).max(0.008);
    let base_az = rng.random_range(0.0..TAU);

    let mut anchors = Vec::with_capacity(16);
    let cluster_r_base = (spec.radius_m * 0.42).clamp(0.18, 1.35);

    for i in 0..stem_count {
        let az = base_az + i as f32 * GOLDEN_ANGLE_RAD + rng.random_range(-0.22..0.22);
        let (sin_a, cos_a) = az.sin_cos();
        let radial = Vec3::new(cos_a, 0.0, sin_a);
        let reach = spec.radius_m * rng.random_range(0.42..0.82);
        let top_h = spec.height_m * rng.random_range(0.62..0.96);

        let mut points = Vec::with_capacity(steps + 1);
        let mut radii = Vec::with_capacity(steps + 1);
        points.push(Vec3::new(0.0, sink_y, 0.0));
        radii.push(base_r);

        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let curve = t.powf(0.85);
            let arch = (t * std::f32::consts::PI).sin() * 0.08 * spec.height_m;
            let p = radial * (reach * curve) + Vec3::Y * (top_h * t + arch);
            points.push(p);
            radii.push(base_r * (1.0 - t) + tip_r * t);
        }

        let tip = points[steps];
        let upper_mid = points[(steps * 3) / 4];

        builder.push_parallel_transport_tube(
            ProceduralSurfaceKind::PrimaryBody,
            &points,
            &radii,
            sides,
            0.9,
            |t_along, _angle| {
                let ao = 0.65 + 0.35 * t_along;
                [
                    (spec.stem_color[0] * ao).clamp(0.0, 1.0),
                    (spec.stem_color[1] * ao).clamp(0.0, 1.0),
                    (spec.stem_color[2] * ao).clamp(0.0, 1.0),
                    1.0,
                ]
            },
            |_t_along, pos| {
                if pos.y <= 0.0 {
                    [0.0, 0.0]
                } else {
                    [(pos.y / spec.height_m.max(0.2)).clamp(0.0, 1.0) * 0.42, 0.0]
                }
            },
            true,
            true,
        );

        anchors.push(FoliageClusterAnchor {
            center: tip,
            radius: cluster_r_base * rng.random_range(0.85..1.18),
        });
        anchors.push(FoliageClusterAnchor {
            center: upper_mid,
            radius: cluster_r_base * rng.random_range(0.75..1.05),
        });
    }

    if spec.leaf_pattern != LeafCardPattern::None {
        // Guarantee 7..=16 overlapping twig-anchored clusters at Lod0.
        let target_lod0 = (7 + stem_count).clamp(7, 16);
        let mut idx = 0_usize;
        while anchors.len() < target_lod0 {
            let base = anchors[idx % stem_count].center;
            let az = idx as f32 * GOLDEN_ANGLE_RAD + base_az;
            let (sin_a, cos_a) = az.sin_cos();
            let offset = Vec3::new(cos_a, rng.random_range(-0.15..0.35), sin_a)
                * (spec.radius_m * rng.random_range(0.18..0.34));
            let tip = (base + offset).with_y((base.y + offset.y).max(spec.height_m * 0.25));
            anchors.push(FoliageClusterAnchor {
                center: tip,
                radius: cluster_r_base * rng.random_range(0.80..1.10),
            });
            idx += 1;
        }

        let target_count = match lod {
            ProcLod::Lod0 => target_lod0.min(anchors.len()),
            ProcLod::Lod1 => ((target_lod0 as f32 * 0.50).round() as usize)
                .max(4)
                .min(target_lod0.saturating_sub(1).max(1)),
        };
        let mut selected = select_evenly_spaced(&anchors, target_count);
        if lod == ProcLod::Lod1 {
            for a in &mut selected {
                a.radius *= 1.25;
            }
        }

        let tip_color = [
            (spec.foliage_color[0] * 1.22 + 0.04).clamp(0.0, 1.0),
            (spec.foliage_color[1] * 1.22 + 0.05).clamp(0.0, 1.0),
            (spec.foliage_color[2] * 1.15 + 0.02).clamp(0.0, 1.0),
            spec.foliage_color[3],
        ];
        builder.set_surface_material(
            ProceduralSurfaceKind::Foliage,
            [1.0, 1.0, 1.0, 1.0],
            0.82,
            0.0,
            spec.emissive_color,
        );
        emit_foliage_clusters(
            &mut builder,
            &selected,
            spec.leaf_pattern,
            spec.foliage_color,
            tip_color,
            spec.height_m,
            spec.radius_m,
            lod,
            seed ^ 0xA92C_71E4_0D38_42B1,
        );
    }

    builder.finish()
}
