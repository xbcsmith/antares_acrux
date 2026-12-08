// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tests for config, party, interactable, and audio validation rules.

use acrux_domain::areas::AreaDefinition;
use acrux_domain::audio::AudioBus;
use acrux_domain::models::AnimationAction;
use acrux_domain::types::ContentId;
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
    assert!(matches!(
        findings(&db).as_slice(),
        [Finding::InvalidParty { .. }]
    ));
}

#[test]
fn test_validate_party_warns_when_model_lacks_locomotion_clips() {
    let mut db = database();
    let Some(party) = db.party.as_mut() else {
        panic!("test campaign has a party");
    };
    // A static mesh maps no clips and no sockets.
    party.members.truncate(1);
    party.members[0].model_id = id("iron_chest");
    party.members[0].equipment.clear();

    let found = findings(&db);
    let actions: Vec<AnimationAction> = found
        .iter()
        .filter_map(|f| match f {
            Finding::MissingPartyLocomotionClip { action, .. } => Some(*action),
            _ => None,
        })
        .collect();
    assert_eq!(
        actions,
        [
            AnimationAction::Idle,
            AnimationAction::Walk,
            AnimationAction::Run
        ]
    );
    assert!(!Validator::has_errors(&found));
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
        write(tmp.path(), "data/party.ron", bad);
        let Err(err) = ContentDatabase::load_campaign(tmp.path()) else {
            panic!("party '{bad}' must be rejected");
        };
        assert!(matches!(err, DatabaseError::Party(_)));
        assert!(err.to_string().contains("data/party.ron"), "{err}");
    }
}
