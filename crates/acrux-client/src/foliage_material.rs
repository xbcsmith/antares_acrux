// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Connected-skeleton foliage wind material, procedural leaf atlas generator,
//! and tree rendering settings for Bevy 0.20.1.

use crate::wind::WindFieldShaderUniform;
use acrux_domain::areas::TreeConfig;
use acrux_domain::procedural::LeafCardPattern;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use std::collections::VecDeque;

/// Embedded handle for `assets/shaders/foliage_wind.wesl`.
pub const FOLIAGE_WIND_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("b39e41d2-68c0-4a57-8e23-1d9054f7a8c1");

/// Embedded WESL virtual asset path for [`FOLIAGE_WIND_SHADER_HANDLE`].
pub const FOLIAGE_WIND_SHADER_PATH: &str = "embedded://acrux_client/foliage_wind.wesl";

/// Raw foliage wind shader source embedded at compile time.
pub const FOLIAGE_WIND_SHADER_SOURCE: &str = include_str!("../assets/shaders/foliage_wind.wesl");

/// Width of the procedural leaf cutout atlas in texels.
pub const LEAF_ATLAS_WIDTH: u32 = 512;

/// Height of the procedural leaf cutout atlas in texels.
pub const LEAF_ATLAS_HEIGHT: u32 = 256;

/// Width of one cell in the `3x2` leaf atlas grid.
pub const LEAF_ATLAS_CELL_W: u32 = 170;

/// Height of one cell in the `3x2` leaf atlas grid.
pub const LEAF_ATLAS_CELL_H: u32 = 128;

/// UV inset in texels applied to each leaf atlas cell to avoid cross-cell bleed.
pub const LEAF_ATLAS_INSET_TEXELS: f32 = 2.0;

/// Complete PBR foliage material combining [`StandardMaterial`] and [`FoliageWindExtension`].
pub type FoliageWindMaterial = ExtendedMaterial<StandardMaterial, FoliageWindExtension>;

/// Main-world resource mirroring [`TreeConfig`] for the active area.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct TreeSettings {
    /// Enables or disables procedural tree and shrub spawning for this area.
    pub enabled: bool,
    /// Multiplier for low-frequency trunk and limb wind bend.
    pub trunk_sway_scale: f32,
    /// Multiplier for high-frequency leaf card flutter.
    pub leaf_flutter_scale: f32,
    /// Area canopy RGBA tint multiplier.
    pub canopy_tint: [f32; 4],
    /// Backlit foliage subsurface sun translucency.
    pub sun_translucency: f32,
    /// Interior crown ambient occlusion strength.
    pub crown_ao_strength: f32,
    /// Chebyshev chunk distance at or beyond which `Lod1` is used.
    pub lod1_distance_chunks: u32,
    /// Whether procedural trees cast shadows.
    pub cast_shadows: bool,
    /// Alpha-cutout threshold for leaf card materials.
    pub alpha_cutoff: f32,
}

impl Default for TreeSettings {
    fn default() -> Self {
        let cfg = TreeConfig::default();
        Self {
            enabled: cfg.enabled,
            trunk_sway_scale: cfg.trunk_sway_scale,
            leaf_flutter_scale: cfg.leaf_flutter_scale,
            canopy_tint: cfg.canopy_tint,
            sun_translucency: cfg.sun_translucency,
            crown_ao_strength: cfg.crown_ao_strength,
            lod1_distance_chunks: cfg.lod1_distance_chunks,
            cast_shadows: cfg.cast_shadows,
            alpha_cutoff: cfg.alpha_cutoff,
        }
    }
}

impl TreeSettings {
    /// Applies all fields from an area's [`TreeConfig`].
    pub fn apply_tree_config(&mut self, config: &TreeConfig) {
        self.enabled = config.enabled;
        self.trunk_sway_scale = config.trunk_sway_scale.clamp(0.0, 3.0);
        self.leaf_flutter_scale = config.leaf_flutter_scale.clamp(0.0, 3.0);
        self.canopy_tint = config.canopy_tint;
        self.sun_translucency = config.sun_translucency.clamp(0.0, 1.0);
        self.crown_ao_strength = config.crown_ao_strength.clamp(0.0, 1.0);
        self.lod1_distance_chunks = config.lod1_distance_chunks.max(1);
        self.cast_shadows = config.cast_shadows;
        self.alpha_cutoff = config.alpha_cutoff.clamp(0.05, 0.95);
    }

    /// Disables procedural tree rendering settings (used for indoor areas).
    pub fn disable(&mut self) {
        self.enabled = false;
    }
}

/// 80-byte GPU uniform buffer uploaded to `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`.
#[derive(ShaderType, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct FoliageWindUniform {
    /// Shared wind field parameters (bytes `0..32`).
    pub wind: WindFieldShaderUniform,
    /// Packed controls: `(trunk_sway_scale, leaf_flutter_scale, sun_translucency, crown_ao_strength)` (bytes `32..48`).
    pub foliage_params: Vec4,
    /// Linear canopy tint multiplier RGBA (bytes `48..64`).
    pub canopy_tint: Vec4,
    /// Linear HDR foliage emissive tint RGBA (bytes `64..80`).
    pub emissive_tint: Vec4,
}

impl Default for FoliageWindUniform {
    fn default() -> Self {
        let cfg = TreeConfig::default();
        Self {
            wind: WindFieldShaderUniform::default(),
            foliage_params: Vec4::new(
                cfg.trunk_sway_scale,
                cfg.leaf_flutter_scale,
                cfg.sun_translucency,
                cfg.crown_ao_strength,
            ),
            canopy_tint: Vec4::ONE,
            emissive_tint: Vec4::ZERO,
        }
    }
}

/// Bevy [`MaterialExtension`] driving cohesive trunk/limb sway, leaf flutter,
/// unflipped canopy normals, and backlit sun translucency.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct FoliageWindExtension {
    /// Packed wind, sway, translucency, AO, and tint uniform.
    #[uniform(100)]
    pub params: FoliageWindUniform,
}

impl MaterialExtension for FoliageWindExtension {
    fn vertex_shader() -> ShaderRef {
        FOLIAGE_WIND_SHADER_HANDLE.into()
    }

    fn fragment_shader() -> ShaderRef {
        FOLIAGE_WIND_SHADER_HANDLE.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        FOLIAGE_WIND_SHADER_HANDLE.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        FOLIAGE_WIND_SHADER_HANDLE.into()
    }
}

/// Returns the `(col, row)` atlas grid slot for a [`LeafCardPattern`], or `None` for [`LeafCardPattern::None`].
#[must_use]
pub const fn leaf_atlas_cell(pattern: LeafCardPattern) -> Option<(u32, u32)> {
    match pattern {
        LeafCardPattern::BroadCluster => Some((0, 0)),
        LeafCardPattern::NeedleSpray => Some((1, 0)),
        LeafCardPattern::SerratedSprig => Some((2, 0)),
        LeafCardPattern::HangingCurtain => Some((0, 1)),
        LeafCardPattern::PodCluster => Some((1, 1)),
        LeafCardPattern::SculptedBlob => Some((2, 1)),
        LeafCardPattern::None => None,
    }
}

/// Returns the normalized UV sub-rectangle `[u_min, v_min, u_max, v_max]` for `pattern`
/// inside the `512x256` leaf atlas with a `2.0`-texel inset.
///
/// # Examples
///
/// ```
/// use acrux_client::foliage_material::leaf_atlas_uv_rect;
/// use acrux_domain::procedural::LeafCardPattern;
///
/// let rect = leaf_atlas_uv_rect(LeafCardPattern::BroadCluster);
/// assert!(rect[0] > 0.0 && rect[1] > 0.0);
/// assert!(rect[2] > rect[0] && rect[3] > rect[1]);
/// assert_eq!(leaf_atlas_uv_rect(LeafCardPattern::None), [0.0; 4]);
/// ```
#[must_use]
pub fn leaf_atlas_uv_rect(pattern: LeafCardPattern) -> [f32; 4] {
    let Some((col, row)) = leaf_atlas_cell(pattern) else {
        return [0.0; 4];
    };
    let w = LEAF_ATLAS_WIDTH as f32;
    let h = LEAF_ATLAS_HEIGHT as f32;
    let cw = LEAF_ATLAS_CELL_W as f32;
    let ch = LEAF_ATLAS_CELL_H as f32;
    let u0 = (col as f32 * cw + LEAF_ATLAS_INSET_TEXELS) / w;
    let v0 = (row as f32 * ch + LEAF_ATLAS_INSET_TEXELS) / h;
    let u1 = ((col + 1) as f32 * cw - LEAF_ATLAS_INSET_TEXELS) / w;
    let v1 = ((row + 1) as f32 * ch - LEAF_ATLAS_INSET_TEXELS) / h;
    [u0, v0, u1, v1]
}

/// Builds the procedural `512x256` RGBA8 leaf cutout atlas [`Image`].
///
/// Organizes six `170x128` cells in a `3x2` grid:
/// - `(0, 0)`: [`LeafCardPattern::BroadCluster`]
/// - `(1, 0)`: [`LeafCardPattern::NeedleSpray`]
/// - `(2, 0)`: [`LeafCardPattern::SerratedSprig`]
/// - `(0, 1)`: [`LeafCardPattern::HangingCurtain`]
/// - `(1, 1)`: [`LeafCardPattern::PodCluster`]
/// - `(2, 1)`: opaque white cell for [`LeafCardPattern::SculptedBlob`]
///
/// Every sprig cell draws `12..=28` distinct radiating leaves, needles, or pods
/// along a central twig petiole with midrib highlights, `+-12%` per-leaf value
/// variation, SDF anti-aliased alpha edges, and nearest-opaque RGB dilation
/// into transparent texels so mipmaps never bleed dark fringes.
#[must_use]
pub fn build_leaf_atlas_image() -> Image {
    let mut pixels = vec![0_u8; (LEAF_ATLAS_WIDTH * LEAF_ATLAS_HEIGHT * 4) as usize];

    rasterize_broad_cluster(&mut pixels, 0, 0);
    rasterize_needle_spray(&mut pixels, 1, 0);
    rasterize_serrated_sprig(&mut pixels, 2, 0);
    rasterize_hanging_curtain(&mut pixels, 0, 1);
    rasterize_pod_cluster(&mut pixels, 1, 1);
    fill_opaque_white_cell(&mut pixels, 2, 1);

    for (col, row) in [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1)] {
        dilate_cell_rgb(&mut pixels, col, row);
    }

    let mut image = Image::new(
        Extent3d {
            width: LEAF_ATLAS_WIDTH,
            height: LEAF_ATLAS_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Writes one RGBA pixel into the atlas buffer if in bounds.
#[inline]
fn blend_pixel(pixels: &mut [u8], gx: u32, gy: u32, val: f32, alpha: f32) {
    let a_new = alpha.clamp(0.0, 1.0);
    if a_new <= 0.001 || gx >= LEAF_ATLAS_WIDTH || gy >= LEAF_ATLAS_HEIGHT {
        return;
    }
    let idx = ((gy * LEAF_ATLAS_WIDTH + gx) * 4) as usize;
    let a_old = f32::from(pixels[idx + 3]) / 255.0;
    let lum = (val.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a_new >= a_old {
        pixels[idx] = lum;
        pixels[idx + 1] = lum;
        pixels[idx + 2] = lum;
        pixels[idx + 3] = (a_new * 255.0).round() as u8;
    }
}

/// Deterministic hash in `[-1.0, 1.0]` for per-leaf value variation.
#[inline]
fn signed_hash(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Signed distance from point `p` to segment `(a, b)`.
#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> (f32, f32) {
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq > 1e-6 {
        (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = px - (ax + abx * t);
    let dy = py - (ay + aby * t);
    (dx.hypot(dy), t)
}

/// Draws a twig petiole segment into cell `(col, row)`.
fn draw_twig(
    pixels: &mut [u8],
    col: u32,
    row: u32,
    start: [f32; 2],
    end: [f32; 2],
    radii: [f32; 2],
) {
    let ox = col * LEAF_ATLAS_CELL_W;
    let oy = row * LEAF_ATLAS_CELL_H;
    for ly in 3..(LEAF_ATLAS_CELL_H - 3) {
        for lx in 3..(LEAF_ATLAS_CELL_W - 3) {
            let (dist, t) = sd_segment(
                lx as f32 + 0.5,
                ly as f32 + 0.5,
                start[0],
                start[1],
                end[0],
                end[1],
            );
            let r = radii[0] + (radii[1] - radii[0]) * t;
            let sdf = dist - r;
            let alpha = (1.0 - (sdf + 0.5).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            if alpha > 0.01 {
                let shade = 0.62 + 0.08 * t;
                blend_pixel(pixels, ox + lx, oy + ly, shade, alpha);
            }
        }
    }
}

/// Draws a single leaf blade oriented from base `(bx, by)` along `angle` with midrib highlight.
#[allow(clippy::too_many_arguments)]
fn draw_leaf(
    pixels: &mut [u8],
    col: u32,
    row: u32,
    bx: f32,
    by: f32,
    angle: f32,
    length: f32,
    half_width: f32,
    serration: f32,
    value_mult: f32,
) {
    let ox = col * LEAF_ATLAS_CELL_W;
    let oy = row * LEAF_ATLAS_CELL_H;
    let (sin_a, cos_a) = angle.sin_cos();
    let pad = (length + half_width + 4.0).ceil() as i32;
    let min_x = ((bx as i32) - pad).max(3);
    let max_x = ((bx as i32) + pad).min((LEAF_ATLAS_CELL_W - 4) as i32);
    let min_y = ((by as i32) - pad).max(3);
    let max_y = ((by as i32) + pad).min((LEAF_ATLAS_CELL_H - 4) as i32);

    for ly in min_y..=max_y {
        for lx in min_x..=max_x {
            let dx = lx as f32 + 0.5 - bx;
            let dy = ly as f32 + 0.5 - by;
            let u = dx * cos_a + dy * sin_a;
            let v = -dx * sin_a + dy * cos_a;
            let t = u / length;
            if !(-0.08..=1.08).contains(&t) {
                continue;
            }
            let tc = t.clamp(0.0, 1.0);
            let profile = (tc * std::f32::consts::PI).sin().powf(0.65) * (1.0 - 0.18 * tc);
            let tooth = if serration > 0.0 {
                1.0 + serration * (tc * 22.0).sin()
            } else {
                1.0
            };
            let local_w = half_width * profile * tooth;
            let tip_excess = if t < 0.0 {
                -t * length
            } else if t > 1.0 {
                (t - 1.0) * length
            } else {
                0.0
            };
            let sdf = (v.abs() - local_w).hypot(tip_excess)
                * if v.abs() <= local_w && tip_excess == 0.0 {
                    -1.0
                } else {
                    1.0
                };
            let alpha = (1.0 - (sdf + 0.5).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            if alpha > 0.01 {
                let edge_t = (v.abs() / local_w.max(0.5)).clamp(0.0, 1.0);
                let midrib = (1.0 - (v.abs() / 1.4).clamp(0.0, 1.0)) * 0.12 * (1.0 - tc * 0.45);
                let tip_lift = tc * 0.10;
                let base_val = (0.80 + tip_lift - edge_t * 0.06 + midrib) * value_mult;
                blend_pixel(pixels, ox + lx as u32, oy + ly as u32, base_val, alpha);
            }
        }
    }
}

/// `(0, 0)`: `BroadCluster` with 18 radiating broadleaf leaves on a forked twig.
fn rasterize_broad_cluster(pixels: &mut [u8], col: u32, row: u32) {
    let cx = LEAF_ATLAS_CELL_W as f32 * 0.5;
    let base_y = LEAF_ATLAS_CELL_H as f32 - 14.0;
    draw_twig(pixels, col, row, [cx, base_y], [cx, 32.0], [2.6, 1.1]);
    draw_twig(pixels, col, row, [cx, 78.0], [cx - 32.0, 48.0], [1.7, 0.9]);
    draw_twig(pixels, col, row, [cx, 72.0], [cx + 32.0, 46.0], [1.7, 0.9]);

    for i in 0..18_u32 {
        let frac = i as f32 / 17.0;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let (bx, by, angle) = match i {
            0..=5 => (
                cx + side * (4.0 + frac * 10.0),
                96.0 - i as f32 * 10.0,
                -std::f32::consts::FRAC_PI_2 + side * (0.78 - frac * 0.35),
            ),
            6..=11 => {
                let k = (i - 6) as f32 / 5.0;
                (
                    cx - 12.0 - k * 24.0,
                    72.0 - k * 24.0,
                    -std::f32::consts::FRAC_PI_2 - 0.55 + side * 0.45,
                )
            }
            _ => {
                let k = (i - 12) as f32 / 5.0;
                (
                    cx + 12.0 + k * 24.0,
                    68.0 - k * 24.0,
                    -std::f32::consts::FRAC_PI_2 + 0.55 + side * 0.45,
                )
            }
        };
        let value_mult = 1.0 + signed_hash(i + 101) * 0.12;
        let len = 24.0 + (signed_hash(i + 201) * 0.5 + 0.5) * 11.0;
        let hw = 9.0 + (signed_hash(i + 301) * 0.5 + 0.5) * 4.0;
        draw_leaf(pixels, col, row, bx, by, angle, len, hw, 0.0, value_mult);
    }
}

/// `(1, 0)`: `NeedleSpray` with 26 crisp radiating conifer needles.
fn rasterize_needle_spray(pixels: &mut [u8], col: u32, row: u32) {
    let cx = LEAF_ATLAS_CELL_W as f32 * 0.5;
    draw_twig(
        pixels,
        col,
        row,
        [cx, LEAF_ATLAS_CELL_H as f32 - 12.0],
        [cx, 24.0],
        [2.2, 0.9],
    );

    for i in 0..26_u32 {
        let t = i as f32 / 25.0;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let by = (LEAF_ATLAS_CELL_H as f32 - 22.0) - t * 82.0;
        let spread = 1.15 - t * 0.72;
        let angle = -std::f32::consts::FRAC_PI_2 + side * spread + signed_hash(i + 401) * 0.12;
        let len = 34.0 - t * 14.0 + signed_hash(i + 501) * 4.0;
        let value_mult = 1.0 + signed_hash(i + 601) * 0.12;
        draw_leaf(pixels, col, row, cx, by, angle, len, 2.8, 0.0, value_mult);
    }
}

/// `(2, 0)`: `SerratedSprig` with 16 serrated alternating leaflets along a rachis.
fn rasterize_serrated_sprig(pixels: &mut [u8], col: u32, row: u32) {
    let cx = LEAF_ATLAS_CELL_W as f32 * 0.5;
    draw_twig(
        pixels,
        col,
        row,
        [cx, LEAF_ATLAS_CELL_H as f32 - 10.0],
        [cx, 18.0],
        [2.0, 0.8],
    );

    for i in 0..16_u32 {
        let t = i as f32 / 15.0;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let by = (LEAF_ATLAS_CELL_H as f32 - 20.0) - t * 86.0;
        let angle = -std::f32::consts::FRAC_PI_2 + side * (1.05 - t * 0.58);
        let len = 36.0 * (1.0 - t * 0.42) + signed_hash(i + 701) * 3.0;
        let hw = 8.2 * (1.0 - t * 0.35);
        let value_mult = 1.0 + signed_hash(i + 801) * 0.12;
        draw_leaf(pixels, col, row, cx, by, angle, len, hw, 0.18, value_mult);
    }
}

/// `(0, 1)`: `HangingCurtain` with 20 drooping elongated leaves hanging downward.
fn rasterize_hanging_curtain(pixels: &mut [u8], col: u32, row: u32) {
    let cx = LEAF_ATLAS_CELL_W as f32 * 0.5;
    draw_twig(
        pixels,
        col,
        row,
        [22.0, 18.0],
        [cx + 62.0, 18.0],
        [2.0, 1.4],
    );

    for s in 0..5_u32 {
        let sx = 34.0 + s as f32 * 25.5;
        let strand_len = 86.0 + signed_hash(s + 901) * 14.0;
        draw_twig(
            pixels,
            col,
            row,
            [sx, 18.0],
            [sx, 18.0 + strand_len],
            [1.1, 0.6],
        );
        for k in 0..4_u32 {
            let idx = s * 4 + k;
            let side = if idx % 2 == 0 { -1.0 } else { 1.0 };
            let by = 28.0 + k as f32 * (strand_len * 0.22);
            let angle = std::f32::consts::FRAC_PI_2 + side * (0.28 + signed_hash(idx + 1001) * 0.1);
            let value_mult = 1.0 + signed_hash(idx + 1101) * 0.12;
            draw_leaf(pixels, col, row, sx, by, angle, 24.0, 5.2, 0.0, value_mult);
        }
    }
}

/// `(1, 1)`: `PodCluster` with 14 rounded seed pods clustered around forked twigs.
fn rasterize_pod_cluster(pixels: &mut [u8], col: u32, row: u32) {
    let cx = LEAF_ATLAS_CELL_W as f32 * 0.5;
    let cy = LEAF_ATLAS_CELL_H as f32 * 0.56;
    draw_twig(
        pixels,
        col,
        row,
        [cx, LEAF_ATLAS_CELL_H as f32 - 12.0],
        [cx, cy - 18.0],
        [2.5, 1.2],
    );
    draw_twig(
        pixels,
        col,
        row,
        [cx, cy + 8.0],
        [cx - 28.0, cy - 16.0],
        [1.6, 0.9],
    );
    draw_twig(
        pixels,
        col,
        row,
        [cx, cy + 8.0],
        [cx + 28.0, cy - 16.0],
        [1.6, 0.9],
    );

    for i in 0..14_u32 {
        let theta = i as f32 * 2.399_963_2;
        let radius = 8.0 + (i as f32 / 13.0).sqrt() * 28.0;
        let bx = cx + theta.cos() * radius * 0.72;
        let by = cy + theta.sin() * radius * 0.62;
        let angle = theta + signed_hash(i + 1201) * 0.25;
        let value_mult = 1.0 + signed_hash(i + 1301) * 0.12;
        draw_leaf(pixels, col, row, bx, by, angle, 22.0, 10.5, 0.0, value_mult);
    }
}

/// `(2, 1)`: Opaque white cell reserved for [`LeafCardPattern::SculptedBlob`].
fn fill_opaque_white_cell(pixels: &mut [u8], col: u32, row: u32) {
    let x0 = col * LEAF_ATLAS_CELL_W;
    let y0 = row * LEAF_ATLAS_CELL_H;
    let x1 = (x0 + LEAF_ATLAS_CELL_W).min(LEAF_ATLAS_WIDTH);
    let y1 = (y0 + LEAF_ATLAS_CELL_H).min(LEAF_ATLAS_HEIGHT);
    for gy in y0..y1 {
        for gx in x0..x1 {
            let idx = ((gy * LEAF_ATLAS_WIDTH + gx) * 4) as usize;
            pixels[idx] = 255;
            pixels[idx + 1] = 255;
            pixels[idx + 2] = 255;
            pixels[idx + 3] = 255;
        }
    }
}

/// Exact BFS nearest-opaque RGB dilation within cell `(col, row)`, preserving `alpha == 0`.
fn dilate_cell_rgb(pixels: &mut [u8], col: u32, row: u32) {
    let x0 = col * LEAF_ATLAS_CELL_W;
    let y0 = row * LEAF_ATLAS_CELL_H;
    let cw = LEAF_ATLAS_CELL_W as usize;
    let ch = LEAF_ATLAS_CELL_H as usize;
    let mut visited = vec![false; cw * ch];
    let mut queue: VecDeque<(u32, u32)> = VecDeque::new();

    for ly in 0..LEAF_ATLAS_CELL_H {
        for lx in 0..LEAF_ATLAS_CELL_W {
            let idx = (((y0 + ly) * LEAF_ATLAS_WIDTH + (x0 + lx)) * 4) as usize;
            if pixels[idx + 3] > 0 {
                visited[ly as usize * cw + lx as usize] = true;
                queue.push_back((lx, ly));
            }
        }
    }

    while let Some((lx, ly)) = queue.pop_front() {
        let src_idx = (((y0 + ly) * LEAF_ATLAS_WIDTH + (x0 + lx)) * 4) as usize;
        let r = pixels[src_idx];
        let g = pixels[src_idx + 1];
        let b = pixels[src_idx + 2];

        for (dx, dy) in [(-1_i32, 0), (1, 0), (0, -1_i32), (0, 1)] {
            let nx = lx as i32 + dx;
            let ny = ly as i32 + dy;
            if nx < 0 || ny < 0 || nx >= cw as i32 || ny >= ch as i32 {
                continue;
            }
            let nux = nx as u32;
            let nuy = ny as u32;
            let v_idx = nuy as usize * cw + nux as usize;
            if visited[v_idx] {
                continue;
            }
            visited[v_idx] = true;
            let dst_idx = (((y0 + nuy) * LEAF_ATLAS_WIDTH + (x0 + nux)) * 4) as usize;
            pixels[dst_idx] = r;
            pixels[dst_idx + 1] = g;
            pixels[dst_idx + 2] = b;
            // Alpha stays 0 so cutout masking is unchanged while mipmaps sample clean RGB.
            queue.push_back((nux, nuy));
        }
    }
}

/// Builds the embedded [`Shader`] asset for [`FOLIAGE_WIND_SHADER_HANDLE`].
#[must_use]
pub fn create_foliage_wind_shader() -> Shader {
    Shader::from_wesl(FOLIAGE_WIND_SHADER_SOURCE, FOLIAGE_WIND_SHADER_PATH)
}

/// Plugin registering the embedded foliage wind shader, [`TreeSettings`], and
/// [`FoliageWindMaterial`].
///
/// Safe to add in headless [`MinimalPlugins`] applications: GPU [`MaterialPlugin`]
/// registration is gated on [`RenderApp`].
pub struct FoliageMaterialPlugin;

impl Plugin for FoliageMaterialPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TreeSettings>();

        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>()
            && let Err(err) =
                shaders.insert(&FOLIAGE_WIND_SHADER_HANDLE, create_foliage_wind_shader())
        {
            tracing::warn!("Failed to register embedded foliage_wind shader: {err}");
        }

        if app.get_sub_app(RenderApp).is_some() {
            app.add_plugins(MaterialPlugin::<FoliageWindMaterial>::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wind::create_wind_common_shader;

    #[test]
    fn test_leaf_atlas_cells_have_alpha_cutout_rgb_dilation_and_wesl_parses() {
        assert_eq!(std::mem::size_of::<FoliageWindUniform>(), 80);

        let shader = create_foliage_wind_shader();
        let wind_shader = create_wind_common_shader();
        assert!(
            shader.imports.contains(&wind_shader.import_path),
            "foliage_wind.wesl must import acrux_client::wind_common, got {:?}",
            shader.imports
        );
        assert!(matches!(
            FoliageWindExtension::vertex_shader(),
            ShaderRef::Handle(h) if h == FOLIAGE_WIND_SHADER_HANDLE
        ));
        assert!(matches!(
            FoliageWindExtension::fragment_shader(),
            ShaderRef::Handle(h) if h == FOLIAGE_WIND_SHADER_HANDLE
        ));
        assert!(matches!(
            FoliageWindExtension::deferred_fragment_shader(),
            ShaderRef::Handle(h) if h == FOLIAGE_WIND_SHADER_HANDLE
        ));
        assert!(matches!(
            FoliageWindExtension::prepass_vertex_shader(),
            ShaderRef::Handle(h) if h == FOLIAGE_WIND_SHADER_HANDLE
        ));

        let image = build_leaf_atlas_image();
        assert_eq!(image.width(), LEAF_ATLAS_WIDTH);
        assert_eq!(image.height(), LEAF_ATLAS_HEIGHT);
        let Some(data) = image.data.as_ref() else {
            panic!("leaf atlas image must contain pixel data");
        };
        assert_eq!(
            data.len(),
            (LEAF_ATLAS_WIDTH * LEAF_ATLAS_HEIGHT * 4) as usize
        );

        for pattern in [
            LeafCardPattern::BroadCluster,
            LeafCardPattern::NeedleSpray,
            LeafCardPattern::SerratedSprig,
            LeafCardPattern::HangingCurtain,
            LeafCardPattern::PodCluster,
        ] {
            let Some((col, row)) = leaf_atlas_cell(pattern) else {
                panic!("sprig pattern must map to a cell");
            };
            let mut opaque = 0usize;
            let mut transparent = 0usize;
            let mut dilated_rgb = 0usize;
            for ly in 0..LEAF_ATLAS_CELL_H {
                for lx in 0..LEAF_ATLAS_CELL_W {
                    let gx = col * LEAF_ATLAS_CELL_W + lx;
                    let gy = row * LEAF_ATLAS_CELL_H + ly;
                    let idx = ((gy * LEAF_ATLAS_WIDTH + gx) * 4) as usize;
                    if data[idx + 3] > 200 {
                        opaque += 1;
                    } else if data[idx + 3] == 0 {
                        transparent += 1;
                        if data[idx] > 0 || data[idx + 1] > 0 || data[idx + 2] > 0 {
                            dilated_rgb += 1;
                        }
                    }
                }
            }
            assert!(
                opaque > 1500,
                "{pattern:?} should have substantial opaque leaf coverage, got {opaque}"
            );
            assert!(
                transparent > 1500,
                "{pattern:?} should have cutout transparent gaps, got {transparent}"
            );
            assert_eq!(
                dilated_rgb, transparent,
                "{pattern:?} must dilate non-zero RGB into every alpha==0 texel"
            );
        }

        // Verify SculptedBlob cell (2, 1) is solid opaque white.
        let (bc, br) = (2_u32, 1_u32);
        for ly in 0..LEAF_ATLAS_CELL_H {
            for lx in 0..LEAF_ATLAS_CELL_W {
                let idx = (((br * LEAF_ATLAS_CELL_H + ly) * LEAF_ATLAS_WIDTH
                    + (bc * LEAF_ATLAS_CELL_W + lx))
                    * 4) as usize;
                assert_eq!(&data[idx..idx + 4], &[255, 255, 255, 255]);
            }
        }
    }
}
