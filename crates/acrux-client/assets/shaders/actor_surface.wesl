// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Procedural actor cloth wind, ground weathering, and snow accumulation shader
// (WESL for Bevy 0.20.1).
//
// Reads per-vertex data from UV_1:
// - `uv_b.x`: rest-pose height above root (`rest_root_y`) for lower-boot/hem weathering
// - `uv_b.y`: cloth/tendril wind sway weight (`cloth_wind_weight`)

import acrux_client::wind_common::{WindField, wind_value_noise, compute_tree_displacement};

import bevy_pbr::render::{
    mesh_functions,
    skinning,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;

@if(PREPASS_PIPELINE && DEFERRED_PREPASS)
import bevy_pbr::deferred::functions::deferred_output;

@if(PREPASS_PIPELINE && DEFERRED_PREPASS)
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct ActorSurfaceUniform {
    wind: WindField,
    ground_weathering_color: vec4<f32>,
    // x = ground_weathering_strength, y = ground_weathering_height_m, z = snow_coverage, w = unused
    surface_params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> actor: ActorSurfaceUniform;

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    let mesh_world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);
@if(SKINNED)
    var world_from_local = skinning::skin_model(
        vertex.joint_indices,
        vertex.joint_weights,
        vertex_no_morph.instance_index,
    );
@else
    var world_from_local = mesh_world_from_local;

    var wind_weights = vec2<f32>(0.0, 0.0);
@if(VERTEX_UVS_B)
    wind_weights = vertex.uv_b;

    var world_pos = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    );
    let disp = compute_tree_displacement(
        actor.wind,
        world_pos.xyz,
        vec2<f32>(0.0, wind_weights.y),
        0.0,
        1.0,
    );
    world_pos = vec4<f32>(world_pos.xyz + disp, 1.0);
    out.world_position = world_pos;
    out.position = position_world_to_clip(world_pos.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world_from_local, vertex.normal);
@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS && !SKINNED)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_no_morph.instance_index,
    );
@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_no_morph.instance_index,
    );

@if(!PREPASS_PIPELINE && VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world_from_local, vertex.normal);
@if(!PREPASS_PIPELINE && VERTEX_NORMALS && !SKINNED)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_no_morph.instance_index,
    );
@if(!PREPASS_PIPELINE && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
        world_from_local,
        vertex.tangent,
        vertex_no_morph.instance_index,
    );

@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
@if(SKINNED)
    let prev_model = skinning::skin_prev_model(
        vertex.joint_indices,
        vertex.joint_weights,
        vertex_no_morph.instance_index,
    );
@else
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_no_morph.instance_index);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(
        prev_model,
        vec4<f32>(vertex.position, 1.0),
    );
}

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_no_morph.instance_index,
        mesh_world_from_local[3],
    );

    return out;
}

@if(!PREPASS_PIPELINE || DEFERRED_PREPASS)
@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    let in = vertex_output;
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let world_pos = in.world_position.xyz;
    let world_n = normalize(in.world_normal);

    var wind_weights = vec2<f32>(0.0, 0.0);
@if(VERTEX_UVS_B)
    wind_weights = in.uv_b;

    // Keep open cloth sheets (cloaks, robe hems) unflipped so interiors never render black.
    pbr_input.N = select(pbr_input.N, world_n, wind_weights.y > 0.01);

    var rgb = pbr_input.material.base_color.rgb;

@if(VERTEX_UVS_B) {
    let grime_strength = clamp(actor.surface_params.x, 0.0, 1.0);
    let ground_h = actor.surface_params.y;
    let rest_root_y = wind_weights.x;
    if grime_strength > 0.001 && ground_h > 0.001 && rest_root_y < ground_h {
        let h_factor = 1.0 - smoothstep(0.0, ground_h, max(rest_root_y, 0.0));
        let n0 = wind_value_noise(world_pos.xz * 1.4 + vec2<f32>(rest_root_y * 0.85, 0.0));
        let n1 = wind_value_noise(
            vec2<f32>(world_pos.x + world_pos.z, rest_root_y) * 2.6 + vec2<f32>(7.3, -4.1),
        );
        let grime_noise = n0 * 0.65 + n1 * 0.35;
        let patchy = smoothstep(0.18, 0.80, grime_noise * 0.8 + h_factor * 0.45);
        let grime_mask = clamp(h_factor * patchy * grime_strength, 0.0, 1.0);
        rgb = mix(rgb, actor.ground_weathering_color.rgb, grime_mask);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.94,
            grime_mask,
        );
    }
}

    let snow_cov = clamp(actor.surface_params.z, 0.0, 1.0);
    if snow_cov > 0.001 && world_n.y > 0.45 {
        let slope_mask = smoothstep(0.45, 0.82, world_n.y);
        let snow_noise = wind_value_noise(world_pos.xz * 1.15 + vec2<f32>(-5.2, 11.4));
        let snow_mask = clamp(
            smoothstep(
                1.0 - snow_cov - 0.25,
                1.0 - snow_cov + 0.15,
                slope_mask * 0.75 + snow_noise * 0.35,
            ) * snow_cov,
            0.0,
            1.0,
        );
        let snow_rgb = vec3<f32>(0.88, 0.92, 0.96);
        rgb = mix(rgb, snow_rgb, snow_mask);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.65,
            snow_mask,
        );
    }

    pbr_input.material.base_color = vec4<f32>(
        clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);

@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

    return out;
}
