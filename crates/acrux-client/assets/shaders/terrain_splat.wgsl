// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Triplanar PBR alpine terrain splatmap shader with procedural normal relief
// and crevice ambient occlusion (WESL for Bevy 0.20.1).
//
// Blends four biome splat layers using vertex RGBA weights (`in.color`),
// computes multi-octave triplanar ridged rock fractures, downslope erosion
// flutes, and organic turf/gravel micro-relief, perturbs `pbr_input.N` in
// world space, and blends chiseled granite cliff faces onto steep slopes.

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

// 3-octave FBM in [-1, 1] with domain rotation between octaves to avoid grid axes.
fn fbm3(p: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    var q = p;
    let n0 = value_noise(q);
    q = m * q * 2.07 + vec2<f32>(17.1, 31.7);
    let n1 = value_noise(q);
    q = m * q * 2.11 + vec2<f32>(-23.4, 11.9);
    let n2 = value_noise(q);
    return (n0 * 0.56 + n1 * 0.29 + n2 * 0.15) * 2.0 - 1.0;
}

// 3-octave ridged multifractal in [0, 1] producing sharp alpine rock ribs and fissures.
fn ridged_fbm(p: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    var q = p;
    let r0 = 1.0 - abs(value_noise(q) * 2.0 - 1.0);
    q = m * q * 2.13 + vec2<f32>(13.7, -27.3);
    let r1 = 1.0 - abs(value_noise(q) * 2.0 - 1.0);
    q = m * q * 2.09 + vec2<f32>(-19.2, 41.5);
    let r2 = 1.0 - abs(value_noise(q) * 2.0 - 1.0);
    return r0 * r0 * 0.56 + r1 * r1 * 0.29 + r2 * r2 * 0.15;
}

fn triplanar_fbm(world_pos: vec3<f32>, tri_w: vec3<f32>, scale: f32) -> f32 {
    let s = max(scale, 0.01);
    let dx = fbm3(world_pos.zy * s);
    let dy = fbm3(world_pos.xz * s);
    let dz = fbm3(world_pos.xy * s);
    return dx * tri_w.x + dy * tri_w.y + dz * tri_w.z;
}

fn triplanar_ridged(world_pos: vec3<f32>, tri_w: vec3<f32>, scale: f32) -> f32 {
    let s = max(scale, 0.01);
    let dx = ridged_fbm(world_pos.zy * s);
    let dy = ridged_fbm(world_pos.xz * s);
    let dz = ridged_fbm(world_pos.xy * s);
    return dx * tri_w.x + dy * tri_w.y + dz * tri_w.z;
}

// Procedural alpine rock relief height in [0, 1] combining angular crags,
// downslope erosion gullies, tilted strata, and fine granite grain.
fn rock_relief(world_pos: vec3<f32>, tri_w: vec3<f32>) -> f32 {
    let crags = triplanar_ridged(world_pos, tri_w, 0.24);
    let fractures = triplanar_ridged(world_pos, tri_w, 0.92);
    // Downslope vertical erosion flutes stretched along elevation.
    let flute_warp = fbm3(world_pos.xz * 0.14) * 1.4;
    let flutes = ridged_fbm(vec2<f32>(
        (world_pos.x + world_pos.z) * 0.42 + flute_warp,
        world_pos.y * 0.16,
    ));
    let strata_wave = sin(world_pos.y * 2.2 + fbm3(world_pos.xz * 0.16) * 2.4) * 0.5 + 0.5;
    let grain = triplanar_fbm(world_pos, tri_w, 3.2) * 0.5 + 0.5;
    return crags * 0.36 + fractures * 0.28 + flutes * 0.18 + strata_wave * 0.10 + grain * 0.08;
}

// Procedural turf, soil, and gravel micro-relief for walkable ground.
fn ground_relief(world_pos: vec3<f32>, dirt_weight: f32) -> f32 {
    let turf = fbm3(world_pos.xz * 0.85) * 0.5 + 0.5;
    let micro = fbm3(world_pos.xz * 3.4) * 0.5 + 0.5;
    let pebbles = ridged_fbm(world_pos.xz * 4.5);
    let grass_h = turf * 0.65 + micro * 0.35;
    let dirt_h = turf * 0.35 + micro * 0.35 + pebbles * 0.30;
    return mix(grass_h, dirt_h, clamp(dirt_weight, 0.0, 1.0));
}

fn surface_height_field(
    world_pos: vec3<f32>,
    tri_w: vec3<f32>,
    rock_amount: f32,
    dirt_weight: f32,
) -> f32 {
    let g_h = ground_relief(world_pos, dirt_weight);
    let r_h = rock_relief(world_pos, tri_w);
    return mix(g_h, r_h, clamp(rock_amount, 0.0, 1.0));
}

fn sample_layer_color(
    base_color: vec4<f32>,
    world_pos: vec3<f32>,
    tri_w: vec3<f32>,
    uv_scale: f32,
    contrast: f32,
) -> vec3<f32> {
    let detail = triplanar_fbm(world_pos, tri_w, uv_scale);
    let fine = triplanar_fbm(world_pos, tri_w, uv_scale * 4.2);
    let modulation = clamp(1.0 + (detail * 0.72 + fine * 0.28) * contrast, 0.58, 1.42);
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

    // Organic alpine meadow hue mottling (lush emerald valleys <-> warm olive slopes).
    let macro_strength = clamp(splat_params.extra_params.y, 0.0, 0.35);
    let macro_a = fbm3(world_pos.xz * 0.055);
    let macro_b = fbm3(world_pos.xz * 0.19 + vec2<f32>(37.2, -14.8));
    let warm_olive = vec3<f32>(1.18, 1.06, 0.78);
    let cool_alpine = vec3<f32>(0.84, 1.02, 0.92);
    let meadow_tint = mix(cool_alpine, warm_olive, clamp(macro_a * 0.5 + 0.5, 0.0, 1.0));
    let c0_varied = clamp(
        c0 * meadow_tint * (1.0 + macro_b * macro_strength),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );

    var blended_rgb = c0_varied * weights.x + c1 * weights.y + c2 * weights.z + c3 * weights.w;
    var blended_roughness = dot(weights, splat_params.layer_roughness);

    // Resolve the authored cliff rock layer dynamically.
    let cliff_idx = u32(clamp(round(splat_params.extra_params.x), 0.0, 3.0));
    var cliff_rgb = c1;
    var cliff_rough = splat_params.layer_roughness.y;
    var rock_weight = weights.y;
    var dirt_weight = weights.z;
    if cliff_idx == 0u {
        cliff_rgb = c0;
        cliff_rough = splat_params.layer_roughness.x;
        rock_weight = weights.x;
    } else if cliff_idx == 2u {
        cliff_rgb = c2;
        cliff_rough = splat_params.layer_roughness.z;
        rock_weight = weights.z;
        dirt_weight = weights.y;
    } else if cliff_idx == 3u {
        cliff_rgb = c3;
        cliff_rough = splat_params.layer_roughness.w;
        rock_weight = weights.w;
    }

    // Perturb slope cutoff slightly with rock noise so cliff edges look fractured, not geometric.
    let edge_jitter = fbm3(world_pos.xz * 0.35) * 0.025;
    let cliff_factor = smoothstep(
        slope_cos + edge_jitter,
        max(slope_cos - transition + edge_jitter, 0.0),
        abs(world_n.y),
    );
    let rock_amount = clamp(max(cliff_factor, rock_weight), 0.0, 1.0);

    // Compute procedural relief height and 3D tangent-projected normal perturbation.
    let h0 = surface_height_field(world_pos, tri_w, rock_amount, dirt_weight);
    let eps = 0.085;
    let hx = surface_height_field(world_pos + vec3<f32>(eps, 0.0, 0.0), tri_w, rock_amount, dirt_weight);
    let hy = surface_height_field(world_pos + vec3<f32>(0.0, eps, 0.0), tri_w, rock_amount, dirt_weight);
    let hz = surface_height_field(world_pos + vec3<f32>(0.0, 0.0, eps), tri_w, rock_amount, dirt_weight);
    let grad = vec3<f32>(hx - h0, hy - h0, hz - h0) / eps;
    let tangent_grad = grad - world_n * dot(grad, world_n);

    // Stronger chiseled relief on rock cliffs, gentler organic relief on meadow/dirt.
    let bump_strength = mix(mix(0.24, 0.34, clamp(dirt_weight, 0.0, 1.0)), 0.72, rock_amount);
    let perturbed_n = normalize(world_n - tangent_grad * bump_strength);
    pbr_input.N = perturbed_n;

    // Weathered alpine granite coloring: brighter ridges/crests, darker fractured crevices,
    // subtle high-elevation limestone lightening, and mossy ledges.
    let ridge_highlight = smoothstep(0.35, 0.88, h0);
    let crevice_mask = smoothstep(0.12, 0.62, h0);
    let elev_alpine = smoothstep(6.0, 16.0, world_pos.y);
    let weathered_stone = mix(
        cliff_rgb * vec3<f32>(0.74, 0.76, 0.80),
        cliff_rgb * vec3<f32>(1.24, 1.22, 1.16),
        ridge_highlight,
    );
    let pale_peak_stone = mix(weathered_stone, weathered_stone * 1.16 + vec3<f32>(0.04), elev_alpine * 0.55);

    // Subtle moss/lichen clinging to upward-facing rock ledges.
    let ledge_moss = smoothstep(0.58, 0.82, perturbed_n.y) * smoothstep(0.2, 0.7, macro_a * 0.5 + 0.5) * 0.25;
    let final_cliff_rgb = clamp(mix(pale_peak_stone, c0_varied * 0.85, ledge_moss), vec3<f32>(0.0), vec3<f32>(1.0));

    blended_rgb = mix(blended_rgb, final_cliff_rgb, cliff_factor);
    blended_roughness = mix(
        blended_roughness,
        mix(cliff_rough, clamp(cliff_rough - 0.14, 0.35, 1.0), ridge_highlight),
        cliff_factor,
    );

    // Crevice / cavity ambient occlusion deepens rock fissures and turf micro-hollows.
    let cavity_ao = mix(mix(0.76, 1.0, crevice_mask), mix(0.40, 1.0, crevice_mask), rock_amount);
    pbr_input.diffuse_occlusion *= vec3<f32>(cavity_ao);

    // Slight direct crevice darkening in deep rock cracks so cliffs stay sharp in sunlight.
    let crack_shade = mix(1.0, mix(0.68, 1.04, crevice_mask), rock_amount);
    blended_rgb = clamp(blended_rgb * crack_shade, vec3<f32>(0.0), vec3<f32>(1.0));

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
