// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural displaced boulder generator with smooth-to-flat normal blending,
//! upward-facing accent tinting, and a sunken basal skirt.

use crate::procgen::builder::{MeshBuilder, ProcLod, ProcObjectMesh, value_noise_3d};
use acrux_domain::procedural::{ProceduralBoulderSpec, ProceduralSurfaceKind};
use bevy_math::Vec3;
use std::f32::consts::{PI, TAU};

/// Generates a deterministic displaced boulder mesh for `spec`,
/// variant index `variant_index`, and detail tier `lod`.
///
/// Uses a subdivided icosphere (`Lod0`: subdiv `2`, `Lod1`: subdiv `1`),
/// two-octave 3D value-noise displacement scaled by `jaggedness`, vertical
/// squash, a sunken basal skirt extending below `y = 0.0`, `facet_sharpness`
/// blending between smooth and flat normals, and `top_accent_color` blending
/// driven by `normal.y` and `top_accent_coverage`.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::ProceduralBoulderSpec;
/// use acrux_terrain::procgen::{generate_boulder, ProcLod};
///
/// let mesh = generate_boulder(&ProceduralBoulderSpec::default(), 0, ProcLod::Lod0);
/// assert!(mesh.bounds_min[1] < 0.0);
/// assert!(mesh.triangle_count() > 0);
/// ```
#[must_use]
pub fn generate_boulder(
    spec: &ProceduralBoulderSpec,
    variant_index: u8,
    lod: ProcLod,
) -> ProcObjectMesh {
    let seed = MeshBuilder::derive_variant_seed(spec.seed, variant_index);
    let subdivisions = match lod {
        ProcLod::Lod0 => 2_u8,
        ProcLod::Lod1 => 1_u8,
    };

    // Reuse MeshBuilder's icosphere subdivision topology without duplicating tables.
    let mut topo_builder = MeshBuilder::new();
    topo_builder.push_icosphere_blob(
        ProceduralSurfaceKind::PrimaryBody,
        Vec3::ZERO,
        1.0,
        1.0,
        subdivisions,
        0.0,
        seed,
        [1.0; 4],
        [0.0, 0.0],
    );
    let topo = topo_builder.finish();
    let Some(topo_sub) = topo.submeshes.first() else {
        return ProcObjectMesh::empty();
    };

    let r = spec.radius_m.max(0.05);
    let squash = spec.vertical_squash.max(0.2);
    let jagged = spec.jaggedness.clamp(0.0, 0.65);
    let facet = spec.facet_sharpness.clamp(0.0, 1.0);
    let coverage = spec.top_accent_coverage.clamp(0.0, 1.0);
    let center_y = r * squash * 0.28;
    let min_skirt_y = -0.18 * r * squash;

    let mut positions = Vec::with_capacity(topo_sub.positions.len());
    let mut noise_samples = Vec::with_capacity(topo_sub.positions.len());
    let mut smooth_normals = vec![Vec3::ZERO; topo_sub.positions.len()];

    for raw in &topo_sub.positions {
        let d = Vec3::from_array(*raw).normalize_or_zero();
        let n1 = value_noise_3d(d * 2.1, seed) * 2.0 - 1.0;
        let n2 =
            value_noise_3d(d * 4.7 + Vec3::new(3.1, -1.7, 2.3), seed ^ 0x7F4A_7C15) * 2.0 - 1.0;
        let n = (0.72 * n1 + 0.28 * n2).clamp(-1.0, 1.0);
        noise_samples.push(n);

        let disp = (1.0 + jagged * n).max(0.32);
        let mut y = center_y + d.y * r * squash * disp;
        // Ensure a stable sunken basal skirt below y = 0.0 regardless of displacement noise.
        if d.y < -0.55 {
            let skirt_t = ((-d.y - 0.55) / 0.45).clamp(0.0, 1.0);
            y = y.min(min_skirt_y * skirt_t + y * (1.0 - skirt_t));
        }
        positions.push(Vec3::new(d.x * r * disp, y, d.z * r * disp));
    }

    let indices = &topo_sub.indices;
    let (tris, _) = indices.as_chunks::<3>();
    for tri in tris {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let fn_raw = (positions[i1] - positions[i0]).cross(positions[i2] - positions[i0]);
        smooth_normals[i0] += fn_raw;
        smooth_normals[i1] += fn_raw;
        smooth_normals[i2] += fn_raw;
    }
    for n in &mut smooth_normals {
        let norm = n.normalize_or_zero();
        *n = if norm.length_squared() > 1e-6 {
            norm
        } else {
            Vec3::Y
        };
    }

    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in &positions {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let span_y = (max_y - min_y).max(0.1);

    let mut out_builder = MeshBuilder::new();
    out_builder.set_surface_material(
        ProceduralSurfaceKind::PrimaryBody,
        [1.0, 1.0, 1.0, 1.0],
        spec.roughness.clamp(0.04, 1.0),
        spec.metallic.clamp(0.0, 1.0),
        spec.emissive_color,
    );

    out_builder.edit_surface_vertices(ProceduralSurfaceKind::PrimaryBody, |sub| {
        sub.positions.reserve(indices.len());
        sub.normals.reserve(indices.len());
        sub.uvs.reserve(indices.len());
        sub.wind_weights.reserve(indices.len());
        sub.colors.reserve(indices.len());
        sub.indices.reserve(indices.len());

        let (tris, _) = indices.as_chunks::<3>();
        for tri in tris {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            let p0 = positions[i0];
            let p1 = positions[i1];
            let p2 = positions[i2];
            let face_n_raw = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            let face_n = if face_n_raw.length_squared() > 1e-6 {
                face_n_raw
            } else {
                Vec3::Y
            };

            for idx in [i0, i1, i2] {
                let pos = positions[idx];
                let d = Vec3::from_array(topo_sub.positions[idx]).normalize_or_zero();
                let blended = smooth_normals[idx].lerp(face_n, facet).normalize_or_zero();
                let normal = if blended.length_squared() > 1e-6 {
                    blended
                } else {
                    face_n
                };

                let accent_t = if coverage <= 1e-4 {
                    0.0
                } else {
                    let threshold = 1.0 - coverage * 1.15;
                    let raw =
                        ((normal.y - threshold) / (1.0 - threshold).max(0.15)).clamp(0.0, 1.0);
                    raw * raw * (3.0 - 2.0 * raw)
                };
                let height_t = ((pos.y - min_y) / span_y).clamp(0.0, 1.0);
                let ao =
                    (0.72 + 0.28 * height_t) * (0.90 + 0.10 * (noise_samples[idx] * 0.5 + 0.5));
                let rgb = [
                    ((spec.base_color[0]
                        + (spec.top_accent_color[0] - spec.base_color[0]) * accent_t)
                        * ao)
                        .clamp(0.0, 1.0),
                    ((spec.base_color[1]
                        + (spec.top_accent_color[1] - spec.base_color[1]) * accent_t)
                        * ao)
                        .clamp(0.0, 1.0),
                    ((spec.base_color[2]
                        + (spec.top_accent_color[2] - spec.base_color[2]) * accent_t)
                        * ao)
                        .clamp(0.0, 1.0),
                    1.0,
                ];

                let u = 0.5 + d.z.atan2(d.x) / TAU;
                let v = 0.5 - d.y.clamp(-1.0, 1.0).asin() / PI;
                let v_idx = sub.positions.len() as u32;
                sub.positions.push([pos.x, pos.y, pos.z]);
                sub.normals.push([normal.x, normal.y, normal.z]);
                sub.uvs.push([u, v]);
                sub.wind_weights.push([0.0, 0.0]);
                sub.colors.push(rgb);
                sub.indices.push(v_idx);
            }
        }
    });

    out_builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procgen::shrub::generate_shrub;
    use acrux_domain::procedural::{LeafCardPattern, ProceduralShrubSpec};

    #[test]
    fn test_generate_shrub_and_boulder_invariants() {
        let shrub_cases = [
            ("broad_shrub", LeafCardPattern::BroadCluster, 5_u8),
            ("pod_shrub", LeafCardPattern::PodCluster, 3_u8),
            ("blob_shrub", LeafCardPattern::SculptedBlob, 7_u8),
        ];
        for (label, leaf_pattern, stem_count) in shrub_cases {
            let spec = ProceduralShrubSpec {
                leaf_pattern,
                stem_count,
                seed: 17,
                ..ProceduralShrubSpec::default()
            };
            let lod0 = generate_shrub(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_shrub(&spec, 0, ProcLod::Lod1);
            assert!(!lod0.is_empty(), "{label}: Lod0 must not be empty");
            assert!(
                lod1.triangle_count() < lod0.triangle_count(),
                "{label}: Lod1 ({}) must be lighter than Lod0 ({})",
                lod1.triangle_count(),
                lod0.triangle_count()
            );
            assert!(
                lod0.bounds_min[1] < 0.0,
                "{label}: stems must sink below ground"
            );

            let body = lod0
                .submeshes
                .iter()
                .find(|s| s.surface == ProceduralSurfaceKind::PrimaryBody)
                .unwrap_or_else(|| panic!("{label}: missing PrimaryBody"));
            for (pos, wind) in body.positions.iter().zip(&body.wind_weights) {
                if pos[1] <= 0.0 {
                    assert_eq!(*wind, [0.0, 0.0], "{label}: basal stem wind must be zero");
                }
            }

            let foliage = lod0
                .submeshes
                .iter()
                .find(|s| s.surface == ProceduralSurfaceKind::Foliage)
                .unwrap_or_else(|| panic!("{label}: missing Foliage"));
            let verts_per_cluster = if leaf_pattern == LeafCardPattern::SculptedBlob {
                42_usize
            } else {
                36_usize
            };
            let clusters = foliage.positions.len() / verts_per_cluster;
            assert!(
                (7..=16).contains(&clusters),
                "{label}: expected 7..=16 clusters, got {clusters}"
            );
        }

        let boulder_cases = [
            ("smooth_mossy", 0.0_f32, 0.5_f32, 0.25_f32),
            ("faceted_bare", 1.0_f32, 0.0_f32, 0.45_f32),
            ("blended_crag", 0.55_f32, 0.8_f32, 0.35_f32),
        ];
        for (label, facet_sharpness, top_accent_coverage, jaggedness) in boulder_cases {
            let spec = ProceduralBoulderSpec {
                seed: 23,
                facet_sharpness,
                top_accent_coverage,
                jaggedness,
                ..ProceduralBoulderSpec::default()
            };
            let lod0 = generate_boulder(&spec, 0, ProcLod::Lod0);
            let lod1 = generate_boulder(&spec, 0, ProcLod::Lod1);
            assert_eq!(
                lod0.triangle_count(),
                320,
                "{label}: Lod0 subdiv 2 = 320 tris"
            );
            assert_eq!(
                lod1.triangle_count(),
                80,
                "{label}: Lod1 subdiv 1 = 80 tris"
            );
            assert!(
                lod1.triangle_count() < lod0.triangle_count(),
                "{label}: Lod1 must have fewer triangles"
            );
            assert!(
                lod0.bounds_min[1] < 0.0,
                "{label}: boulder basal skirt must extend below y = 0.0"
            );

            let body = lod0
                .submeshes
                .iter()
                .find(|s| s.surface == ProceduralSurfaceKind::PrimaryBody)
                .unwrap_or_else(|| panic!("{label}: missing PrimaryBody"));
            assert!(
                body.wind_weights.iter().all(|w| *w == [0.0, 0.0]),
                "{label}: boulders must have zero wind weights"
            );
            if facet_sharpness == 1.0 {
                for tri in body.indices.as_chunks::<3>().0 {
                    let n0 = body.normals[tri[0] as usize];
                    let n1 = body.normals[tri[1] as usize];
                    let n2 = body.normals[tri[2] as usize];
                    assert_eq!(n0, n1, "{label}: flat triangle normals must match");
                    assert_eq!(n1, n2, "{label}: flat triangle normals must match");
                }
            }
            if top_accent_coverage > 0.0 {
                let top_green = body
                    .positions
                    .iter()
                    .zip(&body.normals)
                    .zip(&body.colors)
                    .filter(|((_, n), _)| n[1] > 0.85)
                    .map(|(_, c)| c[1] - c[0])
                    .fold(f32::NEG_INFINITY, f32::max);
                let side_green = body
                    .positions
                    .iter()
                    .zip(&body.normals)
                    .zip(&body.colors)
                    .filter(|((_, n), _)| n[1].abs() < 0.15)
                    .map(|(_, c)| c[1] - c[0])
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(
                    top_green > side_green,
                    "{label}: upward faces ({top_green}) must blend more top accent than sides ({side_green})"
                );
            }
        }
    }
}
