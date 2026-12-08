// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// GPU-instanced wind-swaying grass shader (WESL for Bevy 0.20.1).
//
// Vertex buffer 0 (Vertex step): standard Bevy blade mesh (position, normal, UV, color).
// Vertex buffer 1 (Instance step): per-blade GrassInstanceGpu attributes at @location(8..=12).
// Bind group 3 (@binding(0)): GrassWindUniform (direction, strength, speed, tint_color).

import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, lights},
};

struct GrassInstance {
    @location(8) i_position: vec3<f32>,
    @location(9) i_phase: f32,
    @location(10) i_normal: vec3<f32>,
    @location(11) i_scale: f32,
    @location(12) i_rotation_y: f32,
}

struct GrassWindUniform {
    direction: vec2<f32>,
    strength: f32,
    speed: f32,
    tint_color: vec4<f32>,
}

@group(3) @binding(0)
var<uniform> wind: GrassWindUniform;

fn rotate_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(v.x * c - v.z * s, v.y, v.x * s + v.z * c);
}

fn align_to_normal(v: vec3<f32>, surface_normal: vec3<f32>) -> vec3<f32> {
    let up = normalize(surface_normal);
    let ref_axis = select(
        vec3<f32>(0.0, 0.0, 1.0),
        vec3<f32>(1.0, 0.0, 0.0),
        abs(up.z) > 0.99,
    );
    let tangent = normalize(cross(up, ref_axis));
    let bitangent = cross(tangent, up);
    return tangent * v.x + up * v.y + bitangent * v.z;
}

@vertex
fn vertex(vertex_no_morph: Vertex, instance: GrassInstance) -> VertexOutput {
    var out: VertexOutput;

    let local_scaled = vertex_no_morph.position * instance.i_scale;
    let local_rotated = rotate_y(local_scaled, instance.i_rotation_y);
    let local_aligned = align_to_normal(local_rotated, instance.i_normal);
    var world_pos = vec4<f32>(local_aligned + instance.i_position, 1.0);

    // Quadratic tip sway anchored at the blade root (uv.y == 0).
    let height_factor = clamp(vertex_no_morph.uv.y, 0.0, 1.0);
    let sway_weight = height_factor * height_factor;
    let wave_phase = globals.time * wind.speed
        + world_pos.x * 0.21
        + world_pos.z * 0.17
        + instance.i_phase;
    let gust = sin(wave_phase) + 0.35 * sin(wave_phase * 2.3 + 1.1);
    let sway = wind.strength * sway_weight * gust;

    world_pos.x += sway * wind.direction.x;
    world_pos.z += sway * wind.direction.y;
    world_pos.y -= abs(sway) * 0.18 * sway_weight;

    out.world_position = world_pos;
    out.position = position_world_to_clip(world_pos.xyz);

    let rotated_normal = rotate_y(vertex_no_morph.normal, instance.i_rotation_y);
    out.world_normal = normalize(align_to_normal(rotated_normal, instance.i_normal));

@if(VERTEX_UVS_A)
    out.uv = vertex_no_morph.uv;

@if(VERTEX_COLORS)
    out.color = vertex_no_morph.color;

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

    return out;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> @location(0) vec4<f32> {
    let normal = select(-in.world_normal, in.world_normal, is_front);
    let n = normalize(normal);

    var blade_t = 0.5;
@if(VERTEX_UVS_A)
    blade_t = clamp(in.uv.y, 0.0, 1.0);

    var vertex_tint = vec3<f32>(1.0);
@if(VERTEX_COLORS)
    vertex_tint = in.color.rgb;

    // Subtle root-to-tip chlorophyll gradient combined with wind tint.
    let root_shade = mix(0.55, 1.12, blade_t);
    let base_rgb = wind.tint_color.rgb * vertex_tint * root_shade;

    // Simple hemisphere + primary directional sun contribution.
    let hemi = mix(0.42, 0.85, n.y * 0.5 + 0.5);
    var direct = vec3<f32>(0.0);
    if lights.n_directional_lights > 0u {
        let dir_light = lights.directional_lights[0];
        let ndotl = max(dot(n, dir_light.direction_to_light), 0.0);
        // Backlit subsurface translucency near blade tips.
        let translucency = max(dot(-n, dir_light.direction_to_light), 0.0) * 0.25 * blade_t;
        let light_rgb = dir_light.color.rgb / max(1.0, 10000.0);
        direct = light_rgb * (ndotl + translucency);
    }

    let lit_rgb = base_rgb * (vec3<f32>(hemi) + direct);
    return vec4<f32>(lit_rgb, wind.tint_color.a);
}
