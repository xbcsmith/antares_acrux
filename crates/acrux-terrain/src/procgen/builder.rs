// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Deterministic geometry builder and mesh containers for procedural 3D assets.
//!
//! Provides [`MeshBuilder`] primitives (parallel-transport tubes and elliptical
//! lofts, pitched foliage cluster cards, displaced icospheres, beveled boxes,
//! prism roofs, and domes) backed by per-surface vertex buffers suitable for
//! converting into engine meshes.

use acrux_domain::models::ModelSockets;
use acrux_domain::procedural::ProceduralSurfaceKind;
use bevy_math::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Procedural mesh detail tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ProcLod {
    /// Primary near-camera detail level.
    #[default]
    Lod0,
    /// Reduced mid/far-distance detail level.
    Lod1,
}

/// Vertex and material buffers for one semantic [`ProceduralSurfaceKind`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProcSubMesh {
    /// Semantic surface role for material binding.
    pub surface: ProceduralSurfaceKind,
    /// Vertex positions in object-local space (meters).
    pub positions: Vec<[f32; 3]>,
    /// Unit vertex normals aligned with `positions`.
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates aligned with `positions`.
    pub uvs: Vec<[f32; 2]>,
    /// Custom secondary weights (wind sway/height or cloth weight) aligned with `positions`.
    pub wind_weights: Vec<[f32; 2]>,
    /// Linear RGBA vertex colors aligned with `positions`.
    pub colors: Vec<[f32; 4]>,
    /// Triangle index buffer with CCW outward winding.
    pub indices: Vec<u32>,
    /// Optional per-vertex skin joint indices (`[j0, j1, j2, j3]` into [`GeneratedActorRig::bones`]).
    ///
    /// Empty for rigid unskinned submeshes; aligned 1:1 with `positions` when skinned.
    pub joint_indices: Vec<[u16; 4]>,
    /// Optional per-vertex normalized skin weights aligned 1:1 with `joint_indices`.
    ///
    /// Empty for rigid unskinned submeshes; aligned 1:1 with `positions` when skinned.
    pub joint_weights: Vec<[f32; 4]>,
    /// Material base RGBA albedo tint.
    pub base_color: [f32; 4],
    /// Material PBR perceptual roughness.
    pub roughness: f32,
    /// Material PBR metallic factor.
    pub metallic: f32,
    /// Material linear HDR emissive RGBA color.
    pub emissive: [f32; 4],
}

impl ProcSubMesh {
    /// Creates an empty submesh with neutral default PBR material values.
    #[must_use]
    pub fn new(surface: ProceduralSurfaceKind) -> Self {
        Self {
            surface,
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            wind_weights: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            joint_indices: Vec::new(),
            joint_weights: Vec::new(),
            base_color: [1.0, 1.0, 1.0, 1.0],
            roughness: 0.85,
            metallic: 0.0,
            emissive: [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Returns `true` when this submesh carries complete per-vertex skinning attributes.
    #[must_use]
    pub fn is_skinned(&self) -> bool {
        !self.positions.is_empty()
            && self.joint_indices.len() == self.positions.len()
            && self.joint_weights.len() == self.positions.len()
    }

    fn push_vertex(
        &mut self,
        pos: Vec3,
        normal: Vec3,
        uv: [f32; 2],
        wind: [f32; 2],
        color: [f32; 4],
    ) -> u32 {
        let idx = self.positions.len() as u32;
        self.positions.push([pos.x, pos.y, pos.z]);
        let n = if normal.length_squared() > 1e-10 {
            normal.normalize()
        } else {
            Vec3::Y
        };
        self.normals.push([n.x, n.y, n.z]);
        self.uvs.push(uv);
        self.wind_weights.push(wind);
        self.colors.push(color);
        idx
    }
}

/// Complete multi-surface procedural object mesh with precomputed AABB bounds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProcObjectMesh {
    /// Non-empty semantic surface submeshes in deterministic surface order.
    pub submeshes: Vec<ProcSubMesh>,
    /// Minimum local-space corner `[x, y, z]` (`[0.0; 3]` when empty).
    pub bounds_min: [f32; 3],
    /// Maximum local-space corner `[x, y, z]` (`[0.0; 3]` when empty).
    pub bounds_max: [f32; 3],
}

impl ProcObjectMesh {
    /// Returns an empty procedural mesh with zeroed bounds.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Returns the total triangle count across all submeshes.
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.submeshes.iter().map(|s| s.indices.len() / 3).sum()
    }

    /// Returns `true` when no triangles are present in any submesh.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.submeshes.iter().all(|s| s.indices.is_empty())
    }
}

/// Cross-section control station along a parallel-transport elliptical loft.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoftStation {
    /// Station centerline position in local space.
    pub pos: Vec3,
    /// Half-width along the primary frame normal axis.
    pub rx: f32,
    /// Half-width along the secondary frame binormal axis.
    pub rz: f32,
    /// Secondary cloth/motion weight baked into `wind_weights[1]`.
    pub cloth_weight: f32,
    /// Ambient occlusion multiplier applied to vertex RGB.
    pub ao: f32,
}

/// One node in a generated articulated actor hierarchy.
#[derive(Debug, Clone)]
pub struct BoneNodeSpec {
    /// Logical bone name matching [`ModelSockets`] entries.
    pub name: String,
    /// Index of the parent bone in [`GeneratedActorRig::bones`], or `None` for root.
    pub parent: Option<usize>,
    /// Rest-pose translation relative to parent bone.
    pub rest_translation: Vec3,
    /// Rest-pose rotation relative to parent bone.
    pub rest_rotation: Quat,
    /// Rigid mesh attached to this bone in bone-local coordinates.
    pub mesh: ProcObjectMesh,
}

/// Complete procedurally articulated actor bone hierarchy and socket mapping.
#[derive(Debug, Clone)]
pub struct GeneratedActorRig {
    /// Topologically ordered bone list (parents always precede children).
    pub bones: Vec<BoneNodeSpec>,
    /// Resolved logical equipment socket mappings into `bones`.
    pub sockets: ModelSockets,
    /// Optional continuous GPU-skinned body mesh bound to `bones` via `inverse_bind_poses`.
    ///
    /// Vertex positions are stored in bind-pose root space; rigid modular attachments
    /// and tail segments continue to live on [`BoneNodeSpec::mesh`].
    pub skinned_mesh: Option<ProcObjectMesh>,
    /// Per-bone inverse bind matrices aligned 1:1 with `bones` when `skinned_mesh` is `Some`.
    pub inverse_bind_poses: Vec<Mat4>,
    /// Measured `(min, max)` skull bounding box in `"head"` bone local space, used
    /// to fit rigid headgear (helmets, hoods, hats, crowns) without clipping.
    pub head_bounds: Option<(Vec3, Vec3)>,
}

/// Deterministic 3D value noise in `[0.0, 1.0]` using trilinear smoothstep interpolation.
///
/// # Examples
///
/// ```
/// use acrux_terrain::procgen::value_noise_3d;
/// use bevy_math::Vec3;
///
/// let a = value_noise_3d(Vec3::new(1.25, -0.5, 3.75), 42);
/// let b = value_noise_3d(Vec3::new(1.25, -0.5, 3.75), 42);
/// assert_eq!(a.to_bits(), b.to_bits());
/// assert!((0.0..=1.0).contains(&a));
/// ```
#[must_use]
pub fn value_noise_3d(p: Vec3, seed: u64) -> f32 {
    let ix = p.x.floor() as i64;
    let iy = p.y.floor() as i64;
    let iz = p.z.floor() as i64;

    let fx = smooth01(p.x - ix as f32);
    let fy = smooth01(p.y - iy as f32);
    let fz = smooth01(p.z - iz as f32);

    let c000 = lattice_hash_01(ix, iy, iz, seed);
    let c100 = lattice_hash_01(ix + 1, iy, iz, seed);
    let c010 = lattice_hash_01(ix, iy + 1, iz, seed);
    let c110 = lattice_hash_01(ix + 1, iy + 1, iz, seed);
    let c001 = lattice_hash_01(ix, iy, iz + 1, seed);
    let c101 = lattice_hash_01(ix + 1, iy, iz + 1, seed);
    let c011 = lattice_hash_01(ix, iy + 1, iz + 1, seed);
    let c111 = lattice_hash_01(ix + 1, iy + 1, iz + 1, seed);

    let x00 = c000 + (c100 - c000) * fx;
    let x10 = c010 + (c110 - c010) * fx;
    let x01 = c001 + (c101 - c001) * fx;
    let x11 = c011 + (c111 - c011) * fx;

    let y0 = x00 + (x10 - x00) * fy;
    let y1 = x01 + (x11 - x01) * fy;

    (y0 + (y1 - y0) * fz).clamp(0.0, 1.0)
}

/// Multi-surface procedural geometry accumulator keyed by [`ProceduralSurfaceKind`].
#[derive(Debug, Default)]
pub struct MeshBuilder {
    surfaces: BTreeMap<ProceduralSurfaceKind, ProcSubMesh>,
}

impl MeshBuilder {
    /// Creates an empty [`MeshBuilder`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Derives a deterministic variant seed from `base_seed` and `variant_index` via splitmix64.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_terrain::procgen::MeshBuilder;
    ///
    /// let s0 = MeshBuilder::derive_variant_seed(99, 0);
    /// let s1 = MeshBuilder::derive_variant_seed(99, 1);
    /// assert_eq!(s0, MeshBuilder::derive_variant_seed(99, 0));
    /// assert_ne!(s0, s1);
    /// ```
    #[must_use]
    pub fn derive_variant_seed(base_seed: u64, variant_index: u8) -> u64 {
        let z = base_seed
            .wrapping_add((u64::from(variant_index)).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .wrapping_add(0x9E37_79B9_7F4A_7C15);
        splitmix64(z)
    }

    /// Configures PBR material parameters for `surface`.
    pub fn set_surface_material(
        &mut self,
        surface: ProceduralSurfaceKind,
        base_color: [f32; 4],
        roughness: f32,
        metallic: f32,
        emissive: [f32; 4],
    ) {
        let sub = self.surface_mut(surface);
        sub.base_color = base_color;
        sub.roughness = roughness;
        sub.metallic = metallic;
        sub.emissive = emissive;
    }

    /// Appends a smooth cylindrical tube swept along `points` using Bishop parallel-transport frames.
    ///
    /// Uses arc-length scaled `V` texture coordinates and optional flat end caps.
    /// `color_fn` receives `(t_along, angle_rad)` and `wind_fn` receives `(t_along, world_pos)`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_parallel_transport_tube<FC, FW>(
        &mut self,
        surface: ProceduralSurfaceKind,
        points: &[Vec3],
        radii: &[f32],
        sides: usize,
        v_scale: f32,
        color_fn: FC,
        wind_fn: FW,
        cap_start: bool,
        cap_end: bool,
    ) where
        FC: Fn(f32, f32) -> [f32; 4],
        FW: Fn(f32, Vec3) -> [f32; 2],
    {
        if points.len() < 2 || radii.is_empty() {
            return;
        }
        let sides = sides.max(3);
        let ring_stride = sides + 1;
        let sub = self.surface_mut(surface);

        let n_pts = points.len();
        let mut prev_t = Vec3::Y;
        let mut prev_n = Vec3::X;
        let mut arc_len = 0.0_f32;
        let mut first_t = Vec3::Y;
        let mut last_t = Vec3::Y;
        let mut ring_starts = Vec::with_capacity(n_pts);

        for i in 0..n_pts {
            if i > 0 {
                arc_len += (points[i] - points[i - 1]).length();
            }
            let curr_t = compute_curve_tangent(points, i);
            let (curr_n, curr_b) = if i == 0 {
                first_t = curr_t;
                initial_frame(curr_t)
            } else {
                advance_frame(prev_t, curr_t, prev_n)
            };
            prev_t = curr_t;
            prev_n = curr_n;
            last_t = curr_t;

            let t_along = i as f32 / (n_pts - 1) as f32;
            let radius = radii[i.min(radii.len() - 1)].max(0.0);
            let v = arc_len * v_scale;
            let ring_start = sub.positions.len() as u32;
            ring_starts.push(ring_start);

            for s in 0..=sides {
                let frac = s as f32 / sides as f32;
                let angle = if s == sides { 0.0 } else { frac * TAU };
                let (sin_a, cos_a) = angle.sin_cos();
                let radial = curr_n * cos_a + curr_b * sin_a;
                let pos = points[i] + radial * radius;
                let color = color_fn(t_along, angle);
                let wind = wind_fn(t_along, pos);
                sub.push_vertex(pos, radial, [frac, v], wind, color);
            }
        }

        for i in 0..(n_pts - 1) {
            let r0 = ring_starts[i];
            let r1 = ring_starts[i + 1];
            for s in 0..sides as u32 {
                let a = r0 + s;
                let b = r0 + s + 1;
                let d = r1 + s;
                let c = r1 + s + 1;
                sub.indices.extend_from_slice(&[a, b, d, b, c, d]);
            }
        }

        if cap_start {
            let r0 = radii[0].max(0.0);
            if r0 > 1e-5 {
                let center_wind = wind_fn(0.0, points[0]);
                let center_color = color_fn(0.0, 0.0);
                let c_idx =
                    sub.push_vertex(points[0], -first_t, [0.5, 0.5], center_wind, center_color);
                let first_ring = ring_starts[0];
                let mut cap_verts = Vec::with_capacity(ring_stride);
                for s in 0..ring_stride {
                    let src = (first_ring + s as u32) as usize;
                    let p = Vec3::from_array(sub.positions[src]);
                    let col = sub.colors[src];
                    let w = sub.wind_weights[src];
                    let u = 0.5 + (s as f32 / sides as f32 * TAU).cos() * 0.5;
                    let v = 0.5 + (s as f32 / sides as f32 * TAU).sin() * 0.5;
                    cap_verts.push(sub.push_vertex(p, -first_t, [u, v], w, col));
                }
                for s in 0..sides {
                    sub.indices
                        .extend_from_slice(&[c_idx, cap_verts[s + 1], cap_verts[s]]);
                }
            }
        }

        if cap_end {
            let r_last = radii[radii.len().min(n_pts) - 1].max(0.0);
            if r_last > 1e-5 {
                let end_pos = points[n_pts - 1];
                let center_wind = wind_fn(1.0, end_pos);
                let center_color = color_fn(1.0, 0.0);
                let c_idx = sub.push_vertex(end_pos, last_t, [0.5, 0.5], center_wind, center_color);
                let last_ring = ring_starts[n_pts - 1];
                let mut cap_verts = Vec::with_capacity(ring_stride);
                for s in 0..ring_stride {
                    let src = (last_ring + s as u32) as usize;
                    let p = Vec3::from_array(sub.positions[src]);
                    let col = sub.colors[src];
                    let w = sub.wind_weights[src];
                    let u = 0.5 + (s as f32 / sides as f32 * TAU).cos() * 0.5;
                    let v = 0.5 + (s as f32 / sides as f32 * TAU).sin() * 0.5;
                    cap_verts.push(sub.push_vertex(p, last_t, [u, v], w, col));
                }
                for s in 0..sides {
                    sub.indices
                        .extend_from_slice(&[c_idx, cap_verts[s], cap_verts[s + 1]]);
                }
            }
        }
    }

    /// Appends an elliptical parallel-transport loft with optional hemisphere joint caps.
    ///
    /// Bakes `[height_offset_y + pos.y, station.cloth_weight]` into `wind_weights`
    /// and scales `base_color` RGB by `station.ao`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_parallel_transport_loft(
        &mut self,
        surface: ProceduralSurfaceKind,
        stations: &[LoftStation],
        sides: usize,
        base_color: [f32; 4],
        height_offset_y: f32,
        cap_start: bool,
        cap_end: bool,
    ) {
        if stations.len() < 2 {
            return;
        }
        let sides = sides.max(3);
        let pts: Vec<Vec3> = stations.iter().map(|s| s.pos).collect();
        let n_st = stations.len();

        let mut frames = Vec::with_capacity(n_st);
        let mut prev_t = Vec3::Y;
        let mut prev_n = Vec3::X;
        for i in 0..n_st {
            let curr_t = compute_curve_tangent(&pts, i);
            let (curr_n, curr_b) = if i == 0 {
                initial_frame(curr_t)
            } else {
                advance_frame(prev_t, curr_t, prev_n)
            };
            prev_t = curr_t;
            prev_n = curr_n;
            frames.push((curr_t, curr_n, curr_b));
        }

        #[derive(Clone, Copy)]
        struct LoftRing {
            pos: Vec3,
            t: Vec3,
            n: Vec3,
            b: Vec3,
            rx: f32,
            rz: f32,
            cloth_weight: f32,
            ao: f32,
            v: f32,
        }

        let mut rings: Vec<LoftRing> = Vec::with_capacity(n_st + 4);
        if cap_start {
            let st = stations[0];
            let (t, n, b) = frames[0];
            let rx = st.rx.max(0.0);
            let rz = st.rz.max(0.0);
            let r_cap = 0.5 * (rx + rz);
            if r_cap > 1e-5 {
                for lat_deg in [60.0_f32, 30.0_f32] {
                    let (sin_l, cos_l) = lat_deg.to_radians().sin_cos();
                    rings.push(LoftRing {
                        pos: st.pos - t * (r_cap * sin_l),
                        t,
                        n,
                        b,
                        rx: rx * cos_l,
                        rz: rz * cos_l,
                        cloth_weight: st.cloth_weight,
                        ao: st.ao,
                        v: -r_cap * sin_l,
                    });
                }
            }
        }

        let mut arc = 0.0_f32;
        for i in 0..n_st {
            if i > 0 {
                arc += (stations[i].pos - stations[i - 1].pos).length();
            }
            let st = stations[i];
            let (t, n, b) = frames[i];
            rings.push(LoftRing {
                pos: st.pos,
                t,
                n,
                b,
                rx: st.rx.max(0.0),
                rz: st.rz.max(0.0),
                cloth_weight: st.cloth_weight,
                ao: st.ao,
                v: arc,
            });
        }

        if cap_end {
            let st = stations[n_st - 1];
            let (t, n, b) = frames[n_st - 1];
            let rx = st.rx.max(0.0);
            let rz = st.rz.max(0.0);
            let r_cap = 0.5 * (rx + rz);
            if r_cap > 1e-5 {
                for lat_deg in [30.0_f32, 60.0_f32] {
                    let (sin_l, cos_l) = lat_deg.to_radians().sin_cos();
                    rings.push(LoftRing {
                        pos: st.pos + t * (r_cap * sin_l),
                        t,
                        n,
                        b,
                        rx: rx * cos_l,
                        rz: rz * cos_l,
                        cloth_weight: st.cloth_weight,
                        ao: st.ao,
                        v: arc + r_cap * sin_l,
                    });
                }
            }
        }

        let sub = self.surface_mut(surface);
        let mut ring_starts = Vec::with_capacity(rings.len());

        for ring in &rings {
            let ring_start = sub.positions.len() as u32;
            ring_starts.push(ring_start);
            let ao = ring.ao.max(0.0);
            let color = [
                (base_color[0] * ao).clamp(0.0, 1.0),
                (base_color[1] * ao).clamp(0.0, 1.0),
                (base_color[2] * ao).clamp(0.0, 1.0),
                base_color[3],
            ];
            let r_avg = 0.5 * (ring.rx + ring.rz);
            let start_or_end_slope = if ring.v < 0.0 {
                -ring.t * 0.55
            } else if ring.v > arc {
                ring.t * 0.55
            } else {
                Vec3::ZERO
            };

            for s in 0..=sides {
                let frac = s as f32 / sides as f32;
                let angle = if s == sides { 0.0 } else { frac * TAU };
                let (sin_a, cos_a) = angle.sin_cos();
                let pos = ring.pos + ring.n * (cos_a * ring.rx) + ring.b * (sin_a * ring.rz);
                let ellipse_n = if r_avg > 1e-5 {
                    ring.n * (cos_a * ring.rz.max(1e-4)) + ring.b * (sin_a * ring.rx.max(1e-4))
                } else {
                    ring.n * cos_a + ring.b * sin_a
                };
                let normal =
                    (ellipse_n.normalize_or_zero() + start_or_end_slope).normalize_or_zero();
                let wind = [height_offset_y + pos.y, ring.cloth_weight];
                sub.push_vertex(pos, normal, [frac, ring.v], wind, color);
            }
        }

        for i in 0..rings.len().saturating_sub(1) {
            let r0 = ring_starts[i];
            let r1 = ring_starts[i + 1];
            for s in 0..sides as u32 {
                let a = r0 + s;
                let b = r0 + s + 1;
                let d = r1 + s;
                let c = r1 + s + 1;
                sub.indices.extend_from_slice(&[a, b, d, b, c, d]);
            }
        }

        if cap_start {
            let st = stations[0];
            let (t, _, _) = frames[0];
            let r_cap = 0.5 * (st.rx.max(0.0) + st.rz.max(0.0));
            if r_cap > 1e-5 {
                let pole_pos = st.pos - t * r_cap;
                let ao = st.ao.max(0.0);
                let color = [
                    (base_color[0] * ao).clamp(0.0, 1.0),
                    (base_color[1] * ao).clamp(0.0, 1.0),
                    (base_color[2] * ao).clamp(0.0, 1.0),
                    base_color[3],
                ];
                let pole = sub.push_vertex(
                    pole_pos,
                    -t,
                    [0.5, -r_cap],
                    [height_offset_y + pole_pos.y, st.cloth_weight],
                    color,
                );
                let r0 = ring_starts[0];
                for s in 0..sides as u32 {
                    sub.indices.extend_from_slice(&[pole, r0 + s + 1, r0 + s]);
                }
            }
        }

        if cap_end {
            let st = stations[n_st - 1];
            let (t, _, _) = frames[n_st - 1];
            let r_cap = 0.5 * (st.rx.max(0.0) + st.rz.max(0.0));
            if r_cap > 1e-5 {
                let pole_pos = st.pos + t * r_cap;
                let ao = st.ao.max(0.0);
                let color = [
                    (base_color[0] * ao).clamp(0.0, 1.0),
                    (base_color[1] * ao).clamp(0.0, 1.0),
                    (base_color[2] * ao).clamp(0.0, 1.0),
                    base_color[3],
                ];
                let pole = sub.push_vertex(
                    pole_pos,
                    t,
                    [0.5, arc + r_cap],
                    [height_offset_y + pole_pos.y, st.cloth_weight],
                    color,
                );
                let r_last = ring_starts[ring_starts.len() - 1];
                for s in 0..sides as u32 {
                    sub.indices
                        .extend_from_slice(&[pole, r_last + s, r_last + s + 1]);
                }
            }
        }
    }

    /// Appends a CCW outward-facing quad `(p0, p1, p2, p3)` mapped onto `uv_rect = [u0, v0, u1, v1]`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_quad(
        &mut self,
        surface: ProceduralSurfaceKind,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        uv_rect: [f32; 4],
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        let [u0, v0, u1, v1] = uv_rect;
        let sub = self.surface_mut(surface);
        let i0 = sub.push_vertex(p0, normal, [u0, v1], wind_weight, color);
        let i1 = sub.push_vertex(p1, normal, [u1, v1], wind_weight, color);
        let i2 = sub.push_vertex(p2, normal, [u1, v0], wind_weight, color);
        let i3 = sub.push_vertex(p3, normal, [u0, v0], wind_weight, color);
        sub.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
    }

    /// Appends crossed, arched dual-camera foliage cluster cards with spherical normals.
    ///
    /// Emits 4 pitched cards at [`ProcLod::Lod0`] (two shallow `+/-25 deg` and two
    /// steep `65 deg` crossed cards) and 2 pitched cards at [`ProcLod::Lod1`].
    #[allow(clippy::too_many_arguments)]
    pub fn push_pitched_cluster_cards(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        radius: f32,
        uv_rect: [f32; 4],
        crown_center: Vec3,
        base_color: [f32; 4],
        tip_color: [f32; 4],
        wind_weights: [f32; 2],
        lod: ProcLod,
        seed: u64,
    ) {
        let r = radius.max(0.01);
        let base_yaw = (splitmix64(seed) as f32 / u64::MAX as f32) * TAU;
        let [u0, v0, u1, v1] = uv_rect;

        let configs_lod0: [(f32, f32); 4] = [
            (base_yaw, 25.0_f32.to_radians()),
            (base_yaw + FRAC_PI_2, -25.0_f32.to_radians()),
            (base_yaw + PI * 0.25, 65.0_f32.to_radians()),
            (base_yaw + PI * 0.75, 65.0_f32.to_radians()),
        ];
        let configs_lod1: [(f32, f32); 2] = [
            (base_yaw, 25.0_f32.to_radians()),
            (base_yaw + FRAC_PI_2, 65.0_f32.to_radians()),
        ];
        let configs: &[(f32, f32)] = match lod {
            ProcLod::Lod0 => &configs_lod0,
            ProcLod::Lod1 => &configs_lod1,
        };

        let sub = self.surface_mut(surface);
        let arch_depth = r * 0.18;

        for &(yaw, pitch) in configs {
            let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
            let right = rot * Vec3::X;
            let up = rot * Vec3::Y;
            let card_normal = rot * Vec3::Z;

            let grid_start = sub.positions.len() as u32;
            for iy in 0..3_usize {
                let tv = iy as f32 * 0.5;
                let ly = (tv * 2.0 - 1.0) * r;
                let v = v1 + (v0 - v1) * tv;
                for ix in 0..3_usize {
                    let tu = ix as f32 * 0.5;
                    let lx = (tu * 2.0 - 1.0) * r;
                    let u = u0 + (u1 - u0) * tu;
                    let bow =
                        (1.0 - (tu * 2.0 - 1.0).powi(2) * 0.5 - (tv * 2.0 - 1.0).powi(2) * 0.5)
                            * arch_depth;
                    let p = center + right * lx + up * ly + card_normal * bow;

                    let spherical = (0.70 * (p - center).normalize_or_zero()
                        + 0.30 * (p - crown_center).normalize_or_zero()
                        + 0.15 * Vec3::Y)
                        .normalize_or_zero();
                    let n = if spherical.length_squared() > 1e-6 {
                        spherical
                    } else {
                        Vec3::Y
                    };
                    let crown_t =
                        ((p - crown_center).normalize_or_zero().y * 0.5 + 0.5).clamp(0.0, 1.0);
                    let color = lerp_rgba(base_color, tip_color, crown_t);
                    sub.push_vertex(p, n, [u, v], wind_weights, color);
                }
            }

            for iy in 0..2_u32 {
                for ix in 0..2_u32 {
                    let i00 = grid_start + iy * 3 + ix;
                    let i10 = i00 + 1;
                    let i01 = i00 + 3;
                    let i11 = i01 + 1;
                    sub.indices
                        .extend_from_slice(&[i00, i10, i11, i00, i11, i01]);
                }
            }
        }
    }

    /// Appends a subdivided icosphere displaced by deterministic 3D value noise.
    #[allow(clippy::too_many_arguments)]
    pub fn push_icosphere_blob(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        radius: f32,
        squash_y: f32,
        subdivisions: u8,
        noise_amp: f32,
        seed: u64,
        base_color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let r_base = radius.max(0.001);
        let (mut dirs, mut tris) = base_icosahedron();
        for _ in 0..subdivisions.min(4) {
            subdivide_icosahedron(&mut dirs, &mut tris);
        }

        let mut positions = Vec::with_capacity(dirs.len());
        let mut accum_normals = vec![Vec3::ZERO; dirs.len()];
        for &d in &dirs {
            let n = value_noise_3d(d * 2.2, seed) * 2.0 - 1.0;
            let disp = (1.0 + noise_amp * n).max(0.1);
            let local = Vec3::new(
                d.x * r_base * disp,
                d.y * r_base * squash_y * disp,
                d.z * r_base * disp,
            );
            positions.push(center + local);
        }

        for &[i0, i1, i2] in &tris {
            let p0 = positions[i0 as usize];
            let p1 = positions[i1 as usize];
            let p2 = positions[i2 as usize];
            let face_n = (p1 - p0).cross(p2 - p0);
            accum_normals[i0 as usize] += face_n;
            accum_normals[i1 as usize] += face_n;
            accum_normals[i2 as usize] += face_n;
        }

        let sub = self.surface_mut(surface);
        let base_idx = sub.positions.len() as u32;
        for i in 0..dirs.len() {
            let d = dirs[i];
            let u = 0.5 + d.z.atan2(d.x) / TAU;
            let v = 0.5 - d.y.clamp(-1.0, 1.0).asin() / PI;
            let normal = accum_normals[i].normalize_or_zero();
            sub.push_vertex(positions[i], normal, [u, v], wind_weight, base_color);
        }
        for &[i0, i1, i2] in &tris {
            sub.indices
                .extend_from_slice(&[base_idx + i0, base_idx + i1, base_idx + i2]);
        }
    }

    /// Appends an axis-aligned beveled box centered at `center` with half-extents `half_extents`.
    pub fn push_box_beveled(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        half_extents: Vec3,
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        self.push_box_oriented(
            surface,
            center,
            half_extents,
            Quat::IDENTITY,
            color,
            wind_weight,
        );
    }

    /// Appends an oriented beveled box rotated by `rotation` around `center`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_box_oriented(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let hx = half_extents.x.max(0.001);
        let hy = half_extents.y.max(0.001);
        let hz = half_extents.z.max(0.001);
        let bevel = hx.min(hy).min(hz) * 0.08;
        let ix = (hx - bevel).max(0.0005);
        let iy = (hy - bevel).max(0.0005);
        let iz = (hz - bevel).max(0.0005);
        let xform = |lx: f32, ly: f32, lz: f32| center + rotation * Vec3::new(lx, ly, lz);
        let nform = |nx: f32, ny: f32, nz: f32| rotation * Vec3::new(nx, ny, nz);

        let uv = [0.0, 0.0, 1.0, 1.0];

        // Six main inset faces.
        for s in [-1.0_f32, 1.0_f32] {
            self.push_quad_outward(
                surface,
                xform(s * hx, -iy, -iz),
                xform(s * hx, -iy, iz),
                xform(s * hx, iy, iz),
                xform(s * hx, iy, -iz),
                nform(s, 0.0, 0.0),
                uv,
                color,
                wind_weight,
            );
            self.push_quad_outward(
                surface,
                xform(-ix, s * hy, -iz),
                xform(ix, s * hy, -iz),
                xform(ix, s * hy, iz),
                xform(-ix, s * hy, iz),
                nform(0.0, s, 0.0),
                uv,
                color,
                wind_weight,
            );
            self.push_quad_outward(
                surface,
                xform(-ix, -iy, s * hz),
                xform(ix, -iy, s * hz),
                xform(ix, iy, s * hz),
                xform(-ix, iy, s * hz),
                nform(0.0, 0.0, s),
                uv,
                color,
                wind_weight,
            );
        }

        // Twelve edge bevel strips.
        for sy in [-1.0_f32, 1.0_f32] {
            for sz in [-1.0_f32, 1.0_f32] {
                self.push_quad_outward(
                    surface,
                    xform(-ix, sy * hy, sz * iz),
                    xform(ix, sy * hy, sz * iz),
                    xform(ix, sy * iy, sz * hz),
                    xform(-ix, sy * iy, sz * hz),
                    nform(0.0, sy, sz),
                    uv,
                    color,
                    wind_weight,
                );
            }
        }
        for sx in [-1.0_f32, 1.0_f32] {
            for sz in [-1.0_f32, 1.0_f32] {
                self.push_quad_outward(
                    surface,
                    xform(sx * hx, -iy, sz * iz),
                    xform(sx * hx, iy, sz * iz),
                    xform(sx * ix, iy, sz * hz),
                    xform(sx * ix, -iy, sz * hz),
                    nform(sx, 0.0, sz),
                    uv,
                    color,
                    wind_weight,
                );
            }
        }
        for sx in [-1.0_f32, 1.0_f32] {
            for sy in [-1.0_f32, 1.0_f32] {
                self.push_quad_outward(
                    surface,
                    xform(sx * hx, sy * iy, -iz),
                    xform(sx * hx, sy * iy, iz),
                    xform(sx * ix, sy * hy, iz),
                    xform(sx * ix, sy * hy, -iz),
                    nform(sx, sy, 0.0),
                    uv,
                    color,
                    wind_weight,
                );
            }
        }

        // Eight corner bevel triangles.
        for sx in [-1.0_f32, 1.0_f32] {
            for sy in [-1.0_f32, 1.0_f32] {
                for sz in [-1.0_f32, 1.0_f32] {
                    self.push_tri_outward(
                        surface,
                        xform(sx * hx, sy * iy, sz * iz),
                        xform(sx * ix, sy * hy, sz * iz),
                        xform(sx * ix, sy * iy, sz * hz),
                        nform(sx, sy, sz),
                        [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
                        color,
                        wind_weight,
                    );
                }
            }
        }
    }

    /// Appends a closed triangular prism gable roof resting at `center.y` and rising by `height`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_prism_roof(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        half_x: f32,
        half_z: f32,
        height: f32,
        ridge_along_x: bool,
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let hx = half_x.max(0.01);
        let hz = half_z.max(0.01);
        let h = height.max(0.01);
        let b00 = Vec3::new(center.x - hx, center.y, center.z - hz);
        let b10 = Vec3::new(center.x + hx, center.y, center.z - hz);
        let b11 = Vec3::new(center.x + hx, center.y, center.z + hz);
        let b01 = Vec3::new(center.x - hx, center.y, center.z + hz);
        let uv = [0.0, 0.0, 1.0, 1.0];

        if ridge_along_x {
            let r_neg = Vec3::new(center.x - hx, center.y + h, center.z);
            let r_pos = Vec3::new(center.x + hx, center.y + h, center.z);
            self.push_quad_outward(
                surface,
                b01,
                b11,
                r_pos,
                r_neg,
                Vec3::new(0.0, hz, h),
                uv,
                color,
                wind_weight,
            );
            self.push_quad_outward(
                surface,
                b10,
                b00,
                r_neg,
                r_pos,
                Vec3::new(0.0, hz, -h),
                uv,
                color,
                wind_weight,
            );
            self.push_tri_outward(
                surface,
                b00,
                b01,
                r_neg,
                -Vec3::X,
                [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                color,
                wind_weight,
            );
            self.push_tri_outward(
                surface,
                b11,
                b10,
                r_pos,
                Vec3::X,
                [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                color,
                wind_weight,
            );
        } else {
            let r_neg = Vec3::new(center.x, center.y + h, center.z - hz);
            let r_pos = Vec3::new(center.x, center.y + h, center.z + hz);
            self.push_quad_outward(
                surface,
                b11,
                b10,
                r_neg,
                r_pos,
                Vec3::new(h, hx, 0.0),
                uv,
                color,
                wind_weight,
            );
            self.push_quad_outward(
                surface,
                b00,
                b01,
                r_pos,
                r_neg,
                Vec3::new(-h, hx, 0.0),
                uv,
                color,
                wind_weight,
            );
            self.push_tri_outward(
                surface,
                b10,
                b00,
                r_neg,
                -Vec3::Z,
                [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                color,
                wind_weight,
            );
            self.push_tri_outward(
                surface,
                b01,
                b11,
                r_pos,
                Vec3::Z,
                [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                color,
                wind_weight,
            );
        }

        self.push_quad_outward(
            surface,
            b00,
            b10,
            b11,
            b01,
            -Vec3::Y,
            uv,
            color,
            wind_weight,
        );
    }

    /// Appends a closed elliptical dome with flat bottom cap resting at `center.y`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_dome(
        &mut self,
        surface: ProceduralSurfaceKind,
        center: Vec3,
        radius_x: f32,
        radius_z: f32,
        height: f32,
        segments: usize,
        rings: usize,
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let rx = radius_x.max(0.01);
        let rz = radius_z.max(0.01);
        let h = height.max(0.01);
        let segs = segments.max(3);
        let rings = rings.max(2);

        let sub = self.surface_mut(surface);
        let mut ring_starts = Vec::with_capacity(rings);

        for r in 0..rings {
            let v_frac = r as f32 / rings as f32;
            let phi = v_frac * FRAC_PI_2;
            let (sin_p, cos_p) = phi.sin_cos();
            let ring_start = sub.positions.len() as u32;
            ring_starts.push(ring_start);

            for s in 0..=segs {
                let u_frac = s as f32 / segs as f32;
                let theta = if s == segs { 0.0 } else { u_frac * TAU };
                let (sin_t, cos_t) = theta.sin_cos();
                let pos = center + Vec3::new(cos_p * cos_t * rx, sin_p * h, cos_p * sin_t * rz);
                let normal = Vec3::new(
                    cos_p * cos_t * rz * h,
                    sin_p * rx * rz,
                    cos_p * sin_t * rx * h,
                )
                .normalize_or_zero();
                sub.push_vertex(pos, normal, [u_frac, 1.0 - v_frac], wind_weight, color);
            }
        }

        let apex = sub.push_vertex(
            center + Vec3::Y * h,
            Vec3::Y,
            [0.5, 0.0],
            wind_weight,
            color,
        );

        for r in 0..(rings - 1) {
            let r0 = ring_starts[r];
            let r1 = ring_starts[r + 1];
            for s in 0..segs as u32 {
                let a = r0 + s;
                let b = r0 + s + 1;
                let d = r1 + s;
                let c = r1 + s + 1;
                let p_a = Vec3::from_array(sub.positions[a as usize]);
                let p_b = Vec3::from_array(sub.positions[b as usize]);
                let p_d = Vec3::from_array(sub.positions[d as usize]);
                let out_hint = (p_a + p_b + p_d) / 3.0 - center;
                if (p_b - p_a).cross(p_d - p_a).dot(out_hint) >= 0.0 {
                    sub.indices.extend_from_slice(&[a, b, d, b, c, d]);
                } else {
                    sub.indices.extend_from_slice(&[a, d, b, b, d, c]);
                }
            }
        }

        let top_ring = ring_starts[rings - 1];
        for s in 0..segs as u32 {
            let a = top_ring + s;
            let b = top_ring + s + 1;
            let p_a = Vec3::from_array(sub.positions[a as usize]);
            let p_b = Vec3::from_array(sub.positions[b as usize]);
            let p_apex = Vec3::from_array(sub.positions[apex as usize]);
            if (p_b - p_a).cross(p_apex - p_a).dot(Vec3::Y) >= 0.0 {
                sub.indices.extend_from_slice(&[a, b, apex]);
            } else {
                sub.indices.extend_from_slice(&[a, apex, b]);
            }
        }

        // Flat bottom cap.
        let bottom_center = sub.push_vertex(center, -Vec3::Y, [0.5, 0.5], wind_weight, color);
        let mut cap_verts = Vec::with_capacity(segs + 1);
        for s in 0..=segs {
            let u_frac = s as f32 / segs as f32;
            let theta = if s == segs { 0.0 } else { u_frac * TAU };
            let (sin_t, cos_t) = theta.sin_cos();
            let pos = center + Vec3::new(cos_t * rx, 0.0, sin_t * rz);
            cap_verts.push(sub.push_vertex(
                pos,
                -Vec3::Y,
                [0.5 + cos_t * 0.5, 0.5 + sin_t * 0.5],
                wind_weight,
                color,
            ));
        }
        for s in 0..segs {
            let a = cap_verts[s];
            let b = cap_verts[s + 1];
            let p_a = Vec3::from_array(sub.positions[a as usize]);
            let p_b = Vec3::from_array(sub.positions[b as usize]);
            if (p_a - center).cross(p_b - center).dot(-Vec3::Y) >= 0.0 {
                sub.indices.extend_from_slice(&[bottom_center, a, b]);
            } else {
                sub.indices.extend_from_slice(&[bottom_center, b, a]);
            }
        }
    }

    /// Finalizes accumulated geometry into a [`ProcObjectMesh`] with exact AABB bounds.
    #[must_use]
    pub fn finish(self) -> ProcObjectMesh {
        let mut submeshes = Vec::new();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut has_verts = false;

        for sub in self.surfaces.into_values() {
            if sub.indices.is_empty() || sub.positions.is_empty() {
                continue;
            }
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

    pub(crate) fn finish_peek_vertex_count(&self, surface: ProceduralSurfaceKind) -> usize {
        self.surfaces.get(&surface).map_or(0, |s| s.positions.len())
    }

    pub(crate) fn edit_surface_vertices<F>(&mut self, surface: ProceduralSurfaceKind, f: F)
    where
        F: FnOnce(&mut ProcSubMesh),
    {
        f(self.surface_mut(surface));
    }

    fn surface_mut(&mut self, surface: ProceduralSurfaceKind) -> &mut ProcSubMesh {
        self.surfaces
            .entry(surface)
            .or_insert_with(|| ProcSubMesh::new(surface))
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad_outward(
        &mut self,
        surface: ProceduralSurfaceKind,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        outward_hint: Vec3,
        uv_rect: [f32; 4],
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let n_raw = (p1 - p0).cross(p2 - p0);
        if n_raw.dot(outward_hint) >= 0.0 {
            self.push_quad(surface, p0, p1, p2, p3, uv_rect, color, wind_weight);
        } else {
            self.push_quad(surface, p0, p3, p2, p1, uv_rect, color, wind_weight);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_tri_outward(
        &mut self,
        surface: ProceduralSurfaceKind,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        outward_hint: Vec3,
        uvs: [[f32; 2]; 3],
        color: [f32; 4],
        wind_weight: [f32; 2],
    ) {
        let n_raw = (p1 - p0).cross(p2 - p0);
        let flip = n_raw.dot(outward_hint) < 0.0;
        let normal = if flip { -n_raw } else { n_raw }.normalize_or_zero();
        let sub = self.surface_mut(surface);
        let i0 = sub.push_vertex(p0, normal, uvs[0], wind_weight, color);
        let i1 = sub.push_vertex(p1, normal, uvs[1], wind_weight, color);
        let i2 = sub.push_vertex(p2, normal, uvs[2], wind_weight, color);
        if flip {
            sub.indices.extend_from_slice(&[i0, i2, i1]);
        } else {
            sub.indices.extend_from_slice(&[i0, i1, i2]);
        }
    }
}

#[inline]
fn splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline]
fn smooth01(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
fn lattice_hash_01(ix: i64, iy: i64, iz: i64, seed: u64) -> f32 {
    let h = seed
        ^ (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (iy as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (iz as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    (splitmix64(h) >> 40) as f32 / ((1_u64 << 24) - 1) as f32
}

#[inline]
fn lerp_rgba(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn compute_curve_tangent(points: &[Vec3], i: usize) -> Vec3 {
    let last = points.len() - 1;
    let raw = if i == 0 {
        points[1] - points[0]
    } else if i == last {
        points[last] - points[last - 1]
    } else {
        let avg = points[i + 1] - points[i - 1];
        if avg.length_squared() > 1e-8 {
            avg
        } else {
            points[i + 1] - points[i]
        }
    };
    let t = raw.normalize_or_zero();
    if t.length_squared() > 1e-6 {
        t
    } else {
        Vec3::Y
    }
}

fn initial_frame(tangent: Vec3) -> (Vec3, Vec3) {
    let ref_up = if tangent.y.abs() > 0.9 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let n = ref_up.cross(tangent).normalize_or_zero();
    let n = if n.length_squared() > 1e-6 {
        n
    } else {
        Vec3::X
    };
    let b = tangent.cross(n).normalize_or_zero();
    (n, b)
}

fn advance_frame(prev_t: Vec3, curr_t: Vec3, prev_n: Vec3) -> (Vec3, Vec3) {
    let rot = Quat::from_rotation_arc(prev_t, curr_t);
    let mut n = rot * prev_n;
    n -= curr_t * n.dot(curr_t);
    let n = if n.length_squared() > 1e-8 {
        n.normalize()
    } else {
        initial_frame(curr_t).0
    };
    let b = curr_t.cross(n).normalize_or_zero();
    (n, b)
}

fn base_icosahedron() -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let raw = [
        Vec3::new(-1.0, phi, 0.0),
        Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0),
        Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi),
        Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi),
        Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0),
        Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0),
        Vec3::new(-phi, 0.0, 1.0),
    ];
    let dirs: Vec<Vec3> = raw.into_iter().map(Vec3::normalize).collect();
    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for tri in &mut tris {
        let v0 = dirs[tri[0] as usize];
        let v1 = dirs[tri[1] as usize];
        let v2 = dirs[tri[2] as usize];
        if (v1 - v0).cross(v2 - v0).dot(v0 + v1 + v2) < 0.0 {
            tri.swap(1, 2);
        }
    }
    (dirs, tris)
}

fn subdivide_icosahedron(dirs: &mut Vec<Vec3>, tris: &mut Vec<[u32; 3]>) {
    let mut midpoint_cache: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut next_tris = Vec::with_capacity(tris.len() * 4);

    let mut midpoint = |a: u32, b: u32| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        if let Some(&idx) = midpoint_cache.get(&key) {
            return idx;
        }
        let m = (dirs[a as usize] + dirs[b as usize]).normalize_or_zero();
        let idx = dirs.len() as u32;
        dirs.push(m);
        midpoint_cache.insert(key, idx);
        idx
    };

    for &[i0, i1, i2] in tris.iter() {
        let m01 = midpoint(i0, i1);
        let m12 = midpoint(i1, i2);
        let m20 = midpoint(i2, i0);
        next_tris.push([i0, m01, m20]);
        next_tris.push([i1, m12, m01]);
        next_tris.push([i2, m20, m12]);
        next_tris.push([m01, m12, m20]);
    }
    *tris = next_tris;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_mesh(mesh: &ProcObjectMesh, label: &str) {
        assert!(!mesh.is_empty(), "{label}: mesh must not be empty");
        assert!(
            mesh.triangle_count() > 0,
            "{label}: triangle_count must be > 0"
        );
        for axis in 0..3 {
            assert!(
                mesh.bounds_min[axis].is_finite()
                    && mesh.bounds_max[axis].is_finite()
                    && mesh.bounds_min[axis] <= mesh.bounds_max[axis],
                "{label}: invalid bounds on axis {axis}: {:?}..{:?}",
                mesh.bounds_min,
                mesh.bounds_max
            );
        }
        for sub in &mesh.submeshes {
            let n = sub.positions.len();
            assert_eq!(sub.normals.len(), n, "{label}: normal count mismatch");
            assert_eq!(sub.uvs.len(), n, "{label}: uv count mismatch");
            assert_eq!(sub.wind_weights.len(), n, "{label}: wind count mismatch");
            assert_eq!(sub.colors.len(), n, "{label}: color count mismatch");
            assert_eq!(sub.indices.len() % 3, 0, "{label}: indices multiple of 3");
            for &idx in &sub.indices {
                assert!(
                    (idx as usize) < n,
                    "{label}: index {idx} out of bounds ({n})"
                );
            }
            for i in 0..n {
                assert!(
                    sub.positions[i].iter().all(|v| v.is_finite()),
                    "{label}: non-finite position at {i}"
                );
                assert!(
                    sub.normals[i].iter().all(|v| v.is_finite()),
                    "{label}: non-finite normal at {i}"
                );
            }
        }
    }

    #[test]
    fn test_mesh_builder_primitives_produce_valid_indices_and_bounds() {
        let mut tube = MeshBuilder::new();
        tube.push_parallel_transport_tube(
            ProceduralSurfaceKind::PrimaryBody,
            &[
                Vec3::ZERO,
                Vec3::new(0.2, 1.0, 0.1),
                Vec3::new(0.4, 2.0, -0.2),
            ],
            &[0.3, 0.2, 0.1],
            8,
            1.0,
            |t, _| [0.4 + 0.1 * t, 0.3, 0.2, 1.0],
            |t, p| [t, p.y],
            true,
            true,
        );

        let mut loft = MeshBuilder::new();
        loft.push_parallel_transport_loft(
            ProceduralSurfaceKind::ActorPrimary,
            &[
                LoftStation {
                    pos: Vec3::ZERO,
                    rx: 0.25,
                    rz: 0.18,
                    cloth_weight: 0.0,
                    ao: 0.8,
                },
                LoftStation {
                    pos: Vec3::new(0.0, 0.6, 0.0),
                    rx: 0.30,
                    rz: 0.22,
                    cloth_weight: 0.2,
                    ao: 1.0,
                },
                LoftStation {
                    pos: Vec3::new(0.0, 1.1, 0.05),
                    rx: 0.16,
                    rz: 0.14,
                    cloth_weight: 0.0,
                    ao: 0.95,
                },
            ],
            10,
            [0.7, 0.6, 0.5, 1.0],
            0.5,
            true,
            true,
        );

        let mut quad = MeshBuilder::new();
        quad.push_quad(
            ProceduralSurfaceKind::Glazing,
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
            [0.0, 0.0, 1.0, 1.0],
            [0.8, 0.9, 1.0, 1.0],
            [0.0, 0.0],
        );

        let mut cards0 = MeshBuilder::new();
        cards0.push_pitched_cluster_cards(
            ProceduralSurfaceKind::Foliage,
            Vec3::new(0.0, 3.0, 0.0),
            1.2,
            [0.0, 0.0, 0.5, 0.5],
            Vec3::new(0.0, 2.5, 0.0),
            [0.2, 0.4, 0.15, 1.0],
            [0.35, 0.6, 0.2, 1.0],
            [0.5, 0.25],
            ProcLod::Lod0,
            7,
        );

        let mut cards1 = MeshBuilder::new();
        cards1.push_pitched_cluster_cards(
            ProceduralSurfaceKind::Foliage,
            Vec3::new(0.0, 3.0, 0.0),
            1.2,
            [0.0, 0.0, 0.5, 0.5],
            Vec3::new(0.0, 2.5, 0.0),
            [0.2, 0.4, 0.15, 1.0],
            [0.35, 0.6, 0.2, 1.0],
            [0.5, 0.25],
            ProcLod::Lod1,
            7,
        );

        let mut ico = MeshBuilder::new();
        ico.push_icosphere_blob(
            ProceduralSurfaceKind::PrimaryBody,
            Vec3::new(0.0, 0.5, 0.0),
            0.9,
            0.75,
            2,
            0.2,
            19,
            [0.5, 0.5, 0.5, 1.0],
            [0.0, 0.0],
        );

        let mut boxed = MeshBuilder::new();
        boxed.push_box_beveled(
            ProceduralSurfaceKind::StructuralWall,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.5, 1.0, 1.2),
            [0.6, 0.55, 0.45, 1.0],
            [0.0, 0.0],
        );

        let mut roof_x = MeshBuilder::new();
        roof_x.push_prism_roof(
            ProceduralSurfaceKind::Roof,
            Vec3::new(0.0, 2.0, 0.0),
            2.0,
            1.5,
            1.2,
            true,
            [0.4, 0.25, 0.2, 1.0],
            [0.0, 0.0],
        );

        let mut roof_z = MeshBuilder::new();
        roof_z.push_prism_roof(
            ProceduralSurfaceKind::Roof,
            Vec3::new(0.0, 2.0, 0.0),
            2.0,
            1.5,
            1.2,
            false,
            [0.4, 0.25, 0.2, 1.0],
            [0.0, 0.0],
        );

        let mut dome = MeshBuilder::new();
        dome.push_dome(
            ProceduralSurfaceKind::Roof,
            Vec3::new(0.0, 2.0, 0.0),
            1.8,
            1.4,
            1.5,
            12,
            5,
            [0.35, 0.4, 0.45, 1.0],
            [0.0, 0.0],
        );

        let cases = [
            ("tube", tube.finish()),
            ("loft", loft.finish()),
            ("quad", quad.finish()),
            ("cards_lod0", cards0.finish()),
            ("cards_lod1", cards1.finish()),
            ("icosphere", ico.finish()),
            ("box_beveled", boxed.finish()),
            ("prism_roof_x", roof_x.finish()),
            ("prism_roof_z", roof_z.finish()),
            ("dome", dome.finish()),
        ];

        for (label, mesh) in &cases {
            assert_valid_mesh(mesh, label);
        }
        assert!(cases[3].1.triangle_count() > cases[4].1.triangle_count());
        assert_eq!(MeshBuilder::new().finish().bounds_min, [0.0; 3]);
        assert!(MeshBuilder::new().finish().is_empty());
    }

    #[test]
    fn test_parallel_transport_tube_has_zero_ring_twist_on_3d_curve() {
        let steps = 16_usize;
        let sides = 8_usize;
        let stride = sides + 1;
        let radius = 2.0_f32;
        let points: Vec<Vec3> = (0..steps)
            .map(|i| {
                let t = i as f32 / (steps - 1) as f32;
                let angle = t * FRAC_PI_2;
                Vec3::new(angle.sin() * radius, t * 1.4, (1.0 - angle.cos()) * radius)
            })
            .collect();
        let radii = vec![0.15_f32; steps];

        let mut builder = MeshBuilder::new();
        builder.push_parallel_transport_tube(
            ProceduralSurfaceKind::PrimaryBody,
            &points,
            &radii,
            sides,
            1.0,
            |_, _| [1.0, 1.0, 1.0, 1.0],
            |t, _| [t, 0.0],
            false,
            false,
        );
        let mesh = builder.finish();
        let sub = mesh
            .submeshes
            .first()
            .unwrap_or_else(|| panic!("expected tube submesh"));
        assert_eq!(sub.positions.len(), steps * stride);

        for i in 1..steps {
            for s in 0..=sides {
                let prev_idx = (i - 1) * stride + s;
                let curr_idx = i * stride + s;
                let prev_n = Vec3::from_array(sub.normals[prev_idx]);
                let curr_n = Vec3::from_array(sub.normals[curr_idx]);
                let dot = curr_n.dot(prev_n);
                assert!(
                    dot > 0.85,
                    "ring {i} vert {s}: adjacent normals twisted (dot = {dot})"
                );
                assert!(
                    sub.uvs[curr_idx][1] >= sub.uvs[prev_idx][1],
                    "ring {i} vert {s}: V coordinate decreased ({} < {})",
                    sub.uvs[curr_idx][1],
                    sub.uvs[prev_idx][1]
                );
            }
        }
    }
}
