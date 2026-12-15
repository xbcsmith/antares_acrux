// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// GPU-instanced wind-swaying dense grass patch shader (WESL for Bevy 0.20.1).
//
// Vertex buffer 0 (Vertex step): multi-blade curved grass patch mesh (position, normal, UV, color).
// Vertex buffer 1 (Instance step): per-patch GrassInstanceGpu attributes at @location(8..=12).
// Bind group 3 (@binding(0)): GrassWindUniform (wind, linear tint, distance fade, party interactors).

import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{globals, lights, view},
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
    // x = fade_start_m, y = fade_end_m, z = interactor_count, w = bend_radius_m
    fade_params: vec4<f32>,
    interactors: array<vec4<f32>, 6>,
}

@group(3) @binding(0)
var<uniform> wind: GrassWindUniform;

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * d);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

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

    // Rolling wind gusts + high-frequency flutter anchored at blade roots (uv.y == 0).
    let height_factor = clamp(vertex_no_morph.uv.y, 0.0, 1.0);
    let sway_weight = height_factor * height_factor * fade;
    let wind_proj = dot(world_pos.xz, wind.direction);
    let gust_wave = sin(wind_proj * 0.24 - globals.time * wind.speed * 0.85);
    let flutter = sin(
        globals.time * wind.speed * 1.9
            + world_pos.x * 0.65
            + world_pos.z * 0.53
            + instance.i_phase,
    );
    let sway = wind.strength * sway_weight * (0.75 * gust_wave + 0.35 * flutter + 0.22);

    world_pos.x += sway * wind.direction.x;
    world_pos.z += sway * wind.direction.y;
    world_pos.y -= abs(sway) * 0.22 * sway_weight;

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
    // Blend blade normal toward terrain normal so rolling hills shade smoothly.
    out.world_normal = normalize(mix(instance.i_normal, blade_n, 0.55));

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

    // World-space macro hue/value patches matching terrain macro variation.
    let patch_noise = value_noise(in.world_position.xz * 0.075);
    let warm_tint = vec3<f32>(1.08, 1.04, 0.86);
    let cool_tint = vec3<f32>(0.84, 0.98, 0.90);
    let patch_color = mix(cool_tint, warm_tint, patch_noise);

    // Deep turf ambient occlusion at root, bright sunlit blades near tip.
    let ao = mix(0.28, 1.18, blade_t * blade_t * 0.65 + blade_t * 0.35);
    let base_rgb = wind.tint_color.rgb * vertex_tint * patch_color * ao;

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

    let lit_rgb = base_rgb * (sky_fill + direct);
    return vec4<f32>(lit_rgb, wind.tint_color.a);
}
