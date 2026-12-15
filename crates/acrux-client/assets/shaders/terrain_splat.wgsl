// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Triplanar PBR terrain splatmap shader (WESL for Bevy 0.20.1).
//
// Blends four biome splat layers using vertex RGBA weights (`in.color`),
// computes world-space triplanar procedural micro-detail across X/Y/Z planes
// weighted by `abs(world_normal)^sharpness`, and automatically blends cliff
// rock (layer 1) onto steep terrain slopes.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct TerrainSplatUniform {
    layer0_color: vec4<f32>,
    layer1_color: vec4<f32>,
    layer2_color: vec4<f32>,
    layer3_color: vec4<f32>,
    layer_roughness: vec4<f32>,
    layer_uv_scale: vec4<f32>,
    // x = triplanar blend sharpness, y = cliff slope cos threshold,
    // z = procedural micro-detail contrast, w = cliff blend transition width
    triplanar_params: vec4<f32>,
    // x = cliff rock layer index (0..3), y = macro color variation strength
    extra_params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> splat_params: TerrainSplatUniform;

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * d);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);

    let a = hash21(i + vec2<f32>(0.0, 0.0));
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));

    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    let n0 = value_noise(p);
    let n1 = value_noise(p * 2.03 + vec2<f32>(17.1, 31.7));
    return (n0 * 0.65 + n1 * 0.35) * 2.0 - 1.0;
}

fn triplanar_detail(world_pos: vec3<f32>, tri_w: vec3<f32>, scale: f32) -> f32 {
    let s = max(scale, 0.01);
    let dx = fbm2(world_pos.zy * s);
    let dy = fbm2(world_pos.xz * s);
    let dz = fbm2(world_pos.xy * s);
    return dx * tri_w.x + dy * tri_w.y + dz * tri_w.z;
}

fn sample_layer_color(
    base_color: vec4<f32>,
    world_pos: vec3<f32>,
    tri_w: vec3<f32>,
    uv_scale: f32,
    contrast: f32,
) -> vec3<f32> {
    let detail = triplanar_detail(world_pos, tri_w, uv_scale);
    let modulation = clamp(1.0 + detail * contrast, 0.65, 1.35);
    return clamp(base_color.rgb * modulation, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    let in = vertex_output;
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let world_pos = in.world_position.xyz;
    let world_n = normalize(in.world_normal);

    let sharpness = max(splat_params.triplanar_params.x, 1.0);
    let slope_cos = clamp(splat_params.triplanar_params.y, 0.1, 0.99);
    let contrast = clamp(splat_params.triplanar_params.z, 0.0, 0.5);
    let transition = max(splat_params.triplanar_params.w, 0.05);

    let tri_raw = pow(abs(world_n), vec3<f32>(sharpness));
    let tri_sum = max(tri_raw.x + tri_raw.y + tri_raw.z, 0.0001);
    let tri_w = tri_raw / tri_sum;

@if(VERTEX_COLORS)
    let raw_weights = max(in.color, vec4<f32>(0.0));
@else
    let raw_weights = vec4<f32>(1.0, 0.0, 0.0, 0.0);

    let w_sum = raw_weights.x + raw_weights.y + raw_weights.z + raw_weights.w;
    var weights = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    if w_sum > 0.0001 {
        weights = raw_weights / w_sum;
    }

    let c0 = sample_layer_color(
        splat_params.layer0_color,
        world_pos,
        tri_w,
        splat_params.layer_uv_scale.x,
        contrast,
    );
    let c1 = sample_layer_color(
        splat_params.layer1_color,
        world_pos,
        tri_w,
        splat_params.layer_uv_scale.y,
        contrast,
    );
    let c2 = sample_layer_color(
        splat_params.layer2_color,
        world_pos,
        tri_w,
        splat_params.layer_uv_scale.z,
        contrast,
    );
    let c3 = sample_layer_color(
        splat_params.layer3_color,
        world_pos,
        tri_w,
        splat_params.layer_uv_scale.w,
        contrast,
    );

    var blended_rgb = c0 * weights.x + c1 * weights.y + c2 * weights.z + c3 * weights.w;
    var blended_roughness = dot(weights, splat_params.layer_roughness);

    // Subtle macro ground color variation so broad meadows do not look flat.
    let macro_strength = clamp(splat_params.extra_params.y, 0.0, 0.35);
    let macro_noise = fbm2(world_pos.xz * 0.065);
    blended_rgb = clamp(
        blended_rgb * (1.0 + macro_noise * macro_strength),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );

    // Resolve the authored cliff rock layer dynamically and blend crisply onto
    // impassable slopes (matching NavConfig::max_slope_deg ~= 42 deg).
    let cliff_idx = u32(clamp(round(splat_params.extra_params.x), 0.0, 3.0));
    var cliff_rgb = c1;
    var cliff_rough = splat_params.layer_roughness.y;
    if cliff_idx == 0u {
        cliff_rgb = c0;
        cliff_rough = splat_params.layer_roughness.x;
    } else if cliff_idx == 2u {
        cliff_rgb = c2;
        cliff_rough = splat_params.layer_roughness.z;
    } else if cliff_idx == 3u {
        cliff_rgb = c3;
        cliff_rough = splat_params.layer_roughness.w;
    }

    // Add rock strata banding on steep cliff faces for immediate readability.
    let strata = fbm2(vec2<f32>(world_pos.y * 1.35, (world_pos.x + world_pos.z) * 0.18));
    cliff_rgb = clamp(cliff_rgb * (0.82 + strata * 0.24), vec3<f32>(0.0), vec3<f32>(1.0));

    let cliff_factor = smoothstep(slope_cos, max(slope_cos - transition, 0.0), abs(world_n.y));
    blended_rgb = mix(blended_rgb, cliff_rgb, cliff_factor);
    blended_roughness = mix(blended_roughness, cliff_rough, cliff_factor);

    pbr_input.material.base_color = vec4<f32>(blended_rgb, 1.0);
    pbr_input.material.perceptual_roughness = clamp(blended_roughness, 0.04, 1.0);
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
