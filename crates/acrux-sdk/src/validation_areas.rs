// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Area parameter, WFC pinned cell, texture path, and model cross-reference checks.

use crate::database::ContentDatabase;
use crate::validation::CampaignValidationError;
use crate::validation_ai::validate_area_ai;
use crate::validation_session::validate_area_session;
use acrux_domain::areas::{
    AreaDefinition, AreaGenerator, BuildingConfig, DungeonWfcConfig, GrassConfig,
    OutdoorGeneratorConfig, TerrainNoiseConfig, TerrainStamp, TreeConfig, WindConfig,
};
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;

pub(crate) fn validate_single_area(
    db: &ContentDatabase,
    area_id: &ContentId,
    area: &AreaDefinition,
    findings: &mut Vec<CampaignValidationError>,
) {
    if !area.ambient_light_lux.is_finite() || area.ambient_light_lux < 0.0 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "ambient_light_lux must be finite and >= 0, got {}",
                area.ambient_light_lux
            ),
        });
    }

    match &area.generator {
        AreaGenerator::Outdoor(cfg) => validate_outdoor(db, area_id, cfg, findings),
        AreaGenerator::DungeonWfc(cfg) => validate_dungeon_wfc(db, area_id, cfg, findings),
    }

    validate_area_session(db, area_id, area, findings);
    validate_area_ai(area_id, area, findings);

    for structure in &area.placed_structures {
        if !db.models.contains(&structure.model_id) {
            findings.push(CampaignValidationError::UnknownModelReference {
                area_id: area_id.clone(),
                context: format!("placed_structure '{}'", structure.id),
                model_id: structure.model_id.clone(),
            });
        }
        if !structure.scale.iter().all(|v| v.is_finite() && *v > 0.0) {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!("placed_structure '{}' has non-positive scale", structure.id),
            });
        }
    }

    for actor in &area.actors {
        if !db.models.contains(&actor.model_id) {
            findings.push(CampaignValidationError::UnknownModelReference {
                area_id: area_id.clone(),
                context: format!("actor '{}'", actor.id),
                model_id: actor.model_id.clone(),
            });
        }
        for (socket, equip_model_id) in &actor.equipment {
            if !db.models.contains(equip_model_id) {
                findings.push(CampaignValidationError::UnknownModelReference {
                    area_id: area_id.clone(),
                    context: format!("actor '{}' equipment '{}'", actor.id, socket),
                    model_id: equip_model_id.clone(),
                });
            }
        }
    }
}

fn validate_outdoor(
    db: &ContentDatabase,
    area_id: &ContentId,
    cfg: &OutdoorGeneratorConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    if !cfg.chunk_size_m.is_finite() || cfg.chunk_size_m <= 0.0 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "chunk_size_m must be finite and > 0, got {}",
                cfg.chunk_size_m
            ),
        });
    }
    if cfg.vertex_resolution < 2 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "vertex_resolution must be >= 2, got {}",
                cfg.vertex_resolution
            ),
        });
    }
    validate_noise(area_id, &cfg.noise, findings);
    validate_wind(area_id, &cfg.wind, findings);
    validate_grass(area_id, &cfg.grass, findings);
    validate_trees(area_id, &cfg.trees, findings);
    validate_buildings(area_id, &cfg.buildings, findings);

    for layer in &cfg.biome_splat_layers {
        if !layer.uv_scale.is_finite() || layer.uv_scale <= 0.0 {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!("biome layer '{}' uv_scale must be > 0", layer.id),
            });
        }
        if layer.min_elevation > layer.max_elevation || layer.min_moisture > layer.max_moisture {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!(
                    "biome layer '{}' has inverted elevation/moisture range",
                    layer.id
                ),
            });
        }
        for tex_path in [&layer.albedo_texture, &layer.normal_texture]
            .into_iter()
            .flatten()
        {
            if let Err(err) = validate_campaign_relative_path(&db.campaign_root, tex_path) {
                findings.push(CampaignValidationError::UnsafeAreaTexturePath {
                    area_id: area_id.clone(),
                    layer_id: layer.id.clone(),
                    path: tex_path.clone(),
                    reason: err.to_string(),
                });
            }
        }
    }

    validate_stamps(area_id, &cfg.stamps, findings);

    for rule in &cfg.scatter_tables {
        if rule.variants.is_empty() {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!("scatter_table '{}' variants must not be empty", rule.id),
            });
        }
        for variant in &rule.variants {
            if !variant.weight.is_finite() || variant.weight <= 0.0 {
                findings.push(CampaignValidationError::InvalidAreaParameter {
                    area_id: area_id.clone(),
                    reason: format!(
                        "scatter_table '{}' variant '{}' weight must be finite and > 0, got {}",
                        rule.id, variant.model_id, variant.weight
                    ),
                });
            }
            if !db.models.contains(&variant.model_id) {
                findings.push(CampaignValidationError::UnknownModelReference {
                    area_id: area_id.clone(),
                    context: format!("scatter_table '{}'", rule.id),
                    model_id: variant.model_id.clone(),
                });
            }
        }
        if !rule.min_spacing_m.is_finite()
            || rule.min_spacing_m <= 0.0
            || rule.scale_range.0 <= 0.0
            || rule.scale_range.0 > rule.scale_range.1
        {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!(
                    "scatter_table '{}' has invalid spacing or scale_range",
                    rule.id
                ),
            });
        }
    }
}

fn push_invalid(area_id: &ContentId, reason: String, findings: &mut Vec<CampaignValidationError>) {
    findings.push(CampaignValidationError::InvalidAreaParameter {
        area_id: area_id.clone(),
        reason,
    });
}

fn check_f32_range(
    area_id: &ContentId,
    field: &str,
    value: f32,
    min: f32,
    max: f32,
    findings: &mut Vec<CampaignValidationError>,
) {
    if !value.is_finite() || value < min || value > max {
        push_invalid(
            area_id,
            format!("{field} must be finite in {min}..={max}, got {value}"),
            findings,
        );
    }
}

fn check_u32_range(
    area_id: &ContentId,
    field: &str,
    value: u32,
    min: u32,
    max: u32,
    findings: &mut Vec<CampaignValidationError>,
) {
    if value < min || value > max {
        push_invalid(
            area_id,
            format!("{field} must be in {min}..={max}, got {value}"),
            findings,
        );
    }
}

fn check_rgba(
    area_id: &ContentId,
    field: &str,
    color: [f32; 4],
    findings: &mut Vec<CampaignValidationError>,
) {
    if color.iter().any(|c| !c.is_finite() || *c < 0.0 || *c > 1.0) {
        push_invalid(
            area_id,
            format!("{field} channels must be finite in 0.0..=1.0, got {color:?}"),
            findings,
        );
    }
}

fn check_emissive(
    area_id: &ContentId,
    field: &str,
    color: [f32; 4],
    findings: &mut Vec<CampaignValidationError>,
) {
    if color.iter().any(|c| !c.is_finite() || *c < 0.0) {
        push_invalid(
            area_id,
            format!("{field} channels must be finite and >= 0.0, got {color:?}"),
            findings,
        );
    }
}

fn validate_noise(
    area_id: &ContentId,
    noise: &TerrainNoiseConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    if noise.octaves == 0 || !noise.frequency.is_finite() || noise.frequency <= 0.0 {
        push_invalid(
            area_id,
            "terrain noise octaves must be >= 1 and frequency must be > 0".to_string(),
            findings,
        );
    }
    check_f32_range(
        area_id,
        "noise.terrace_steps",
        noise.terrace_steps,
        0.0,
        24.0,
        findings,
    );
    check_f32_range(
        area_id,
        "noise.cliff_slope_deg",
        noise.cliff_slope_deg,
        10.0,
        85.0,
        findings,
    );
}

fn validate_wind(
    area_id: &ContentId,
    wind: &WindConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    let dir_finite = wind.direction.iter().all(|v| v.is_finite());
    let dir_len_sq = wind.direction[0] * wind.direction[0] + wind.direction[1] * wind.direction[1];
    if !dir_finite || (wind.enabled && (!dir_len_sq.is_finite() || dir_len_sq <= 0.0)) {
        push_invalid(
            area_id,
            format!(
                "wind.direction must be finite and non-zero when enabled, got {:?}",
                wind.direction
            ),
            findings,
        );
    }
    check_f32_range(area_id, "wind.strength", wind.strength, 0.0, 2.0, findings);
    check_f32_range(area_id, "wind.speed", wind.speed, 0.0, 10.0, findings);
    check_f32_range(
        area_id,
        "wind.gust_strength",
        wind.gust_strength,
        0.0,
        2.0,
        findings,
    );
    check_f32_range(
        area_id,
        "wind.gust_frequency",
        wind.gust_frequency,
        0.01,
        5.0,
        findings,
    );
    check_f32_range(
        area_id,
        "wind.turbulence",
        wind.turbulence,
        0.0,
        2.0,
        findings,
    );
}

fn validate_grass(
    area_id: &ContentId,
    grass: &GrassConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    if grass.enabled && grass.layers.is_empty() {
        push_invalid(
            area_id,
            "grass.layers must not be empty when grass is enabled".to_string(),
            findings,
        );
    }
    let mut seen_ids = BTreeSet::new();
    for layer in &grass.layers {
        let prefix = format!("grass.layers['{}']", layer.id);
        if !seen_ids.insert(&layer.id) {
            push_invalid(
                area_id,
                format!("duplicate grass layer id '{}'", layer.id),
                findings,
            );
        }
        check_u32_range(
            area_id,
            &format!("{prefix}.blades_per_chunk"),
            layer.blades_per_chunk,
            0,
            20_000,
            findings,
        );
        check_u32_range(
            area_id,
            &format!("{prefix}.blades_per_patch"),
            layer.blades_per_patch,
            1,
            64,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.patch_radius_m"),
            layer.patch_radius_m,
            0.05,
            2.0,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.blade_height"),
            layer.blade_height,
            0.05,
            4.0,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.blade_width"),
            layer.blade_width,
            0.005,
            1.0,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.blade_arch"),
            layer.blade_arch,
            0.0,
            1.5,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.tip_taper"),
            layer.tip_taper,
            0.0,
            1.0,
            findings,
        );
        check_rgba(
            area_id,
            &format!("{prefix}.tint_color"),
            layer.tint_color,
            findings,
        );
        check_rgba(
            area_id,
            &format!("{prefix}.root_color"),
            layer.root_color,
            findings,
        );
        check_rgba(
            area_id,
            &format!("{prefix}.tip_color"),
            layer.tip_color,
            findings,
        );
        check_emissive(
            area_id,
            &format!("{prefix}.emissive_color"),
            layer.emissive_color,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.ground_color_blend"),
            layer.ground_color_blend,
            0.0,
            1.0,
            findings,
        );
        check_f32_range(
            area_id,
            &format!("{prefix}.wind_stiffness"),
            layer.wind_stiffness,
            0.1,
            3.0,
            findings,
        );
        if !layer.min_elevation.is_finite()
            || !layer.max_elevation.is_finite()
            || layer.min_elevation > layer.max_elevation
        {
            push_invalid(
                area_id,
                format!(
                    "{prefix} elevation range must be finite with min_elevation <= max_elevation, got ({}, {})",
                    layer.min_elevation, layer.max_elevation
                ),
                findings,
            );
        }
        check_f32_range(
            area_id,
            &format!("{prefix}.max_slope_deg"),
            layer.max_slope_deg,
            0.0,
            90.0,
            findings,
        );
        let (min_m, max_m) = layer.moisture_range;
        if !min_m.is_finite() || !max_m.is_finite() || min_m < 0.0 || min_m > max_m || max_m > 1.0 {
            push_invalid(
                area_id,
                format!(
                    "{prefix}.moisture_range must be finite with 0.0 <= min <= max <= 1.0, got ({min_m}, {max_m})"
                ),
                findings,
            );
        }
    }
}

fn validate_trees(
    area_id: &ContentId,
    trees: &TreeConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    check_f32_range(
        area_id,
        "trees.trunk_sway_scale",
        trees.trunk_sway_scale,
        0.0,
        3.0,
        findings,
    );
    check_f32_range(
        area_id,
        "trees.leaf_flutter_scale",
        trees.leaf_flutter_scale,
        0.0,
        3.0,
        findings,
    );
    check_rgba(area_id, "trees.canopy_tint", trees.canopy_tint, findings);
    check_f32_range(
        area_id,
        "trees.sun_translucency",
        trees.sun_translucency,
        0.0,
        1.0,
        findings,
    );
    check_f32_range(
        area_id,
        "trees.crown_ao_strength",
        trees.crown_ao_strength,
        0.0,
        1.0,
        findings,
    );
    check_u32_range(
        area_id,
        "trees.lod1_distance_chunks",
        trees.lod1_distance_chunks,
        1,
        8,
        findings,
    );
    check_f32_range(
        area_id,
        "trees.alpha_cutoff",
        trees.alpha_cutoff,
        0.05,
        0.95,
        findings,
    );
}

fn validate_buildings(
    area_id: &ContentId,
    buildings: &BuildingConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    check_rgba(
        area_id,
        "buildings.wall_tint",
        buildings.wall_tint,
        findings,
    );
    check_rgba(
        area_id,
        "buildings.roof_tint",
        buildings.roof_tint,
        findings,
    );
    check_rgba(
        area_id,
        "buildings.ground_weathering_color",
        buildings.ground_weathering_color,
        findings,
    );
    check_f32_range(
        area_id,
        "buildings.weathering",
        buildings.weathering,
        0.0,
        1.0,
        findings,
    );
    check_f32_range(
        area_id,
        "buildings.ground_weathering_height_m",
        buildings.ground_weathering_height_m,
        0.0,
        4.0,
        findings,
    );
    check_f32_range(
        area_id,
        "buildings.snow_coverage",
        buildings.snow_coverage,
        0.0,
        1.0,
        findings,
    );
    check_f32_range(
        area_id,
        "buildings.foundation_overgrowth",
        buildings.foundation_overgrowth,
        0.0,
        2.0,
        findings,
    );
    check_f32_range(
        area_id,
        "buildings.window_glow_intensity",
        buildings.window_glow_intensity,
        0.0,
        10.0,
        findings,
    );
    check_u32_range(
        area_id,
        "buildings.lod1_distance_chunks",
        buildings.lod1_distance_chunks,
        1,
        8,
        findings,
    );
}

fn validate_stamps(
    area_id: &ContentId,
    stamps: &[TerrainStamp],
    findings: &mut Vec<CampaignValidationError>,
) {
    for stamp in stamps {
        match stamp {
            TerrainStamp::FlattenCircle {
                radius, falloff, ..
            } if !radius.is_finite()
                || *radius <= 0.0
                || !falloff.is_finite()
                || *falloff < 0.0 =>
            {
                findings.push(CampaignValidationError::InvalidAreaParameter {
                    area_id: area_id.clone(),
                    reason: "FlattenCircle requires radius > 0 and falloff >= 0".to_string(),
                });
            }
            TerrainStamp::FlattenRect {
                half_extents,
                falloff,
                ..
            } if half_extents.iter().any(|v| !v.is_finite() || *v <= 0.0)
                || !falloff.is_finite()
                || *falloff < 0.0 =>
            {
                findings.push(CampaignValidationError::InvalidAreaParameter {
                    area_id: area_id.clone(),
                    reason: "FlattenRect requires half_extents > 0 and falloff >= 0".to_string(),
                });
            }
            TerrainStamp::RoadSpline {
                control_points,
                width,
                shoulder_width,
                ..
            } if control_points.len() < 2
                || !width.is_finite()
                || *width <= 0.0
                || !shoulder_width.is_finite()
                || *shoulder_width < 0.0 =>
            {
                findings.push(CampaignValidationError::InvalidAreaParameter {
                    area_id: area_id.clone(),
                    reason: "RoadSpline requires >= 2 control points, width > 0, shoulder >= 0"
                        .to_string(),
                });
            }
            TerrainStamp::WaterLevel { elevation, bounds }
                if !elevation.is_finite() || bounds.is_some_and(|b| b[0] > b[2] || b[1] > b[3]) =>
            {
                findings.push(CampaignValidationError::InvalidAreaParameter {
                    area_id: area_id.clone(),
                    reason: "WaterLevel requires finite elevation and ordered bounds".to_string(),
                });
            }
            _ => {}
        }
    }
}

fn validate_dungeon_wfc(
    db: &ContentDatabase,
    area_id: &ContentId,
    cfg: &DungeonWfcConfig,
    findings: &mut Vec<CampaignValidationError>,
) {
    if !cfg.tile_size_m.is_finite() || cfg.tile_size_m <= 0.0 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "tile_size_m must be finite and > 0, got {}",
                cfg.tile_size_m
            ),
        });
    }
    if !cfg.level_height_m.is_finite() || cfg.level_height_m <= 0.0 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "level_height_m must be finite and > 0, got {}",
                cfg.level_height_m
            ),
        });
    }
    if cfg.grid_bounds.contains(&0) {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: format!(
                "grid_bounds dimensions must all be > 0, got {:?}",
                cfg.grid_bounds
            ),
        });
    }
    if cfg.kit_registry.is_empty() {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: "kit_registry must contain at least one DungeonKitPiece".to_string(),
        });
    }

    let mut known_pieces = BTreeSet::new();
    for piece in &cfg.kit_registry {
        if !known_pieces.insert(&piece.id) {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!("duplicate WFC kit piece id '{}'", piece.id),
            });
        }
        if !piece.weight.is_finite() || piece.weight <= 0.0 {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!("WFC kit piece '{}' weight must be > 0", piece.id),
            });
        }
        if !db.models.contains(&piece.model_id) {
            findings.push(CampaignValidationError::UnknownModelReference {
                area_id: area_id.clone(),
                context: format!("wfc_kit_piece '{}'", piece.id),
                model_id: piece.model_id.clone(),
            });
        }
    }

    for room in &cfg.pinned_rooms {
        for cell in &room.cells {
            if cell.grid_pos[0] >= cfg.grid_bounds[0]
                || cell.grid_pos[1] >= cfg.grid_bounds[1]
                || cell.grid_pos[2] >= cfg.grid_bounds[2]
            {
                findings.push(CampaignValidationError::InvalidWfcPinnedCell {
                    area_id: area_id.clone(),
                    room: room.name.clone(),
                    reason: format!(
                        "grid_pos {:?} is outside grid_bounds {:?}",
                        cell.grid_pos, cfg.grid_bounds
                    ),
                });
            }
            if !known_pieces.contains(&cell.piece_id) {
                findings.push(CampaignValidationError::InvalidWfcPinnedCell {
                    area_id: area_id.clone(),
                    room: room.name.clone(),
                    reason: format!("unknown kit piece_id '{}'", cell.piece_id),
                });
            }
            if cell.rotation_steps >= 4 {
                findings.push(CampaignValidationError::InvalidWfcPinnedCell {
                    area_id: area_id.clone(),
                    room: room.name.clone(),
                    reason: format!(
                        "rotation_steps must be in 0..4, got {}",
                        cell.rotation_steps
                    ),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::GrassLayerConfig;

    #[test]
    fn test_validate_outdoor_sections_with_various_inputs_returns_expected() {
        let Ok(area_id) = ContentId::new("test_meadow") else {
            panic!("valid area id");
        };
        let Ok(alt_id) = ContentId::new("shore_reeds") else {
            panic!("valid layer id");
        };

        type Mutate = fn(&mut OutdoorGeneratorConfig, &ContentId);
        let cases: &[(&str, Mutate, usize)] = &[
            ("defaults_valid", |_, _| {}, 0),
            ("terrace_steps_high", |c, _| c.noise.terrace_steps = 25.0, 1),
            ("cliff_slope_low", |c, _| c.noise.cliff_slope_deg = 9.0, 1),
            (
                "wind_zero_when_enabled",
                |c, _| c.wind.direction = [0.0, 0.0],
                1,
            ),
            (
                "wind_zero_when_disabled",
                |c, _| {
                    c.wind.enabled = false;
                    c.wind.direction = [0.0, 0.0];
                },
                0,
            ),
            ("wind_gust_freq_low", |c, _| c.wind.gust_frequency = 0.0, 1),
            ("grass_empty_enabled", |c, _| c.grass.layers.clear(), 1),
            (
                "grass_empty_disabled",
                |c, _| {
                    c.grass.enabled = false;
                    c.grass.layers.clear();
                },
                0,
            ),
            (
                "grass_duplicate_ids",
                |c, _| c.grass.layers.push(GrassLayerConfig::default()),
                1,
            ),
            (
                "grass_layer_bounds",
                |c, alt| {
                    let layer = GrassLayerConfig {
                        id: alt.clone(),
                        blades_per_chunk: 20_001,
                        blades_per_patch: 0,
                        emissive_color: [-0.1, 0.0, 0.0, 0.0],
                        moisture_range: (0.8, 0.2),
                        min_elevation: 5.0,
                        max_elevation: 1.0,
                        ..GrassLayerConfig::default()
                    };
                    c.grass.layers.push(layer);
                },
                5,
            ),
            (
                "grass_emissive_hdr_allowed",
                |c, _| c.grass.layers[0].emissive_color = [2.5, 1.0, 0.2, 1.0],
                0,
            ),
            (
                "trees_out_of_range",
                |c, _| {
                    c.trees.lod1_distance_chunks = 0;
                    c.trees.alpha_cutoff = 0.99;
                },
                2,
            ),
            (
                "buildings_out_of_range",
                |c, _| {
                    c.buildings.ground_weathering_height_m = 4.5;
                    c.buildings.window_glow_intensity = 10.5;
                    c.buildings.lod1_distance_chunks = 9;
                },
                3,
            ),
        ];

        for (label, mutate, expected_count) in cases {
            let mut cfg = OutdoorGeneratorConfig {
                seed: 1,
                chunk_size_m: 32.0,
                vertex_resolution: 33,
                stream_radius_chunks: 1,
                noise: TerrainNoiseConfig::default(),
                biome_splat_layers: Vec::new(),
                scatter_tables: Vec::new(),
                stamps: Vec::new(),
                wind: WindConfig::default(),
                grass: GrassConfig::default(),
                trees: TreeConfig::default(),
                buildings: BuildingConfig::default(),
                sky: acrux_domain::areas::SkyConfig::default(),
            };
            mutate(&mut cfg, &alt_id);
            let mut findings = Vec::new();
            validate_noise(&area_id, &cfg.noise, &mut findings);
            validate_wind(&area_id, &cfg.wind, &mut findings);
            validate_grass(&area_id, &cfg.grass, &mut findings);
            validate_trees(&area_id, &cfg.trees, &mut findings);
            validate_buildings(&area_id, &cfg.buildings, &mut findings);
            assert_eq!(
                findings.len(),
                *expected_count,
                "case '{label}': unexpected findings: {findings:#?}"
            );
        }
    }
}
