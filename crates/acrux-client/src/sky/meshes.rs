// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural celestial mesh builders for sun discs, star fields, and clouds.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use std::f32::consts::{PI, TAU};

/// Builds a triangulated circular sun disc [`Mesh`] lying in the local XY plane facing `+Z`.
#[must_use]
pub fn build_sun_disc_mesh(radius: f32) -> Mesh {
    let r = radius.max(0.05);
    let segments: u32 = 24;
    let mut positions = Vec::with_capacity(segments as usize + 1);
    let mut normals = Vec::with_capacity(segments as usize + 1);
    let mut uvs = Vec::with_capacity(segments as usize + 1);
    let mut indices = Vec::with_capacity((segments as usize) * 3);

    positions.push([0.0, 0.0, 0.0]);
    normals.push([0.0, 0.0, 1.0]);
    uvs.push([0.5, 0.5]);

    for i in 0..segments {
        let theta = (i as f32 / segments as f32) * TAU;
        let x = theta.cos() * r;
        let y = theta.sin() * r;
        positions.push([x, y, 0.0]);
        normals.push([0.0, 0.0, 1.0]);
        uvs.push([0.5 + 0.5 * theta.cos(), 0.5 + 0.5 * theta.sin()]);
    }

    for i in 0..segments {
        let current = i + 1;
        let next = if i + 1 == segments { 1 } else { i + 2 };
        indices.push(0);
        indices.push(current);
        indices.push(next);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds a deterministic upper-hemisphere star field [`Mesh`] of small billboarded quads.
#[must_use]
pub fn build_star_field_mesh(seed: u64, density: f32, radius: f32) -> Mesh {
    let clamped_density = density.clamp(0.0, 1.0);
    let r = radius.max(10.0);
    let star_count = (clamped_density * 420.0).round() as usize;

    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut positions = Vec::with_capacity(star_count * 4);
    let mut normals = Vec::with_capacity(star_count * 4);
    let mut uvs = Vec::with_capacity(star_count * 4);
    let mut colors = Vec::with_capacity(star_count * 4);
    let mut indices = Vec::with_capacity(star_count * 6);

    for i in 0..star_count {
        let azimuth = rng.random_range(0.0..TAU);
        let sin_elev = rng.random_range(0.08_f32..1.0_f32);
        let cos_elev = (1.0_f32 - sin_elev * sin_elev).max(0.0).sqrt();
        let dir =
            Vec3::new(cos_elev * azimuth.cos(), sin_elev, cos_elev * azimuth.sin()).normalize();

        let center = dir * r;
        let inward = -dir;
        let ref_axis = if inward.y.abs() > 0.95 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let right = inward.cross(ref_axis).normalize();
        let up = right.cross(inward).normalize();

        let half_size = rng.random_range(0.35_f32..0.95_f32) * (r / 200.0);
        let brightness = rng.random_range(0.65_f32..1.0_f32);
        let tint_b = rng.random_range(0.85_f32..1.0_f32);
        let color = [brightness, brightness * 0.96, brightness * tint_b, 1.0];

        let base_idx = (i * 4) as u32;
        let corners = [
            center - right * half_size - up * half_size,
            center + right * half_size - up * half_size,
            center + right * half_size + up * half_size,
            center - right * half_size + up * half_size,
        ];
        for c in corners {
            positions.push(c.to_array());
            normals.push(inward.to_array());
            colors.push(color);
        }
        uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        indices.extend_from_slice(&[
            base_idx,
            base_idx + 1,
            base_idx + 2,
            base_idx,
            base_idx + 2,
            base_idx + 3,
        ]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Builds a deterministic overhead cloud layer [`Mesh`] composed of scattered low-poly patches.
#[must_use]
pub fn build_cloud_layer_mesh(seed: u64, coverage: f32, height: f32) -> Mesh {
    let clamped = coverage.clamp(0.0, 1.0);
    let patch_count = (clamped * 48.0).round() as usize;
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0xC10D_5EED);

    let mut positions = Vec::with_capacity(patch_count * 4);
    let mut normals = Vec::with_capacity(patch_count * 4);
    let mut uvs = Vec::with_capacity(patch_count * 4);
    let mut colors = Vec::with_capacity(patch_count * 4);
    let mut indices = Vec::with_capacity(patch_count * 6);

    for i in 0..patch_count {
        let cx = rng.random_range(-200.0_f32..200.0_f32);
        let cz = rng.random_range(-200.0_f32..200.0_f32);
        let cy = height + rng.random_range(-3.0_f32..4.5_f32);
        let half_x = rng.random_range(7.0_f32..22.0_f32);
        let half_z = rng.random_range(6.0_f32..18.0_f32);
        let angle = rng.random_range(0.0..PI);
        let (sin_a, cos_a) = angle.sin_cos();
        let alpha = rng.random_range(0.45_f32..0.82_f32);
        let color = [0.95, 0.96, 0.98, alpha];

        let local = [
            (-half_x, -half_z),
            (half_x, -half_z),
            (half_x, half_z),
            (-half_x, half_z),
        ];

        let base_idx = (i * 4) as u32;
        for (lx, lz) in local {
            let rx = lx * cos_a - lz * sin_a + cx;
            let rz = lx * sin_a + lz * cos_a + cz;
            positions.push([rx, cy, rz]);
            normals.push([0.0, -1.0, 0.0]);
            colors.push(color);
        }
        uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        indices.extend_from_slice(&[
            base_idx,
            base_idx + 2,
            base_idx + 1,
            base_idx,
            base_idx + 3,
            base_idx + 2,
        ]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}
