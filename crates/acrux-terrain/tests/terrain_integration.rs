// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Integration tests for `acrux-terrain` biome splat layers, custom WFC socket
//! connections, and edge-case validation.

use acrux_domain::areas::{
    BiomeSplatLayer, BuildingConfig, DungeonKitPiece, DungeonPieceSockets, DungeonWfcConfig,
    GrassConfig, OutdoorGeneratorConfig, PinnedCell, PinnedRoom, SkyConfig, TerrainNoiseConfig,
    TerrainStamp, TreeConfig, WindConfig,
};
use acrux_domain::types::ContentId;
use acrux_terrain::{TerrainSampler, WfcError, generate_wfc_dungeon};

fn cid(s: &str) -> ContentId {
    let Ok(id) = ContentId::new(s) else {
        panic!("valid test ContentId '{s}'");
    };
    id
}

fn splat_layer(
    id: &str,
    elev: (f32, f32),
    max_slope_deg: f32,
    moisture: (f32, f32),
) -> BiomeSplatLayer {
    BiomeSplatLayer {
        id: cid(id),
        name: id.to_string(),
        albedo_color: [0.5, 0.5, 0.5, 1.0],
        roughness: 0.8,
        uv_scale: 0.25,
        min_elevation: elev.0,
        max_elevation: elev.1,
        max_slope_deg,
        min_moisture: moisture.0,
        max_moisture: moisture.1,
        albedo_texture: None,
        normal_texture: None,
    }
}

#[test]
fn test_custom_biome_splat_layers_and_road_channel_boost() {
    let cfg = OutdoorGeneratorConfig {
        seed: 777,
        chunk_size_m: 32.0,
        vertex_resolution: 17,
        stream_radius_chunks: 1,
        noise: TerrainNoiseConfig::default(),
        biome_splat_layers: vec![
            splat_layer("grass", (-5.0, 12.0), 30.0, (0.3, 1.0)),
            splat_layer("rock", (-50.0, 100.0), 90.0, (0.0, 1.0)),
            splat_layer("dirt_road", (-10.0, 20.0), 40.0, (0.0, 1.0)),
            splat_layer("snow", (14.0, 60.0), 50.0, (0.0, 1.0)),
        ],
        scatter_tables: Vec::new(),
        stamps: vec![TerrainStamp::RoadSpline {
            control_points: vec![[0.0, 4.0, -20.0], [0.0, 4.0, 20.0]],
            width: 4.0,
            shoulder_width: 2.0,
            conform_terrain: false,
        }],
        wind: WindConfig::default(),
        grass: GrassConfig::default(),
        trees: TreeConfig::default(),
        buildings: BuildingConfig::default(),
        sky: SkyConfig::default(),
    };

    let Ok(sampler) = TerrainSampler::new(cfg) else {
        panic!("valid config");
    };
    let on_road = sampler.sample(0.0, 0.0);
    assert!((on_road.height - 4.0).abs() < 1e-5);
    assert!((on_road.road_mask - 1.0).abs() < 1e-5);

    let weights = sampler.compute_splat_weights(&on_road);
    assert!((weights[2] - 1.0).abs() < 1e-5);
    assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
}

#[test]
fn test_wfc_explicit_socket_connections_and_validation_errors() {
    let base_piece = DungeonKitPiece {
        id: cid("pillar_base"),
        model_id: cid("m_base"),
        sockets: DungeonPieceSockets {
            x_pos: "air".to_string(),
            x_neg: "air".to_string(),
            z_pos: "air".to_string(),
            z_neg: "air".to_string(),
            y_pos: "cap_a".to_string(),
            y_neg: "floor".to_string(),
        },
        weight: 1.0,
        allow_rotations: false,
    };
    let cap_piece = DungeonKitPiece {
        id: cid("pillar_cap"),
        model_id: cid("m_cap"),
        sockets: DungeonPieceSockets {
            x_pos: "air".to_string(),
            x_neg: "air".to_string(),
            z_pos: "air".to_string(),
            z_neg: "air".to_string(),
            y_pos: "ceil".to_string(),
            y_neg: "cap_b".to_string(),
        },
        weight: 1.0,
        allow_rotations: true,
    };

    let cfg = DungeonWfcConfig {
        seed: 55,
        tile_size_m: 4.0,
        level_height_m: 4.0,
        grid_bounds: [2, 2, 2],
        max_retries: 32,
        kit_registry: vec![base_piece.clone(), cap_piece],
        socket_connections: vec![("cap_a".to_string(), "cap_b".to_string())],
        pinned_rooms: vec![PinnedRoom {
            name: "base_pin".to_string(),
            cells: vec![PinnedCell {
                grid_pos: [0, 0, 0],
                piece_id: cid("pillar_base"),
                rotation_steps: 0,
            }],
        }],
    };
    let Ok(layout) = generate_wfc_dungeon(&cfg) else {
        panic!("explicit socket connection should allow vertical stacking");
    };
    assert_eq!(layout.pieces.len(), 8);

    let mut empty = cfg.clone();
    empty.kit_registry.clear();
    assert!(matches!(
        generate_wfc_dungeon(&empty),
        Err(WfcError::EmptyKitRegistry)
    ));

    let mut bad_bounds = cfg.clone();
    bad_bounds.grid_bounds = [2, 0, 2];
    assert!(matches!(
        generate_wfc_dungeon(&bad_bounds),
        Err(WfcError::InvalidGridBounds([2, 0, 2]))
    ));

    let mut oob = cfg.clone();
    oob.pinned_rooms[0].cells[0].grid_pos = [9, 0, 0];
    assert!(matches!(
        generate_wfc_dungeon(&oob),
        Err(WfcError::PinnedCellOutOfBounds { .. })
    ));

    let mut bad_rot = cfg.clone();
    bad_rot.pinned_rooms[0].cells[0].rotation_steps = 1;
    assert!(matches!(
        generate_wfc_dungeon(&bad_rot),
        Err(WfcError::InvalidPinnedRotation { .. })
    ));

    let mut unknown_pin = cfg.clone();
    unknown_pin.pinned_rooms[0].cells[0].piece_id = cid("missing_piece");
    assert!(matches!(
        generate_wfc_dungeon(&unknown_pin),
        Err(WfcError::UnknownPinnedPiece { .. })
    ));

    let mut dup = cfg;
    dup.kit_registry.push(base_piece);
    assert!(matches!(
        generate_wfc_dungeon(&dup),
        Err(WfcError::DuplicatePieceId(_))
    ));
}
