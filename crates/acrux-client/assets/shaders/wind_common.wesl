// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Shared pure WESL wind and world-space noise library (imported as `acrux_client::wind_common`).
// Used by grass, foliage, building weathering, and cloth/actor shaders.

struct WindField {
    direction: vec2<f32>,
    speed: f32,
    strength: f32,
    gust_strength: f32,
    gust_frequency: f32,
    turbulence: f32,
    elapsed_time: f32,
}

fn wind_hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * d);
}

fn wind_value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);

    let a = wind_hash21(i + vec2<f32>(0.0, 0.0));
    let b = wind_hash21(i + vec2<f32>(1.0, 0.0));
    let c = wind_hash21(i + vec2<f32>(0.0, 1.0));
    let d = wind_hash21(i + vec2<f32>(1.0, 1.0));

    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sample_gust_wave(wind: WindField, world_xz: vec2<f32>) -> f32 {
    let dir_len = length(wind.direction);
    let dir = select(
        vec2<f32>(1.0, 0.0),
        wind.direction / max(dir_len, 0.0001),
        dir_len > 0.0001,
    );
    let proj = dot(world_xz, dir);
    let freq = max(wind.gust_frequency, 0.01);
    let travel = wind.elapsed_time * wind.speed;
    let wave = sin(proj * freq - travel * 0.85) * 0.5 + 0.5;
    let patch_noise = wind_value_noise(world_xz * (freq * 0.45) - dir * (travel * 0.35));
    return (wave * 0.65 + patch_noise * 0.35) * wind.gust_strength;
}

fn sample_flutter(wind: WindField, world_pos: vec3<f32>, phase: f32) -> f32 {
    let t = wind.elapsed_time * wind.speed;
    let primary = sin(t * 2.1 + world_pos.x * 0.71 + world_pos.z * 0.57 + phase);
    let secondary = sin(t * 3.7 - world_pos.y * 1.13 + world_pos.x * 0.41 + phase * 1.37);
    return (primary * 0.65 + secondary * 0.35) * wind.turbulence;
}

fn compute_grass_displacement(
    wind: WindField,
    world_pos: vec3<f32>,
    height_factor: f32,
    stiffness_inv: f32,
    phase: f32,
) -> vec3<f32> {
    let h = clamp(height_factor, 0.0, 1.0);
    let sway_weight = h * h * max(stiffness_inv, 0.0);
    let dir_len = length(wind.direction);
    let dir = select(
        vec2<f32>(1.0, 0.0),
        wind.direction / max(dir_len, 0.0001),
        dir_len > 0.0001,
    );
    let gust = sample_gust_wave(wind, world_pos.xz);
    let flutter = sample_flutter(wind, world_pos, phase);
    let sway = wind.strength * sway_weight * (0.28 + gust * 1.15 + flutter * 0.65);
    let drop = -abs(sway) * 0.24 * h;
    return vec3<f32>(dir.x * sway, drop, dir.y * sway);
}

fn compute_tree_displacement(
    wind: WindField,
    world_pos: vec3<f32>,
    weights: vec2<f32>,
    trunk_sway_scale: f32,
    leaf_flutter_scale: f32,
) -> vec3<f32> {
    let dir_len = length(wind.direction);
    let dir = select(
        vec2<f32>(1.0, 0.0),
        wind.direction / max(dir_len, 0.0001),
        dir_len > 0.0001,
    );
    let perp = vec2<f32>(-dir.y, dir.x);
    let gust = sample_gust_wave(wind, world_pos.xz);
    let slow_phase = sin(
        wind.elapsed_time * wind.speed * 0.55
            + world_pos.x * 0.17
            + world_pos.z * 0.13,
    );

    let trunk_base = clamp(weights.x, 0.0, 1.0);
    let trunk_w = trunk_base * max(trunk_sway_scale, 0.0);
    let trunk_amp = wind.strength * trunk_w * (0.18 + gust * 0.90 + slow_phase * 0.18);
    let cross_sway = wind.strength * trunk_w * slow_phase * 0.12 * wind.turbulence;
    let trunk_disp = vec3<f32>(
        dir.x * trunk_amp + perp.x * cross_sway,
        -abs(trunk_amp) * 0.08 * trunk_base,
        dir.y * trunk_amp + perp.y * cross_sway,
    );

    let leaf_w = clamp(weights.y, 0.0, 1.0) * max(leaf_flutter_scale, 0.0);
    let phase = world_pos.x * 1.9 + world_pos.y * 2.3 + world_pos.z * 1.7;
    let flutter_a = sample_flutter(wind, world_pos, phase);
    let flutter_b = sample_flutter(
        wind,
        world_pos * 1.37 + vec3<f32>(4.1, 2.7, -3.3),
        phase + 1.57,
    );
    let leaf_amp = wind.strength * leaf_w * 0.22;
    let leaf_disp = vec3<f32>(
        dir.x * flutter_a + perp.x * flutter_b,
        flutter_b * 0.45,
        dir.y * flutter_a + perp.y * flutter_b,
    ) * leaf_amp;

    return trunk_disp + leaf_disp;
}
