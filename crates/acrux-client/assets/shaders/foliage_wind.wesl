// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Connected-skeleton foliage wind and backlit translucency shader (WESL for Bevy 0.20.1).
//
// Reads per-vertex wind weights from UV_1 (`uv_b.x` = trunk/limb bend, `uv_b.y` = leaf flutter)
// so trunks, limbs, and canopy cards sway cohesively via `acrux_client::wind_common`.

import acrux_client::wind_common::{WindField, compute_tree_displacement};

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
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
    mesh_view_bindings::lights,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct FoliageWindUniform {
    wind: WindField,
    // x = trunk_sway_scale, y = leaf_flutter_scale, z = sun_translucency, w = crown_ao_strength
    foliage_params: vec4<f32>,
    canopy_tint: vec4<f32>,
    emissive_tint: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> foliage: FoliageWindUniform;

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);

    var wind_weights = vec2<f32>(0.0, 0.0);
@if(VERTEX_UVS_B)
    wind_weights = vertex.uv_b;

    var world_pos = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    );
    let disp = compute_tree_displacement(
        foliage.wind,
        world_pos.xyz,
        wind_weights,
        foliage.foliage_params.x,
        foliage.foliage_params.y,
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

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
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

@if(!PREPASS_PIPELINE && VERTEX_NORMALS)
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
        world_from_local[3],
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

    var wind_weights = vec2<f32>(0.0, 0.0);
@if(VERTEX_UVS_B)
    wind_weights = in.uv_b;

    let is_leaf = smoothstep(0.01, 0.15, wind_weights.y);

    let tinted_rgb = mix(
        pbr_input.material.base_color.rgb,
        pbr_input.material.base_color.rgb * foliage.canopy_tint.rgb,
        is_leaf,
    );
    pbr_input.material.base_color = vec4<f32>(tinted_rgb, pbr_input.material.base_color.a);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    // Keep spherical canopy normals unflipped on back faces so leaf undersides do not turn black.
    let world_n = normalize(in.world_normal);
    pbr_input.N = select(pbr_input.N, world_n, is_leaf > 0.01);

    pbr_input.material.perceptual_roughness = select(
        pbr_input.material.perceptual_roughness,
        max(pbr_input.material.perceptual_roughness, 0.78),
        is_leaf > 0.01,
    );
    pbr_input.material.reflectance = select(
        pbr_input.material.reflectance,
        min(pbr_input.material.reflectance, vec3<f32>(0.25)),
        is_leaf > 0.01,
    );

@if(VERTEX_COLORS) {
    let ao_strength = clamp(foliage.foliage_params.w, 0.0, 1.0);
    let crown_ao = mix(1.0, clamp(in.color.a, 0.15, 1.0), ao_strength * is_leaf);
    pbr_input.diffuse_occlusion *= vec3<f32>(crown_ao);
}

    pbr_input.material.emissive += vec4<f32>(foliage.emissive_tint.rgb * is_leaf, 0.0);

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);

@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
        let translucency = clamp(foliage.foliage_params.z, 0.0, 1.0) * wind_weights.y;
        if translucency > 0.001 && lights.n_directional_lights > 0u {
            let dir_light = lights.directional_lights[0];
            let light_dir = normalize(dir_light.direction_to_light);
            let view_dir = normalize(view.world_position - in.world_position.xyz);
            let back_wrap = pow(clamp(dot(view_dir, -light_dir) * 0.5 + 0.5, 0.0, 1.0), 2.5);
            let warm_tint = vec3<f32>(1.18, 1.06, 0.72);
            let light_rgb = dir_light.color.rgb / 14000.0;
            let backlit = pbr_input.material.base_color.rgb * warm_tint * light_rgb * back_wrap * translucency * 0.65;
            out.color = vec4<f32>(out.color.rgb + backlit, out.color.a);
        }
    } else {
        out.color = pbr_input.material.base_color;
    }
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

    return out;
}
