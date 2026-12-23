// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Integration tests for campaign loading and cross-reference validation.

use acrux_domain::areas::AreaGenerator;
use acrux_domain::dialogue::{
    CheckKind, ChoiceCheck, DialogueAction, DialogueChoice, DialogueDatabase, DialogueNode,
    DialogueTree, SkillCheckScope,
};
use acrux_domain::models::{
    AnimationAction, AnimationClips, ColliderSpec, ModelAssetDef, ModelDatabase, ModelSockets,
};
use acrux_domain::npc::{NpcDatabase, NpcDefinition, NpcFeatures};
use acrux_domain::procedural::{
    ProceduralActorSpec, ProceduralBoulderSpec, ProceduralBuildingSpec, ProceduralModelSpec,
    ProceduralShrubSpec, ProceduralTreeSpec,
};
use acrux_domain::stats::Attribute;
use acrux_domain::types::ContentId;
use acrux_sdk::{
    CampaignValidationError, ContentDatabase, DatabaseError, Severity, Validator,
    build_rigged_avatar_glb, build_static_mesh_glb,
};
use std::collections::BTreeMap;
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
            generator: Outdoor((
                seed: 42,
                noise: (
                    octaves: 5,
                    frequency: 0.015,
                    lacunarity: 2.0,
                    persistence: 0.5,
                    amplitude: 14.0,
                    base_elevation: 2.0,
                    moisture_frequency: 0.008,
                    temperature_frequency: 0.006,
                    domain_warp_strength: 4.0,
                    terrace_steps: 0.0,
                    cliff_slope_deg: 36.0,
                ),
                wind: (
                    enabled: true,
                    direction: (0.80, 0.60),
                    strength: 0.18,
                    speed: 1.80,
                    gust_strength: 0.35,
                    gust_frequency: 0.24,
                    turbulence: 0.30,
                ),
                grass: (
                    enabled: true,
                    layers: [
                        (
                            id: "meadow_turf",
                            shape: CurvedBlade,
                            blades_per_chunk: 2400,
                            blades_per_patch: 15,
                            patch_radius_m: 0.34,
                            blade_height: 0.38,
                            blade_width: 0.045,
                            blade_arch: 0.30,
                            tip_taper: 0.12,
                            tint_color: (0.27, 0.48, 0.18, 1.0),
                            root_color: (0.10, 0.20, 0.08, 1.0),
                            tip_color: (0.42, 0.64, 0.24, 1.0),
                            emissive_color: (0.0, 0.0, 0.0, 0.0),
                            ground_color_blend: 0.75,
                            wind_stiffness: 1.0,
                            min_elevation: 0.7,
                            max_elevation: 18.0,
                            max_slope_deg: 34.0,
                            moisture_range: (0.0, 1.0),
                        ),
                    ],
                ),
                trees: (
                    enabled: true,
                    trunk_sway_scale: 1.0,
                    leaf_flutter_scale: 1.0,
                    canopy_tint: (1.0, 1.0, 1.0, 1.0),
                    sun_translucency: 0.35,
                    crown_ao_strength: 0.65,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                    alpha_cutoff: 0.45,
                ),
                buildings: (
                    enabled: true,
                    wall_tint: (1.0, 1.0, 1.0, 1.0),
                    roof_tint: (1.0, 1.0, 1.0, 1.0),
                    weathering: 0.25,
                    ground_weathering_color: (0.22, 0.36, 0.16, 1.0),
                    ground_weathering_height_m: 0.85,
                    snow_coverage: 0.0,
                    foundation_overgrowth: 1.0,
                    window_glow_intensity: 1.5,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                ),
                sky: (
                    day_sky_color: (0.42, 0.68, 0.94, 1.0),
                    dusk_dawn_sky_color: (0.85, 0.46, 0.30, 1.0),
                    night_sky_color: (0.03, 0.05, 0.12, 1.0),
                    sun_count: 1,
                    star_density: 0.7,
                    cloud_coverage: 0.4,
                ),
            )),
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
    assert_eq!(db.models.len(), 39);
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
            generator: Outdoor((
                seed: 1,
                noise: (
                    octaves: 5,
                    frequency: 0.015,
                    lacunarity: 2.0,
                    persistence: 0.5,
                    amplitude: 14.0,
                    base_elevation: 2.0,
                    moisture_frequency: 0.008,
                    temperature_frequency: 0.006,
                    domain_warp_strength: 4.0,
                    terrace_steps: 0.0,
                    cliff_slope_deg: 36.0,
                ),
                wind: (
                    enabled: true,
                    direction: (0.80, 0.60),
                    strength: 0.18,
                    speed: 1.80,
                    gust_strength: 0.35,
                    gust_frequency: 0.24,
                    turbulence: 0.30,
                ),
                grass: (
                    enabled: true,
                    layers: [
                        (
                            id: "meadow_turf",
                            shape: CurvedBlade,
                            blades_per_chunk: 2400,
                            blades_per_patch: 15,
                            patch_radius_m: 0.34,
                            blade_height: 0.38,
                            blade_width: 0.045,
                            blade_arch: 0.30,
                            tip_taper: 0.12,
                            tint_color: (0.27, 0.48, 0.18, 1.0),
                            root_color: (0.10, 0.20, 0.08, 1.0),
                            tip_color: (0.42, 0.64, 0.24, 1.0),
                            emissive_color: (0.0, 0.0, 0.0, 0.0),
                            ground_color_blend: 0.75,
                            wind_stiffness: 1.0,
                            min_elevation: 0.7,
                            max_elevation: 18.0,
                            max_slope_deg: 34.0,
                            moisture_range: (0.0, 1.0),
                        ),
                    ],
                ),
                trees: (
                    enabled: true,
                    trunk_sway_scale: 1.0,
                    leaf_flutter_scale: 1.0,
                    canopy_tint: (1.0, 1.0, 1.0, 1.0),
                    sun_translucency: 0.35,
                    crown_ao_strength: 0.65,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                    alpha_cutoff: 0.45,
                ),
                buildings: (
                    enabled: true,
                    wall_tint: (1.0, 1.0, 1.0, 1.0),
                    roof_tint: (1.0, 1.0, 1.0, 1.0),
                    weathering: 0.25,
                    ground_weathering_color: (0.22, 0.36, 0.16, 1.0),
                    ground_weathering_height_m: 0.85,
                    snow_coverage: 0.0,
                    foundation_overgrowth: 1.0,
                    window_glow_intensity: 1.5,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                ),
                sky: (
                    day_sky_color: (0.42, 0.68, 0.94, 1.0),
                    dusk_dawn_sky_color: (0.85, 0.46, 0.30, 1.0),
                    night_sky_color: (0.03, 0.05, 0.12, 1.0),
                    sun_count: 1,
                    star_density: 0.7,
                    cloud_coverage: 0.4,
                ),
            )),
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
                noise: (
                    octaves: 5,
                    frequency: 0.015,
                    lacunarity: 2.0,
                    persistence: 0.5,
                    amplitude: 14.0,
                    base_elevation: 2.0,
                    moisture_frequency: 0.008,
                    temperature_frequency: 0.006,
                    domain_warp_strength: 4.0,
                    terrace_steps: 0.0,
                    cliff_slope_deg: 36.0,
                ),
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
                        variants: [(model_id: "ghost_tree", weight: 1.0)],
                        min_spacing_m: 4.0,
                        scale_range: (0.8, 1.2),
                        slope_range_deg: (0.0, 30.0),
                        elevation_range: (0.0, 20.0),
                        moisture_range: (0.0, 1.0),
                    ),
                ],
                wind: (
                    enabled: true,
                    direction: (0.80, 0.60),
                    strength: 0.18,
                    speed: 1.80,
                    gust_strength: 0.35,
                    gust_frequency: 0.24,
                    turbulence: 0.30,
                ),
                grass: (
                    enabled: true,
                    layers: [
                        (
                            id: "meadow_turf",
                            shape: CurvedBlade,
                            blades_per_chunk: 2400,
                            blades_per_patch: 15,
                            patch_radius_m: 0.34,
                            blade_height: 0.38,
                            blade_width: 0.045,
                            blade_arch: 0.30,
                            tip_taper: 0.12,
                            tint_color: (0.27, 0.48, 0.18, 1.0),
                            root_color: (0.10, 0.20, 0.08, 1.0),
                            tip_color: (0.42, 0.64, 0.24, 1.0),
                            emissive_color: (0.0, 0.0, 0.0, 0.0),
                            ground_color_blend: 0.75,
                            wind_stiffness: 1.0,
                            min_elevation: 0.7,
                            max_elevation: 18.0,
                            max_slope_deg: 34.0,
                            moisture_range: (0.0, 1.0),
                        ),
                    ],
                ),
                trees: (
                    enabled: true,
                    trunk_sway_scale: 1.0,
                    leaf_flutter_scale: 1.0,
                    canopy_tint: (1.0, 1.0, 1.0, 1.0),
                    sun_translucency: 0.35,
                    crown_ao_strength: 0.65,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                    alpha_cutoff: 0.45,
                ),
                buildings: (
                    enabled: true,
                    wall_tint: (1.0, 1.0, 1.0, 1.0),
                    roof_tint: (1.0, 1.0, 1.0, 1.0),
                    weathering: 0.25,
                    ground_weathering_color: (0.22, 0.36, 0.16, 1.0),
                    ground_weathering_height_m: 0.85,
                    snow_coverage: 0.0,
                    foundation_overgrowth: 1.0,
                    window_glow_intensity: 1.5,
                    lod1_distance_chunks: 2,
                    cast_shadows: true,
                ),
                sky: (
                    day_sky_color: (0.42, 0.68, 0.94, 1.0),
                    dusk_dawn_sky_color: (0.85, 0.46, 0.30, 1.0),
                    night_sky_color: (0.03, 0.05, 0.12, 1.0),
                    sun_count: 1,
                    star_density: 0.7,
                    cloud_coverage: 0.4,
                ),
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

fn make_model_def(
    id: &str,
    glb_path: &str,
    procedural: Option<ProceduralModelSpec>,
    collider: ColliderSpec,
) -> ModelAssetDef {
    let Ok(id) = ContentId::new(id) else {
        panic!("valid model id '{id}'");
    };
    ModelAssetDef {
        id,
        glb_path: glb_path.to_string(),
        ahmt_path: String::new(),
        procedural,
        scene_index: 0,
        scale: 1.0,
        axis_scale: [1.0, 1.0, 1.0],
        y_offset: 0.0,
        yaw_offset_deg: 0.0,
        collider,
        sockets: ModelSockets::default(),
        animations: AnimationClips::default(),
    }
}

fn db_with_single_model(root: &Path, def: ModelAssetDef) -> ContentDatabase {
    let Ok(mut db) = ContentDatabase::load_campaign(root) else {
        panic!("minimal campaign should load");
    };
    let mut map = std::collections::BTreeMap::new();
    map.insert(def.id.clone(), def);
    let Ok(serialized) = serde_json::to_value(serde_json::json!({ "models": map })) else {
        panic!("serialize model map");
    };
    let Ok(models_db) = serde_json::from_value::<ModelDatabase>(serialized) else {
        panic!("deserialize model database");
    };
    db.models = models_db;
    db
}

#[test]
fn test_validate_models_procedural_and_glb_override_matrix() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    let actor_spec = ProceduralModelSpec::Actor(ProceduralActorSpec::default());
    let actor_rec = actor_spec.recommended_collider();
    let tree_spec = ProceduralModelSpec::Tree(ProceduralTreeSpec::default());
    let tree_rec = tree_spec.recommended_collider();
    let boulder_spec = ProceduralModelSpec::Boulder(ProceduralBoulderSpec::default());
    let building_spec = ProceduralModelSpec::Building(ProceduralBuildingSpec::default());
    let shrub_spec = ProceduralModelSpec::Shrub(ProceduralShrubSpec::default());
    let bad_tree = ProceduralModelSpec::Tree(ProceduralTreeSpec {
        height_m: 0.0,
        ..ProceduralTreeSpec::default()
    });

    let mut actor_with_anims =
        make_model_def("proc_anim", "", Some(actor_spec.clone()), actor_rec.clone());
    actor_with_anims.animations.idle = Some("idle".to_string());

    let mut tree_with_sockets =
        make_model_def("proc_sock", "", Some(tree_spec.clone()), tree_rec.clone());
    tree_with_sockets.sockets.hand_r = Some("hand_r".to_string());

    let mut actor_bad_bone =
        make_model_def("proc_bone", "", Some(actor_spec.clone()), actor_rec.clone());
    actor_bad_bone.sockets.hand_r = Some("missing_bone".to_string());

    let mut actor_good_sockets = make_model_def(
        "proc_actor",
        "",
        Some(actor_spec.clone()),
        actor_rec.clone(),
    );
    actor_good_sockets.sockets = actor_spec.default_sockets();

    type ModelCase = (&'static str, ModelAssetDef, Vec<(&'static str, Severity)>);
    let cases: Vec<ModelCase> = vec![
        ("valid_actor", actor_good_sockets, vec![]),
        (
            "valid_shrub_no_collider",
            make_model_def("proc_shrub", "", Some(shrub_spec), ColliderSpec::None),
            vec![],
        ),
        (
            "missing_procedural_spec",
            make_model_def("proc_none", "", None, ColliderSpec::None),
            vec![("invalid_proc", Severity::Error)],
        ),
        (
            "invalid_procedural_spec",
            make_model_def("proc_bad", "", Some(bad_tree), tree_rec.clone()),
            vec![("invalid_proc", Severity::Error)],
        ),
        (
            "actor_with_animations",
            actor_with_anims,
            vec![("rig_bindings", Severity::Error)],
        ),
        (
            "tree_with_sockets",
            tree_with_sockets,
            vec![("rig_bindings", Severity::Error)],
        ),
        (
            "actor_missing_socket_bone",
            actor_bad_bone,
            vec![("missing_bone", Severity::Error)],
        ),
        (
            "tree_missing_collider",
            make_model_def("tree_nocol", "", Some(tree_spec), ColliderSpec::None),
            vec![("missing_collider", Severity::Warning)],
        ),
        (
            "boulder_missing_collider",
            make_model_def("boulder_nocol", "", Some(boulder_spec), ColliderSpec::None),
            vec![("missing_collider", Severity::Warning)],
        ),
        (
            "building_missing_collider",
            make_model_def(
                "building_nocol",
                "",
                Some(building_spec),
                ColliderSpec::None,
            ),
            vec![("missing_collider", Severity::Warning)],
        ),
        (
            "actor_missing_collider",
            make_model_def(
                "actor_nocol",
                "",
                Some(actor_spec.clone()),
                ColliderSpec::None,
            ),
            vec![("missing_collider", Severity::Warning)],
        ),
        (
            "actor_height_drift",
            make_model_def(
                "actor_tall",
                "",
                Some(actor_spec.clone()),
                ColliderSpec::Capsule {
                    radius: 0.35,
                    height: 2.5,
                },
            ),
            vec![("collider_mismatch", Severity::Warning)],
        ),
        (
            "actor_radius_drift",
            make_model_def(
                "actor_wide",
                "",
                Some(actor_spec.clone()),
                ColliderSpec::Capsule {
                    radius: 0.70,
                    height: 0.40,
                },
            ),
            vec![("collider_mismatch", Severity::Warning)],
        ),
        (
            "missing_glb_override",
            make_model_def(
                "actor_override_missing",
                "assets/models/absent_override.glb",
                Some(actor_spec.clone()),
                actor_rec.clone(),
            ),
            vec![("missing_glb", Severity::Error)],
        ),
    ];

    let sample_ahmt_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acrux-terrain")
        .join("assets")
        .join("humanoid_templates")
        .join("female_regular.ahmt");
    let Ok(sample_ahmt_bytes) = std::fs::read(&sample_ahmt_path) else {
        panic!("missing sample ahmt at {}", sample_ahmt_path.display());
    };
    write_file(
        &tmp.path().join("assets/models/valid_gear.ahmt"),
        &sample_ahmt_bytes,
    );
    write_file(
        &tmp.path().join("assets/models/corrupt_gear.ahmt"),
        b"NOT_AHMT",
    );

    let mut valid_ahmt_def = make_model_def("gear_ok", "", None, ColliderSpec::None);
    valid_ahmt_def.ahmt_path = "assets/models/valid_gear.ahmt".to_string();
    let mut missing_ahmt_def = make_model_def("gear_missing", "", None, ColliderSpec::None);
    missing_ahmt_def.ahmt_path = "assets/models/absent_gear.ahmt".to_string();
    let mut corrupt_ahmt_def = make_model_def("gear_corrupt", "", None, ColliderSpec::None);
    corrupt_ahmt_def.ahmt_path = "assets/models/corrupt_gear.ahmt".to_string();

    let mut body_with_valid_template = ProceduralActorSpec::default();
    if let acrux_domain::procedural::BodyPlan::Biped(ref mut biped) =
        body_with_valid_template.body_plan
    {
        biped.template_path = Some("assets/models/valid_gear.ahmt".to_string());
    }
    let mut body_with_missing_template = ProceduralActorSpec::default();
    if let acrux_domain::procedural::BodyPlan::Biped(ref mut biped) =
        body_with_missing_template.body_plan
    {
        biped.template_path = Some("assets/models/no_such_body.ahmt".to_string());
    }
    let mut body_with_corrupt_template = ProceduralActorSpec::default();
    if let acrux_domain::procedural::BodyPlan::Biped(ref mut biped) =
        body_with_corrupt_template.body_plan
    {
        biped.template_path = Some("assets/models/corrupt_gear.ahmt".to_string());
    }

    let ahmt_cases = vec![
        ("valid_ahmt_gear", valid_ahmt_def, vec![]),
        (
            "missing_ahmt_gear",
            missing_ahmt_def,
            vec![("missing_ahmt", Severity::Error)],
        ),
        (
            "corrupt_ahmt_gear",
            corrupt_ahmt_def,
            vec![("invalid_ahmt", Severity::Error)],
        ),
        (
            "valid_biped_template_path",
            make_model_def(
                "actor_custom_body",
                "",
                Some(ProceduralModelSpec::Actor(body_with_valid_template)),
                actor_rec.clone(),
            ),
            vec![],
        ),
        (
            "missing_biped_template_path",
            make_model_def(
                "actor_missing_body",
                "",
                Some(ProceduralModelSpec::Actor(body_with_missing_template)),
                actor_rec.clone(),
            ),
            vec![("missing_ahmt", Severity::Error)],
        ),
        (
            "corrupt_biped_template_path",
            make_model_def(
                "actor_corrupt_body",
                "",
                Some(ProceduralModelSpec::Actor(body_with_corrupt_template)),
                actor_rec,
            ),
            vec![("invalid_ahmt", Severity::Error)],
        ),
    ];

    for (label, def, expected) in cases.into_iter().chain(ahmt_cases) {
        let db = db_with_single_model(tmp.path(), def);
        let found = Validator::new(&db).validate_models();
        let actual: Vec<(&str, Severity)> = found
            .iter()
            .map(|f| {
                let tag = match f {
                    CampaignValidationError::InvalidProceduralModel { .. } => "invalid_proc",
                    CampaignValidationError::ProceduralModelHasRigBindings { .. } => "rig_bindings",
                    CampaignValidationError::MissingProceduralSocketBone { .. } => "missing_bone",
                    CampaignValidationError::MissingProceduralCollider { .. } => "missing_collider",
                    CampaignValidationError::ProceduralColliderMismatch { .. } => {
                        "collider_mismatch"
                    }
                    CampaignValidationError::MissingGlbFile { .. } => "missing_glb",
                    CampaignValidationError::MissingAhmtFile { .. } => "missing_ahmt",
                    CampaignValidationError::InvalidAhmtFile { .. } => "invalid_ahmt",
                    other => panic!("unexpected finding for {label}: {other:?}"),
                };
                (tag, f.severity())
            })
            .collect();
        assert_eq!(actual, expected, "case '{label}' produced {found:?}");
    }

    let Ok(mut db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("minimal campaign should load");
    };
    let Ok(area_id) = ContentId::new("start_area") else {
        panic!("valid area id");
    };
    if let Some(area) = db.areas.get_mut(&area_id)
        && let AreaGenerator::Outdoor(cfg) = &mut area.generator
    {
        cfg.wind.strength = 5.0;
        cfg.trees.alpha_cutoff = 0.0;
    } else {
        panic!("expected outdoor start_area");
    }
    let area_findings = Validator::new(&db).validate_areas();
    let invalid_params: Vec<&str> = area_findings
        .iter()
        .filter_map(|f| match f {
            CampaignValidationError::InvalidAreaParameter { reason, .. } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(invalid_params.len(), 2, "{area_findings:?}");
    assert!(invalid_params.iter().any(|r| r.contains("wind.strength")));
    assert!(
        invalid_params
            .iter()
            .any(|r| r.contains("trees.alpha_cutoff"))
    );
}

#[test]
fn test_validate_dialogue_graph_and_service_npc_contracts_returns_expected() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());

    let Ok(dlg_id) = ContentId::new("test_dialogue") else {
        panic!("valid dialogue id");
    };
    let Ok(npc_id) = ContentId::new("service_npc") else {
        panic!("valid npc id");
    };

    let plain_node =
        |text: &str, choices: Vec<DialogueChoice>, actions: Vec<DialogueAction>| DialogueNode {
            text: text.to_string(),
            speaker: None,
            conditions: Vec::new(),
            actions,
            choices,
        };
    let plain_choice =
        |text: &str, target: Option<u16>, actions: Vec<DialogueAction>| DialogueChoice {
            text: text.to_string(),
            target,
            conditions: Vec::new(),
            actions,
            check: None,
        };

    // 1. Missing root -> Error
    let mut missing_root_nodes = BTreeMap::new();
    missing_root_nodes.insert(1, plain_node("Orphaned.", vec![], vec![]));
    let missing_root_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Elder".to_string(),
        root: 99,
        nodes: missing_root_nodes,
    };

    // 2. Broken choice target -> Error
    let mut broken_choice_nodes = BTreeMap::new();
    broken_choice_nodes.insert(
        1,
        plain_node(
            "Hello.",
            vec![plain_choice("Go to missing.", Some(42), vec![])],
            vec![],
        ),
    );
    let broken_choice_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Elder".to_string(),
        root: 1,
        nodes: broken_choice_nodes,
    };

    // 3. Broken check failure target -> Error
    let mut broken_check_nodes = BTreeMap::new();
    broken_check_nodes.insert(
        1,
        plain_node(
            "State your business.",
            vec![DialogueChoice {
                text: "Persuade.".to_string(),
                target: None,
                conditions: Vec::new(),
                actions: vec![],
                check: Some(ChoiceCheck {
                    kind: CheckKind::Stat {
                        attribute: Attribute::Personality,
                    },
                    dc: 10,
                    scope: SkillCheckScope::BestInParty,
                    on_success: Some(2),
                    on_failure: Some(77),
                    success_actions: vec![],
                    failure_actions: vec![],
                }),
            }],
            vec![],
        ),
    );
    broken_check_nodes.insert(2, plain_node("Pass.", vec![], vec![]));
    let broken_check_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Guard".to_string(),
        root: 1,
        nodes: broken_check_nodes,
    };

    // 4. Unreachable node -> Warning
    let mut unreachable_nodes = BTreeMap::new();
    unreachable_nodes.insert(1, plain_node("Root.", vec![], vec![]));
    unreachable_nodes.insert(2, plain_node("Unreachable.", vec![], vec![]));
    let unreachable_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Elder".to_string(),
        root: 1,
        nodes: unreachable_nodes,
    };

    // 5. Merchant NPC with dialogue missing OpenMerchant -> Warning
    let mut plain_nodes = BTreeMap::new();
    plain_nodes.insert(
        1,
        plain_node(
            "Welcome.",
            vec![plain_choice("Farewell.", None, vec![])],
            vec![],
        ),
    );
    let plain_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Merchant".to_string(),
        root: 1,
        nodes: plain_nodes,
    };
    let merchant_npc = NpcDefinition {
        id: npc_id.clone(),
        name: "Merchant".to_string(),
        description: String::new(),
        model_id: None,
        dialogue_id: Some(dlg_id.clone()),
        quest_ids: Vec::new(),
        faction: None,
        features: NpcFeatures {
            is_merchant: true,
            ..NpcFeatures::default()
        },
        stock_template: None,
        service_catalog: Default::default(),
        economy: Default::default(),
        training_fee_base: 0,
        scripts: Default::default(),
        combat_switch: None,
        suppress_flag: None,
    };

    // 6. Trainer NPC with dialogue containing OpenTraining -> clean
    let mut trainer_nodes = BTreeMap::new();
    trainer_nodes.insert(
        1,
        plain_node(
            "Ready to train?",
            vec![plain_choice(
                "Train me.",
                None,
                vec![DialogueAction::OpenTraining(npc_id.clone())],
            )],
            vec![],
        ),
    );
    let trainer_tree = DialogueTree {
        id: dlg_id.clone(),
        speaker: "Trainer".to_string(),
        root: 1,
        nodes: trainer_nodes,
    };
    let trainer_npc = NpcDefinition {
        id: npc_id,
        name: "Trainer".to_string(),
        description: String::new(),
        model_id: None,
        dialogue_id: Some(dlg_id),
        quest_ids: Vec::new(),
        faction: None,
        features: NpcFeatures {
            is_trainer: true,
            ..NpcFeatures::default()
        },
        stock_template: None,
        service_catalog: Default::default(),
        economy: Default::default(),
        training_fee_base: 0,
        scripts: Default::default(),
        combat_switch: None,
        suppress_flag: None,
    };

    type DialogueValidationCase<'a> = (
        &'a str,
        DialogueTree,
        Vec<NpcDefinition>,
        Vec<(&'a str, Severity)>,
    );

    let cases: Vec<DialogueValidationCase<'_>> = vec![
        (
            "missing_root",
            missing_root_tree,
            vec![],
            vec![
                ("missing_root", Severity::Error),
                ("unreachable_node", Severity::Warning),
            ],
        ),
        (
            "broken_choice_target",
            broken_choice_tree,
            vec![],
            vec![("broken_target:choice", Severity::Error)],
        ),
        (
            "broken_check_failure_target",
            broken_check_tree,
            vec![],
            vec![("broken_target:check.on_failure", Severity::Error)],
        ),
        (
            "unreachable_node",
            unreachable_tree,
            vec![],
            vec![("unreachable_node", Severity::Warning)],
        ),
        (
            "merchant_missing_open_merchant",
            plain_tree,
            vec![merchant_npc],
            vec![("missing_npc_service:Merchant", Severity::Warning)],
        ),
        (
            "trainer_with_open_training",
            trainer_tree,
            vec![trainer_npc],
            vec![],
        ),
    ];

    let Ok(base_db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("failed to load minimal campaign");
    };

    for (label, tree, npcs, expected) in cases {
        let Ok(npc_ron) = ron::to_string(&npcs) else {
            panic!("failed to serialize npcs for {label}");
        };
        let Ok(npc_db) = NpcDatabase::from_ron(&npc_ron) else {
            panic!("failed to parse npcs for {label}");
        };
        let mut db = base_db.clone();
        db.rules.dialogues = DialogueDatabase::default();
        db.rules.dialogues.insert(tree);
        db.rules.npcs = npc_db;
        let found = Validator::new(&db).validate_rules();
        let actual: Vec<(String, Severity)> = found
            .iter()
            .map(|f| {
                let tag = match f {
                    CampaignValidationError::MissingDialogueRoot { .. } => {
                        "missing_root".to_string()
                    }
                    CampaignValidationError::BrokenDialogueTarget { slot, .. } => {
                        format!("broken_target:{slot}")
                    }
                    CampaignValidationError::UnreachableDialogueNode { .. } => {
                        "unreachable_node".to_string()
                    }
                    CampaignValidationError::MissingNpcServiceAction {
                        missing_services, ..
                    } => format!("missing_npc_service:{missing_services}"),
                    other => panic!("unexpected finding for {label}: {other:?}"),
                };
                (tag, f.severity())
            })
            .collect();
        let expected_owned: Vec<(String, Severity)> = expected
            .into_iter()
            .map(|(t, s)| (t.to_string(), s))
            .collect();
        assert_eq!(actual, expected_owned, "case '{label}' produced {found:?}");
    }
}

#[test]
fn test_validate_party_portraits_and_lore_with_various_inputs_returns_expected() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    build_minimal_valid_campaign(tmp.path());
    write_file(
        &tmp.path().join("data/characters.ron"),
        br#"(characters: [(id: "hero", name: "Hero", model_id: "hero", in_party: true)])"#,
    );
    write_file(&tmp.path().join("assets/portraits/hero.png"), b"png");
    write_file(&tmp.path().join("assets/portraits/bad.bmp"), b"bmp");
    write_file(
        &tmp.path().join("data/lore/hero.ron"),
        br#"(backstory: "Hero of the vale.", profile: (title: "Knight"))"#,
    );
    write_file(&tmp.path().join("data/lore/bad.ron"), b"(backstory: 123)");

    let Ok(base_db) = ContentDatabase::load_campaign(tmp.path()) else {
        panic!("failed to load minimal campaign");
    };

    // (label, in_party, portrait_path, lore_file, expected_tags)
    let cases = [
        (
            "valid_member",
            true,
            Some("assets/portraits/hero.png"),
            Some("data/lore/hero.ron"),
            vec![],
        ),
        (
            "unsupported_portrait_ext",
            true,
            Some("assets/portraits/bad.bmp"),
            None,
            vec!["portrait"],
        ),
        (
            "missing_portrait_file",
            true,
            Some("assets/portraits/missing.png"),
            None,
            vec!["portrait"],
        ),
        (
            "traversal_portrait",
            true,
            Some("../evil.png"),
            None,
            vec!["portrait"],
        ),
        (
            "malformed_lore_ron",
            true,
            None,
            Some("data/lore/bad.ron"),
            vec!["lore"],
        ),
        (
            "missing_lore_file",
            true,
            None,
            Some("data/lore/missing.ron"),
            vec!["lore"],
        ),
        (
            "recruit_invalid_portrait_and_lore",
            false,
            Some("assets/portraits/missing.png"),
            Some("data/lore/bad.ron"),
            vec!["portrait", "lore"],
        ),
    ];

    for (label, in_party, portrait_path, lore_file, expected) in cases {
        let mut db = base_db.clone();
        let Some(party) = db.party.as_mut() else {
            panic!("minimal campaign has party");
        };
        let mut member = party.members[0].clone();
        member.in_party = in_party;
        member.portrait_path = portrait_path.map(ToString::to_string);
        member.lore_file = lore_file.map(ToString::to_string);
        if in_party {
            party.members[0] = member;
        } else {
            let Ok(ally_id) = acrux_domain::types::ContentId::new("ally") else {
                panic!("valid id");
            };
            member.id = ally_id;
            party.recruits.push(member);
        }

        let findings = Validator::new(&db).validate_all();
        let actual: Vec<&'static str> = findings
            .iter()
            .filter_map(|f| match f {
                CampaignValidationError::InvalidCharacterPortrait { .. } => Some("portrait"),
                CampaignValidationError::InvalidCharacterLore { .. } => Some("lore"),
                _ => None,
            })
            .collect();
        assert_eq!(actual, expected, "case '{label}' produced {findings:?}");
    }
}

#[test]
fn test_validate_npc_combat_switch_with_various_inputs_returns_expected()
-> Result<(), Box<dyn std::error::Error>> {
    use acrux_domain::dialogue::{DialogueDatabase, DialogueTree};
    use acrux_domain::npc::{
        CombatEventType, MAX_SUPPORT_MONSTERS, NpcCombatSwitch, NpcDatabase, NpcDefinition,
    };

    let dir = tempfile::tempdir()?;
    build_minimal_valid_campaign(dir.path());
    let base_db = ContentDatabase::load_campaign(dir.path())?;
    let goblin = ContentId::new("goblin")?;
    let missing_monster = ContentId::new("missing_monster")?;
    let npc_id = ContentId::new("test_switch_npc")?;
    let dlg_id = ContentId::new("test_switch_dlg")?;

    let model_id = base_db
        .models
        .iter()
        .next()
        .ok_or("minimal campaign has at least one model")?
        .0
        .clone();
    let monsters_db = acrux_domain::combat::monster::MonsterDatabase::from_ron_str(&format!(
        r#"[(id: "goblin", name: "Goblin", model_id: "{model_id}", level: 1, max_hp: 10, armor_class: 12, attacks: [(name: "Hit", damage: (count: 1, sides: 4, bonus: 0))])]"#
    ))?;

    let triggered_tree: DialogueTree = ron::from_str(
        r#"(id: "test_switch_dlg", speaker: "Guard", root: 1, nodes: {
            1: (text: "Halt!", choices: [(text: "Fight!", actions: [SetFlag(flag: "go_fight", value: true)])])
        })"#,
    )?;
    let untriggered_tree: DialogueTree = ron::from_str(
        r#"(id: "test_switch_dlg", speaker: "Guard", root: 1, nodes: {
            1: (text: "Halt!", choices: [(text: "Leave.")])
        })"#,
    )?;

    let too_many_supports = vec![goblin.clone(); MAX_SUPPORT_MONSTERS + 1];

    type SwitchValidationCase<'a> = (
        &'a str,
        Option<NpcCombatSwitch>,
        Option<DialogueTree>,
        Vec<&'a str>,
    );
    let cases: [SwitchValidationCase<'_>; 7] = [
        (
            "valid_with_support_and_dialogue",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: goblin.clone(),
                support_monsters: vec![goblin.clone()],
                defeat_flag: Some("go_defeated".to_string()),
                combat_type: CombatEventType::Boss,
            }),
            Some(triggered_tree.clone()),
            vec![],
        ),
        (
            "unknown_primary_monster",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: missing_monster.clone(),
                support_monsters: vec![],
                defeat_flag: None,
                combat_type: CombatEventType::Normal,
            }),
            Some(triggered_tree.clone()),
            vec!["unknown_ref"],
        ),
        (
            "unknown_support_monster",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: goblin.clone(),
                support_monsters: vec![missing_monster],
                defeat_flag: None,
                combat_type: CombatEventType::Normal,
            }),
            Some(triggered_tree.clone()),
            vec!["unknown_ref"],
        ),
        (
            "too_many_supports",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: goblin.clone(),
                support_monsters: too_many_supports,
                defeat_flag: None,
                combat_type: CombatEventType::Normal,
            }),
            Some(triggered_tree.clone()),
            vec!["invalid_switch"],
        ),
        (
            "empty_trigger_flag",
            Some(NpcCombatSwitch {
                trigger_flag: "   ".to_string(),
                monster_id: goblin.clone(),
                support_monsters: vec![],
                defeat_flag: None,
                combat_type: CombatEventType::Normal,
            }),
            Some(triggered_tree.clone()),
            vec!["invalid_switch"],
        ),
        (
            "defeat_equals_trigger",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: goblin,
                support_monsters: vec![],
                defeat_flag: Some("go_fight".to_string()),
                combat_type: CombatEventType::Normal,
            }),
            Some(triggered_tree),
            vec!["invalid_switch"],
        ),
        (
            "untriggered_dialogue_warning",
            Some(NpcCombatSwitch {
                trigger_flag: "go_fight".to_string(),
                monster_id: ContentId::new("goblin")?,
                support_monsters: vec![],
                defeat_flag: None,
                combat_type: CombatEventType::Normal,
            }),
            Some(untriggered_tree),
            vec!["untriggered"],
        ),
    ];

    for (label, switch, tree, expected) in cases {
        let mut db = base_db.clone();
        db.rules.monsters = monsters_db.clone();
        if let Some(t) = tree {
            let mut dlgs: Vec<_> = db.rules.dialogues.iter().cloned().collect();
            dlgs.push(t);
            db.rules.dialogues = DialogueDatabase::from_ron_str(&ron::to_string(&dlgs)?)?;
        }
        let mut npcs: Vec<_> = db.rules.npcs.iter().cloned().collect();
        npcs.push(NpcDefinition {
            id: npc_id.clone(),
            name: "Guard".to_string(),
            description: String::new(),
            model_id: None,
            dialogue_id: Some(dlg_id.clone()),
            quest_ids: Vec::new(),
            faction: None,
            features: Default::default(),
            stock_template: None,
            service_catalog: Default::default(),
            economy: Default::default(),
            training_fee_base: 0,
            scripts: Default::default(),
            combat_switch: switch,
            suppress_flag: None,
        });
        db.rules.npcs = NpcDatabase::from_ron(&ron::to_string(&npcs)?)?;

        let findings = Validator::new(&db).validate_all();
        let actual: Vec<&'static str> = findings
            .iter()
            .filter_map(|f| match f {
                CampaignValidationError::InvalidNpcCombatSwitch { .. } => Some("invalid_switch"),
                CampaignValidationError::UntriggeredNpcCombatSwitch { .. } => Some("untriggered"),
                CampaignValidationError::UnknownRulesReference {
                    field,
                    target_kind: "monster",
                    ..
                } if field.starts_with("combat_switch.") => Some("unknown_ref"),
                _ => None,
            })
            .collect();
        assert_eq!(actual, expected, "case '{label}' produced {findings:?}");
    }
    Ok(())
}
