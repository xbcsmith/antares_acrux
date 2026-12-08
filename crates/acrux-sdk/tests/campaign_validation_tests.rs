// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Integration tests for campaign loading and cross-reference validation.

use acrux_domain::models::AnimationAction;
use acrux_domain::types::ContentId;
use acrux_sdk::{
    CampaignValidationError, ContentDatabase, DatabaseError, Validator, build_rigged_avatar_glb,
    build_static_mesh_glb,
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn workspace_test_campaign_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("data")
        .join("test_campaign")
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        panic!("failed to create dir {}: {err}", parent.display());
    }
    if let Err(err) = std::fs::write(path, bytes) {
        panic!("failed to write {}: {err}", path.display());
    }
}

fn build_minimal_valid_campaign(root: &Path) {
    write_file(
        &root.join("campaign.ron"),
        br#"(
            id: "mini",
            name: "Mini Campaign",
            version: "0.1.0",
            author: "Tester",
            description: "Minimal fixture",
            starting_area: "start_area",
        )"#,
    );
    write_file(
        &root.join("data/models.ron"),
        br#"[
            (
                id: "hero",
                glb_path: "assets/models/hero.glb",
                sockets: (hand_r: Some("hand_r")),
                animations: (idle: Some("idle")),
            ),
            (
                id: "sword",
                glb_path: "assets/models/sword.glb",
            ),
        ]"#,
    );
    write_file(
        &root.join("assets/models/hero.glb"),
        &build_rigged_avatar_glb("hero", [0.3, 0.4, 0.6, 1.0]),
    );
    write_file(
        &root.join("assets/models/sword.glb"),
        &build_static_mesh_glb("sword", [0.05, 0.5, 0.05], [0.7, 0.7, 0.7, 1.0], 0.3, 0.8),
    );
    write_file(
        &root.join("data/areas/start_area.ron"),
        br#"(
            id: "start_area",
            name: "Start",
            is_outdoor: true,
            generator: Outdoor((seed: 42)),
        )"#,
    );
}

#[test]
fn test_validate_real_test_campaign_passes_with_zero_errors() {
    let dir = workspace_test_campaign_dir();
    let Ok(db) = ContentDatabase::load_campaign(&dir) else {
        panic!("failed to load data/test_campaign from {}", dir.display());
    };

    assert_eq!(db.metadata.id.as_str(), "test_campaign");
    assert_eq!(db.models.len(), 24);
    assert_eq!(db.audio.clips.len(), 14);
    assert_eq!(db.party.as_ref().map(|p| p.members.len()), Some(6));
    assert_eq!(db.areas.len(), 2);
    assert!(db.starting_area().is_some());

    let Ok(meadow_id) = ContentId::new("outdoor_meadow") else {
        panic!("invalid id");
    };
    let Ok(crypt_id) = ContentId::new("dungeon_crypt") else {
        panic!("invalid id");
    };
    assert!(db.area(&meadow_id).is_some());
    assert!(db.area(&crypt_id).is_some());

    let findings = Validator::new(&db).validate_all();
    assert!(
        findings.is_empty(),
        "expected 0 validation findings for data/test_campaign, got: {findings:#?}"
    );
    assert!(!Validator::has_errors(&findings));
}

#[test]
fn test_load_campaign_defaults_config_and_rejects_duplicate_area_ids() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    let Ok(db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("expected minimal campaign without config.ron to load");
    };
    assert_eq!(db.config.terrain_stream_radius, 1);

    write_file(
        &tmp.path().join("data/areas/z_duplicate.ron"),
        br#"(
            id: "start_area",
            name: "Duplicate",
            is_outdoor: true,
            generator: Outdoor((seed: 1)),
        )"#,
    );
    let dup = ContentDatabase::load_campaign(tmp.path());
    assert!(matches!(dup, Err(DatabaseError::DuplicateAreaId { .. })));
}

#[test]
fn test_validator_detects_missing_starting_area() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());
    write_file(
        &tmp.path().join("campaign.ron"),
        br#"(
            id: "mini",
            name: "Mini",
            version: "0.1.0",
            author: "Tester",
            description: "Missing start",
            starting_area: "nonexistent_zone",
        )"#,
    );

    let Ok(db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("load should succeed");
    };
    let findings = Validator::new(&db).validate_all();
    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::MissingStartingArea { area_id }
        if area_id.as_str() == "nonexistent_zone"
    )));
}

#[test]
fn test_validator_detects_missing_traversal_and_invalid_glb_files() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    write_file(
        &tmp.path().join("data/models.ron"),
        br#"[
            (id: "missing_mesh", glb_path: "assets/models/does_not_exist.glb"),
            (id: "escape_mesh", glb_path: "../escape.glb"),
            (id: "corrupt_mesh", glb_path: "assets/models/corrupt.glb"),
            (id: "bad_scene", glb_path: "assets/models/sword.glb", scene_index: 5),
        ]"#,
    );
    write_file(&tmp.path().join("assets/models/corrupt.glb"), b"NOT_A_GLB");

    let Ok(db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("load should succeed");
    };
    let findings = Validator::new(&db).validate_models();

    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::MissingGlbFile { model_id, .. }
        if model_id.as_str() == "missing_mesh"
    )));
    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::UnsafeModelPath { model_id, .. }
        if model_id.as_str() == "escape_mesh"
    )));
    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::InvalidGlbFile { model_id, .. }
        if model_id.as_str() == "corrupt_mesh"
    )));
    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::InvalidGlbSceneIndex { model_id, scene_index: 5, available_scenes: 1 }
        if model_id.as_str() == "bad_scene"
    )));
}

#[test]
fn test_validator_detects_missing_socket_bone_and_animation_clip() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    write_file(
        &tmp.path().join("data/models.ron"),
        br#"[
            (
                id: "hero",
                glb_path: "assets/models/hero.glb",
                sockets: (hand_r: Some("nonexistent_bone")),
                animations: (cast: Some("missing_cast_clip")),
            ),
        ]"#,
    );

    let Ok(db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("load should succeed");
    };
    let findings = Validator::new(&db).validate_models();

    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::MissingGlbSocketBone { bone_name, .. }
        if bone_name == "nonexistent_bone"
    )));
    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::MissingGlbAnimationClip { action: AnimationAction::Cast, clip_name, .. }
        if clip_name == "missing_cast_clip"
    )));
}

#[test]
fn test_validator_detects_unknown_models_and_bad_area_configs() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    write_file(
        &tmp.path().join("data/areas/start_area.ron"),
        br#"(
            id: "start_area",
            name: "Broken Meadow",
            is_outdoor: true,
            generator: Outdoor((
                seed: 7,
                biome_splat_layers: [
                    (
                        id: "bad_layer",
                        name: "Bad",
                        albedo_color: (0.2, 0.5, 0.2, 1.0),
                        roughness: 0.8,
                        uv_scale: 0.25,
                        min_elevation: 0.0,
                        max_elevation: 10.0,
                        max_slope_deg: 30.0,
                        min_moisture: 0.0,
                        max_moisture: 1.0,
                        albedo_texture: Some("../../secret.png"),
                    ),
                ],
                scatter_tables: [
                    (
                        id: "bad_scatter",
                        model_id: "ghost_tree",
                        min_spacing_m: 4.0,
                        scale_range: (0.8, 1.2),
                        slope_range_deg: (0.0, 30.0),
                        elevation_range: (0.0, 20.0),
                        moisture_range: (0.0, 1.0),
                    ),
                ],
            )),
            placed_structures: [
                (
                    id: "bad_struct",
                    model_id: "ghost_pillar",
                    position: ((0.0, 0.0, 0.0)),
                ),
            ],
            actors: [
                (
                    id: "bad_actor",
                    name: "Ghost",
                    model_id: "ghost_hero",
                    position: ((1.0, 0.0, 1.0)),
                    equipment: { "hand_r": "ghost_blade" },
                ),
            ],
        )"#,
    );

    write_file(
        &tmp.path().join("data/areas/bad_crypt.ron"),
        br#"(
            id: "bad_crypt",
            name: "Bad Crypt",
            is_outdoor: false,
            generator: DungeonWfc((
                seed: 1,
                grid_bounds: (3, 1, 3),
                kit_registry: [
                    (
                        id: "bad_piece",
                        model_id: "ghost_tile",
                        sockets: (
                            x_pos: "open", x_neg: "open",
                            z_pos: "open", z_neg: "open",
                            y_pos: "ceil", y_neg: "floor",
                        ),
                    ),
                ],
                pinned_rooms: [
                    (
                        name: "oob_room",
                        cells: [
                            (grid_pos: (9, 0, 0), piece_id: "missing_piece", rotation_steps: 5),
                        ],
                    ),
                ],
            )),
        )"#,
    );

    let Ok(db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("load should succeed");
    };
    let findings = Validator::new(&db).validate_areas();

    for unknown in [
        "ghost_tree",
        "ghost_pillar",
        "ghost_hero",
        "ghost_blade",
        "ghost_tile",
    ] {
        assert!(
            findings.iter().any(|f| matches!(
                f,
                CampaignValidationError::UnknownModelReference { model_id, .. }
                if model_id.as_str() == unknown
            )),
            "expected UnknownModelReference for '{unknown}', got: {findings:#?}"
        );
    }

    assert!(findings.iter().any(|f| matches!(
        f,
        CampaignValidationError::UnsafeAreaTexturePath { layer_id, .. }
        if layer_id.as_str() == "bad_layer"
    )));

    let pinned_errors = findings
        .iter()
        .filter(|f| matches!(f, CampaignValidationError::InvalidWfcPinnedCell { .. }))
        .count();
    assert_eq!(pinned_errors, 3);
}
