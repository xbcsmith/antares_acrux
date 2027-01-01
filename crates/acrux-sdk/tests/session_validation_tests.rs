// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tests for config, party, interactable, audio, AI, and NavMesh validation rules.

use acrux_domain::ai::{AiBehavior, RouteMode};
use acrux_domain::areas::{AreaActorSpawn, AreaDefinition};
use acrux_domain::audio::AudioBus;
use acrux_domain::interaction::PropKind;
use acrux_domain::models::AnimationAction;
use acrux_domain::types::{ContentId, WorldPos};
use acrux_sdk::{
    CampaignValidationError as Finding, ContentDatabase, DatabaseError, Severity, Validator,
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn campaign_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign")
}

/// The real test campaign, which validates cleanly and is mutated per test.
fn database() -> ContentDatabase {
    match ContentDatabase::load_campaign(&campaign_dir()) {
        Ok(db) => db,
        Err(err) => panic!("data/test_campaign must load: {err}"),
    }
}

/// Drops companions, banter, and companion-referencing dialogues, which
/// reference party members these tests remove. Keeps all NPC dialogue trees.
fn without_party_content(db: &mut ContentDatabase) {
    db.rules.companions = Default::default();
    db.rules.banter = Default::default();
    let stub_wayfarer = r#"[(id: "wayfarer_challenge", speaker: "Wary Wayfarer", root: 1, nodes: { 1: (text: "hi", actions: [SetFlag(flag: "wayfarer_combat_triggered", value: true)]) })]"#;
    let stub_tree = match acrux_domain::dialogue::DialogueDatabase::from_ron_str(stub_wayfarer) {
        Ok(dialogues) => dialogues,
        Err(err) => panic!("stub wayfarer tree must parse: {err}"),
    };
    let mut kept = acrux_domain::dialogue::DialogueDatabase::default();
    for tree in db.rules.dialogues.iter() {
        if tree.id.as_str() != "seraphine_confession" && tree.id.as_str() != "wayfarer_challenge" {
            kept.insert(tree.clone());
        }
    }
    for tree in stub_tree.iter() {
        kept.insert(tree.clone());
    }
    db.rules.dialogues = kept;
}

fn id(value: &str) -> ContentId {
    match ContentId::new(value) {
        Ok(id) => id,
        Err(err) => panic!("invalid id '{value}': {err}"),
    }
}

fn meadow(db: &mut ContentDatabase) -> &mut AreaDefinition {
    match db.areas.get_mut(&id("outdoor_meadow")) {
        Some(area) => area,
        None => panic!("outdoor_meadow missing"),
    }
}

fn findings(db: &ContentDatabase) -> Vec<Finding> {
    Validator::new(db).validate_all()
}

#[test]
fn test_validate_session_content_of_test_campaign_has_no_findings() {
    let db = database();
    let validator = Validator::new(&db);
    assert!(validator.validate_config().is_empty());
    assert!(validator.validate_party().is_empty());
    assert!(validator.validate_audio().is_empty());
    assert!(findings(&db).is_empty());
}

#[test]
fn test_validate_config_reports_camera_controls_and_audio_errors() {
    let mut db = database();
    db.config.camera.transition_secs = -1.0;
    db.config.controls.run_speed_mps = 0.0;
    db.config.audio.ui_volume = 1.5;

    let found = findings(&db);
    let fields: Vec<&str> = found
        .iter()
        .filter_map(|f| match f {
            Finding::InvalidConfigValue { field, .. } => Some(field.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        fields,
        [
            "camera.transition_secs",
            "controls.run_speed_mps",
            "audio.ui_volume"
        ]
    );
    assert!(Validator::has_errors(&found));
}

#[test]
fn test_validate_party_missing_file_is_only_a_warning() {
    let mut db = database();
    db.party = None;
    without_party_content(&mut db);
    let found = findings(&db);
    assert_eq!(found, vec![Finding::MissingPartyFile]);
    assert_eq!(found[0].severity(), Severity::Warning);
    assert!(!Validator::has_errors(&found));
}

#[test]
fn test_validate_party_rejects_bad_models_sockets_and_values() {
    let mut db = database();
    let Some(party) = db.party.as_mut() else {
        panic!("test campaign has a party");
    };
    party.members[0].model_id = id("ghost_hero");
    party.members[0]
        .equipment
        .insert("hand_r".to_string(), id("ghost_blade"));
    party.members[1]
        .equipment
        .insert("tail".to_string(), id("iron_longsword"));
    party.members[2].max_hp = 0;
    party.members[3].portrait_color = [0.0, 1.2, 0.0];

    let found = findings(&db);
    for model in ["ghost_hero", "ghost_blade"] {
        assert!(
            found.iter().any(|f| matches!(
                f,
                Finding::UnknownPartyModel { model_id, .. } if model_id.as_str() == model
            )),
            "missing unknown model finding for {model}: {found:?}"
        );
    }
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::UnknownPartyEquipmentSocket { socket, .. } if socket == "tail"
    )));
    for member in ["seraphine", "ilvara"] {
        assert!(found.iter().any(|f| matches!(
            f,
            Finding::InvalidPartyMember { member_id, .. } if member_id.as_str() == member
        )));
    }
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(found.iter().all(|f| f.severity() == Severity::Error));
}

#[test]
fn test_validate_party_rejects_empty_roster() {
    let mut db = database();
    if let Some(party) = db.party.as_mut() {
        party.members.clear();
    }
    without_party_content(&mut db);
    assert!(matches!(
        findings(&db).as_slice(),
        [Finding::InvalidParty { .. }]
    ));
}

#[test]
fn test_validate_party_warns_when_model_lacks_locomotion_clips() {
    let cases: [(&str, &[AnimationAction]); 2] = [
        (
            "iron_chest",
            &[
                AnimationAction::Idle,
                AnimationAction::Walk,
                AnimationAction::Run,
            ],
        ),
        // Procedural actor models animate via actor_pose and require no GLB clips.
        ("hero_ranger", &[]),
    ];

    for (model_id, expected_actions) in cases {
        let mut db = database();
        without_party_content(&mut db);
        let Some(party) = db.party.as_mut() else {
            panic!("test campaign has a party");
        };
        party.members.truncate(1);
        party.members[0].model_id = id(model_id);
        party.members[0].equipment.clear();

        let found = findings(&db);
        let actions: Vec<AnimationAction> = found
            .iter()
            .filter_map(|f| match f {
                Finding::MissingPartyLocomotionClip { action, .. } => Some(*action),
                _ => None,
            })
            .collect();
        assert_eq!(actions, expected_actions, "model '{model_id}': {found:?}");
        assert!(!Validator::has_errors(&found), "model '{model_id}'");
    }
}

#[test]
fn test_validate_areas_rejects_bad_interactables() {
    let mut db = database();
    let area = meadow(&mut db);
    area.interactables[0].model_id = id("ghost_door");
    area.interactables[1].interaction_radius_m = Some(0.0);
    area.interactables[2].id = area.actors[0].id.clone();

    let found = Validator::new(&db).validate_areas();
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::UnknownModelReference { model_id, .. } if model_id.as_str() == "ghost_door"
    )));
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::InvalidAreaParameter { reason, .. } if reason.contains("interaction_radius_m")
    )));
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::DuplicateAreaObjectId { object_id, .. } if object_id.as_str() == "elder_maren"
    )));
    assert_eq!(found.len(), 3, "{found:?}");
}

#[test]
fn test_validate_areas_accepts_positive_interaction_radius_override() {
    let mut db = database();
    meadow(&mut db).interactables[0].interaction_radius_m = Some(3.5);
    assert!(findings(&db).is_empty());
}

#[test]
fn test_validate_areas_rejects_unknown_audio_and_wrong_bus() {
    let mut db = database();
    let area = meadow(&mut db);
    area.music = Some(id("meadow_wind"));
    area.ambience = Some(id("silence"));

    let found = Validator::new(&db).validate_areas();
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::WrongAudioBus {
            context: "music",
            expected: AudioBus::Music,
            actual: AudioBus::Ambient,
            ..
        }
    )));
    assert!(found.iter().any(|f| matches!(
        f,
        Finding::UnknownAudioReference { context: "ambience", audio_id, .. }
        if audio_id.as_str() == "silence"
    )));
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn test_validate_areas_accepts_area_without_audio() {
    let mut db = database();
    let area = meadow(&mut db);
    area.music = None;
    area.ambience = None;
    assert!(findings(&db).is_empty());
}

#[test]
fn test_validate_audio_rejects_bad_paths_formats_and_volume() {
    let mut db = database();
    db.audio.clips[0].path = "../escape.wav".to_string();
    db.audio.clips[1].path = "assets/audio/absent.ogg".to_string();
    db.audio.clips[2].path = "config.ron".to_string();
    db.audio.clips[3].volume = 1.5;

    let found = Validator::new(&db).validate_audio();
    assert!(matches!(
        found.as_slice(),
        [
            Finding::UnsafeAudioPath { .. },
            Finding::MissingAudioFile { .. },
            Finding::UnsupportedAudioFormat { .. },
            Finding::InvalidAudioVolume { .. },
        ]
    ));
    assert!(found.iter().all(|f| f.severity() == Severity::Error));
}

#[test]
fn test_validate_audio_accepts_volume_bounds() {
    let mut db = database();
    db.audio.clips[0].volume = 0.0;
    db.audio.clips[1].volume = 1.0;
    assert!(Validator::new(&db).validate_audio().is_empty());
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        panic!("failed to create {}: {err}", parent.display());
    }
    if let Err(err) = std::fs::write(&path, text) {
        panic!("failed to write {}: {err}", path.display());
    }
}

#[test]
fn test_load_campaign_names_party_file_in_errors() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    write(
        tmp.path(),
        "campaign.ron",
        r#"(id: "m", name: "M", version: "1", author: "T", description: "d", starting_area: "a")"#,
    );
    write(tmp.path(), "data/models.ron", "[]");

    for bad in ["(members: [])", "(members: [oops"] {
        write(tmp.path(), "data/characters.ron", bad);
        let Err(err) = ContentDatabase::load_campaign(tmp.path()) else {
            panic!("party '{bad}' must be rejected");
        };
        assert!(matches!(err, DatabaseError::Party(_)));
        assert!(err.to_string().contains("data/characters.ron"), "{err}");
    }
}

/// Applies one authoring mistake to a copy of the test campaign.
type Mutation = fn(&mut AreaDefinition);

fn actor<'a>(area: &'a mut AreaDefinition, name: &str) -> &'a mut AreaActorSpawn {
    match area.actors.iter_mut().find(|a| a.id.as_str() == name) {
        Some(actor) => actor,
        None => panic!("actor '{name}' missing"),
    }
}

fn mutated(area_id: &str, mutate: Mutation) -> ContentDatabase {
    let mut db = database();
    match db.areas.get_mut(&id(area_id)) {
        Some(area) => mutate(area),
        None => panic!("area '{area_id}' missing"),
    }
    db
}

#[test]
fn test_validate_areas_with_bad_ai_or_door_data_reports_it() {
    let cases: [(&str, Mutation, &str); 10] = [
        (
            "unknown patrol waypoint",
            |a| actor(a, "hill_scout").ai_profile.behavior = patrol(vec![id("nowhere")]),
            "unknown waypoint 'nowhere'",
        ),
        (
            "patrol without any waypoints",
            |a| actor(a, "meadow_goblin").ai_profile.behavior = patrol(Vec::new()),
            "no waypoint_ids",
        ),
        (
            "empty schedule",
            |a| {
                actor(a, "elder_maren").ai_profile.behavior = AiBehavior::Schedule {
                    entries: Vec::new(),
                };
            },
            "no entries",
        ),
        (
            "duplicate schedule period",
            |a| {
                if let AiBehavior::Schedule { entries } =
                    &mut actor(a, "elder_maren").ai_profile.behavior
                {
                    entries.extend(entries.first().cloned());
                }
            },
            "more than once",
        ),
        (
            "zero wander radius",
            |a| {
                actor(a, "meadow_goblin").ai_profile.behavior = AiBehavior::Wander {
                    home_pos: None,
                    radius_m: 0.0,
                    pause_seconds: 1.0,
                };
            },
            "radius_m",
        ),
        (
            "negative pause",
            |a| {
                actor(a, "meadow_goblin").ai_profile.behavior = AiBehavior::Wander {
                    home_pos: None,
                    radius_m: 1.0,
                    pause_seconds: -1.0,
                };
            },
            "pause_seconds",
        ),
        (
            "oversized sight cone",
            |a| {
                if let Some(senses) = &mut actor(a, "hill_scout").ai_profile.perception {
                    senses.sight_fov_deg = 400.0;
                }
            },
            "sight_fov_deg",
        ),
        (
            "unknown trigger",
            |a| actor(a, "hill_scout").triggers = vec![id("nowhere")],
            "unknown trigger",
        ),
        (
            "locked chest",
            |a| {
                for object in &mut a.interactables {
                    object.locked = object.kind == PropKind::Container;
                }
            },
            "only doors",
        ),
        (
            "locked door that starts open",
            |a| {
                for object in &mut a.interactables {
                    object.locked = object.kind == PropKind::Door;
                    object.starts_open = object.kind == PropKind::Door;
                }
            },
            "loads open",
        ),
    ];
    for (name, mutate, expected) in cases {
        let db = mutated("outdoor_meadow", mutate);
        let found = Validator::new(&db).validate_without_navmesh();
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert!(found[0].to_string().contains(expected), "{name}: {found:?}");
    }
}

fn patrol(waypoint_ids: Vec<ContentId>) -> AiBehavior {
    AiBehavior::Patrol {
        waypoint_ids,
        route_mode: RouteMode::Loop,
        pause_seconds: 1.0,
    }
}

#[test]
fn test_validate_navmesh_with_unwalkable_or_cut_off_markers_warns() {
    let cases: [(&str, &str, Mutation, &str); 3] = [
        (
            "locking the only door cuts off the reliquary",
            "dungeon_crypt",
            |a| {
                for object in &mut a.interactables {
                    object.locked = object.kind == PropKind::Door;
                }
            },
            "no NavMesh route for quest objective 'reliquary'",
        ),
        (
            "patrol waypoint over an unfloored cell",
            "dungeon_crypt",
            |a| {
                for waypoint in &mut a.waypoints {
                    if waypoint.id.as_str() == "keeper_basin" {
                        waypoint.position = WorldPos::from_xyz(16.0, 0.3, 4.0);
                    }
                }
            },
            "patrol waypoint 'keeper_basin' of actor 'crypt_keeper'",
        ),
        (
            "wander home inside a ruin pillar",
            "outdoor_meadow",
            |a| {
                actor(a, "meadow_goblin").ai_profile.behavior = AiBehavior::Wander {
                    home_pos: Some(WorldPos::from_xyz(6.0, 9.0, 5.0)),
                    radius_m: 1.0,
                    pause_seconds: 1.0,
                };
            },
            "wander home of actor 'meadow_goblin'",
        ),
    ];
    for (name, area_id, mutate, expected) in cases {
        let db = mutated(area_id, mutate);
        let found = Validator::new(&db).validate_navmesh();
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!(found[0].severity(), Severity::Warning, "{name}");
        assert!(found[0].to_string().contains(expected), "{name}: {found:?}");
    }
}
