// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// GPU-instanced wind-swaying multi-layer groundcover shader (WESL for Bevy 0.20.1).
//
// Vertex buffer 0 (Vertex step): multi-blade groundcover patch mesh (position, normal, UV0, UV1, color).
// Vertex buffer 1 (Instance step): per-patch GrassInstanceGpu attributes at @location(8..=13).
// Bind group 3 (@binding(0)): GrassWindUniform (shared WindField, tint, emissive, fade, interactors).

import acrux_client::wind_common::{WindField, wind_value_noise, compute_grass_displacement};
import bevy_pbr::render::{
    forward_io::Vertex,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{lights, view},
};

struct GrassVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) ground_color: vec3<f32>,
}

struct GrassInstance {
    @location(8) i_position: vec3<f32>,
    @location(9) i_phase: f32,
    @location(10) i_normal: vec3<f32>,
    @location(11) i_scale: f32,
    @location(12) i_rotation_y: f32,
    @location(13) i_ground_color: vec3<f32>,
}

struct GrassWindUniform {
    field: WindField,
    tint_color: vec4<f32>,
    emissive_color: vec4<f32>,
    // x = fade_start_m, y = fade_end_m, z = interactor_count, w = bend_radius_m
    fade_params: vec4<f32>,
    interactors: array<vec4<f32>, 6>,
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
fn vertex(vertex_no_morph: Vertex, instance: GrassInstance) -> GrassVertexOutput {
    var out: GrassVertexOutput;

    // Smooth distance scale-down so grass blends cleanly into terrain at chunk borders.
    let cam_dist = distance(view.world_position.xz, instance.i_position.xz);
    let fade = 1.0 - smoothstep(wind.fade_params.x, wind.fade_params.y, cam_dist);

    let local_scaled = vec3<f32>(
        vertex_no_morph.position.x * instance.i_scale,
        vertex_no_morph.position.y * instance.i_scale * fade,
        vertex_no_morph.position.z * instance.i_scale,
    );
    let local_rotated = rotate_y(local_scaled, instance.i_rotation_y);
    let local_aligned = align_to_normal(local_rotated, instance.i_normal);
    var world_pos = vec4<f32>(local_aligned + instance.i_position, 1.0);

    var height_factor = 0.0;
@if(VERTEX_UVS_A)
    height_factor = clamp(vertex_no_morph.uv.y, 0.0, 1.0);

    var uv_b = vec2<f32>(1.0, 0.0);
@if(VERTEX_UVS_B)
    uv_b = vertex_no_morph.uv_b;

    let stiffness_inv = uv_b.x;
    let disp = compute_grass_displacement(
        wind.field,
        world_pos.xyz,
        height_factor * fade,
        stiffness_inv,
        instance.i_phase,
    );
    world_pos = vec4<f32>(world_pos.xyz + disp, 1.0);

    // Bend grass radially away from nearby party members.
    let interactor_count = min(u32(wind.fade_params.z + 0.5), 6u);
    for (var idx = 0u; idx < interactor_count; idx = idx + 1u) {
        let actor = wind.interactors[idx];
        let delta_xz = world_pos.xz - actor.xz;
        let dist_xz = length(delta_xz);
        let dy = abs(world_pos.y - actor.y);
        let radius = max(actor.w, 0.1);
        if dist_xz < radius && dy < 2.2 {
            let push = (1.0 - dist_xz / radius);
            let bend = push * push * height_factor * 0.55;
            let push_dir = select(
                vec2<f32>(1.0, 0.0),
                delta_xz / max(dist_xz, 0.001),
                dist_xz > 0.001,
            );
            world_pos.x += push_dir.x * bend;
            world_pos.z += push_dir.y * bend;
            world_pos.y -= bend * 0.45;
        }
    }

    out.world_position = world_pos;
    out.position = position_world_to_clip(world_pos.xyz);

    let rotated_normal = rotate_y(vertex_no_morph.normal, instance.i_rotation_y);
    let blade_n = normalize(align_to_normal(rotated_normal, instance.i_normal));
    // Blend blade normal strongly toward terrain normal so rolling hills shade smoothly.
    out.world_normal = normalize(mix(instance.i_normal, blade_n, 0.30));

    out.uv = vec2<f32>(0.5, height_factor);
@if(VERTEX_UVS_A)
    out.uv = vertex_no_morph.uv;
    out.uv_b = uv_b;

    out.color = vec4<f32>(1.0, 1.0, 1.0, 1.0);
@if(VERTEX_COLORS)
    out.color = vertex_no_morph.color;

    out.ground_color = instance.i_ground_color;

    return out;
}

@fragment
fn fragment(in: GrassVertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let blade_t = clamp(in.uv.y, 0.0, 1.0);

    // World-space macro hue/value patches matching terrain macro variation.
    let patch_noise = wind_value_noise(in.world_position.xz * 0.075);
    let warm_tint = vec3<f32>(1.08, 1.04, 0.86);
    let cool_tint = vec3<f32>(0.84, 0.98, 0.90);
    let patch_color = mix(cool_tint, warm_tint, patch_noise);

    // Deep turf ambient occlusion at root, bright sunlit blades near tip.
    let ao = mix(0.28, 1.18, blade_t * blade_t * 0.65 + blade_t * 0.35);
    let tinted_rgb = wind.tint_color.rgb * in.color.rgb * patch_color * ao;

    // Blend bottom 35% of each blade smoothly into the underlying terrain splat color.
    let root_blend = (1.0 - smoothstep(0.0, 0.35, blade_t)) * clamp(in.color.a, 0.0, 1.0);
    let base_rgb = mix(tinted_rgb, in.ground_color, root_blend);

    // Sky hemisphere fill + directional sunlight + backlit tip translucency.
    let sky_fill = mix(vec3<f32>(0.16, 0.22, 0.14), vec3<f32>(0.44, 0.52, 0.42), n.y * 0.5 + 0.5);
    var direct = vec3<f32>(0.0);
    if lights.n_directional_lights > 0u {
        let dir_light = lights.directional_lights[0];
        let light_dir = normalize(dir_light.direction_to_light);
        let ndotl = max(dot(n, light_dir), 0.0);
        // Wrapped diffuse + backlit subsurface glow near tips.
        let wrapped = clamp((dot(n, light_dir) + 0.35) / 1.35, 0.0, 1.0);
        let translucency = max(dot(-n, light_dir), 0.0) * 0.38 * blade_t * blade_t;
        // Subtle grazing specular sheen along curved blade backs.
        let view_dir = normalize(view.world_position - in.world_position.xyz);
        let half_vec = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_vec), 0.0), 18.0) * 0.16 * blade_t;
        let light_rgb = dir_light.color.rgb / 14000.0;
        direct = light_rgb * (wrapped * 0.72 + ndotl * 0.45 + translucency + spec);
    }

    let lit_rgb = base_rgb * (sky_fill + direct) + wind.emissive_color.rgb * in.uv_b.y;
    return vec4<f32>(lit_rgb, wind.tint_color.a);
}
