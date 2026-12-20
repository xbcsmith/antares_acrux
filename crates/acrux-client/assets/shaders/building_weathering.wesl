// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// World-space building weathering, ground moss/grime, and snow accumulation shader
// (WESL for Bevy 0.20.1).

import acrux_client::wind_common::wind_value_noise;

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

struct BuildingWeatheringUniform {
    ground_weathering_color: vec4<f32>,
    // x = weathering, y = ground_weathering_height_m, z = snow_coverage, w = unused
    weather_params: vec4<f32>,
    surface_tint: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> building: BuildingWeatheringUniform;

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    let in = vertex_output;
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let world_pos = in.world_position.xyz;
    let world_n = normalize(in.world_normal);

    var rgb = pbr_input.material.base_color.rgb * building.surface_tint.rgb;

    let n0 = wind_value_noise(world_pos.xz * 0.75 + vec2<f32>(world_pos.y * 0.35, 0.0));
    let n1 = wind_value_noise(world_pos.xy * 1.9 + vec2<f32>(world_pos.z * 0.85 + 17.3, -9.1));
    let grime_noise = n0 * 0.65 + n1 * 0.35;

    let weathering = clamp(building.weather_params.x, 0.0, 1.0);
    let grime_mod = mix(1.0, 0.76 + 0.36 * grime_noise, weathering);
    rgb *= grime_mod;

    var height_above_ground = world_pos.y;
@if(VERTEX_UVS_B)
    height_above_ground = in.uv_b.x;

    let ground_h = building.weather_params.y;
    if ground_h > 0.001 && height_above_ground < ground_h {
        let h_factor = 1.0 - smoothstep(0.0, ground_h, max(height_above_ground, 0.0));
        let patchy = smoothstep(0.18, 0.78, grime_noise * 0.8 + h_factor * 0.45);
        let moss_mask = clamp(
            h_factor * patchy * clamp(0.35 + weathering * 0.85, 0.0, 1.0),
            0.0,
            1.0,
        );
        rgb = mix(rgb, building.ground_weathering_color.rgb, moss_mask);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.94,
            moss_mask,
        );
    }

    let snow_cov = clamp(building.weather_params.z, 0.0, 1.0);
    if snow_cov > 0.001 && world_n.y > 0.45 {
        let slope_mask = smoothstep(0.45, 0.82, world_n.y);
        let snow_noise = wind_value_noise(world_pos.xz * 0.95 + vec2<f32>(-5.2, 11.4));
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
