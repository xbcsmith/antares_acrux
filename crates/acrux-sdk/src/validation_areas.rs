// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Area parameter, WFC pinned cell, texture path, and model cross-reference checks.

use crate::database::ContentDatabase;
use crate::validation::CampaignValidationError;
use crate::validation_ai::validate_area_ai;
use crate::validation_session::validate_area_session;
use acrux_domain::areas::{
    AreaDefinition, AreaGenerator, DungeonWfcConfig, OutdoorGeneratorConfig, TerrainStamp,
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
    if cfg.noise.octaves == 0 || !cfg.noise.frequency.is_finite() || cfg.noise.frequency <= 0.0 {
        findings.push(CampaignValidationError::InvalidAreaParameter {
            area_id: area_id.clone(),
            reason: "terrain noise octaves must be >= 1 and frequency must be > 0".to_string(),
        });
    }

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
        if !db.models.contains(&rule.model_id) {
            findings.push(CampaignValidationError::UnknownModelReference {
                area_id: area_id.clone(),
                context: format!("scatter_table '{}'", rule.id),
                model_id: rule.model_id.clone(),
            });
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
