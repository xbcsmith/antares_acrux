// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Campaign Builder's headless end-to-end path: create, edit terrain,
//! script, validate, save, package, install, and load.

use acrux_domain::npc::{NpcDefinition, NpcFeatures};
use acrux_domain::types::ContentId;
use acrux_sdk::database::ContentDatabase;
use acrux_sdk::editor::dialogue_ops::{
    DialogueTemplateKind, new_dialogue_from_template, repair_all_service_dialogues,
};
use acrux_sdk::editor::document::{DocKey, Table};
use acrux_sdk::editor::validate::validate_project;
use acrux_sdk::editor::wizard::{Template, create_and_bind};
use acrux_sdk::editor::{EditorProject, area, preview};
use acrux_sdk::packager::CampaignPackager;
use acrux_sdk::{CampaignSpec, CampaignValidationError, Validator, init_campaign};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn test_new_campaign_edited_in_builder_packages_installs_and_loads() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("saga");
    let spec = CampaignSpec {
        id: "saga".to_string(),
        name: "Saga".to_string(),
        author: "Tester".to_string(),
    };
    let written = init_campaign(&root, &spec)?;
    assert!(
        written
            .iter()
            .all(|path| path.extension().and_then(|ext| ext.to_str()) != Some("glb")),
        "starter campaign must emit zero .glb files, got: {written:?}"
    );
    let models_dir = root.join("assets/models");
    if models_dir.is_dir() {
        let glb_count = std::fs::read_dir(&models_dir)?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("glb"))
            .count();
        assert_eq!(glb_count, 0, "expected zero .glb files in assets/models");
    }

    let mut project = EditorProject::open(&root)?;
    let key = DocKey::Area("start".to_string());
    let mut start = project.value(&key).cloned().ok_or("no start area")?;
    start["generator"]["Outdoor"]["noise"]["amplitude"] = 6.0.into();
    area::add_flatten_circle(&mut start, [12.0, 2.0, 12.0], 4.0, 2.0)?;
    area::place_structure(&mut start, "boulder", [12.0, 2.0, 12.0])?;
    area::add_trigger(&mut start, [-8.0, 2.0, 0.0], [-6.0, 2.0, 0.0], true, 3.0)?;
    let trigger = start["triggers"]
        .as_array()
        .and_then(|t| t.last())
        .and_then(|t| t["id"].as_str())
        .ok_or("no trigger")?
        .to_string();
    project.set(key.clone(), start, None);
    let greeting = Template::MerchantGreeting {
        speaker: "Peddler".to_string(),
        line: "Well met.".to_string(),
    };
    create_and_bind(&mut project, &greeting, "peddler", "start", &trigger)?;
    // Binding is one step: undo removes the script and the binding together.
    assert!(project.undo());
    assert!(
        project
            .value(&DocKey::Script("peddler".to_string()))
            .is_none()
    );
    assert!(project.redo());

    // The preview and walkability overlay build from the unsaved copy.
    let mut library = preview::MeshLibrary::default();
    let built = preview::build(&project, "start", [0.0, 0.0], 0, &mut library)?;
    assert!(!built.mesh.triangles.is_empty());
    assert!(!preview::nav_overlay(&project, "start", &built.surface)?.is_empty());

    let findings = validate_project(&project)?;
    assert!(findings.is_empty(), "{findings:?}");
    project.save()?;

    let package = dir.path().join("saga.tar.gz");
    let packager = CampaignPackager::default();
    packager.package(&root, &package)?;
    let installed = packager.install(&package, &dir.path().join("installed"))?;
    let db = ContentDatabase::load_campaign(&installed)?;
    assert!(db.areas.len() == 1);
    assert_eq!(
        std::fs::read_to_string(installed.join("scripts/peddler.rhai"))?,
        std::fs::read_to_string(root.join("scripts/peddler.rhai"))?
    );
    Ok(())
}

#[test]
fn test_repair_all_service_dialogues_fixes_merchant_and_trainer_findings() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("service_repair");
    let spec = CampaignSpec {
        id: "service_repair".to_string(),
        name: "Service Repair".to_string(),
        author: "Tester".to_string(),
    };
    init_campaign(&root, &spec)?;

    let mut project = EditorProject::open(&root)?;

    let merchant_dlg = new_dialogue_from_template(
        DialogueTemplateKind::SimpleGreeting,
        "merchant_greet",
        "Merchant Mara",
    )?;
    let trainer_dlg = new_dialogue_from_template(
        DialogueTemplateKind::SimpleGreeting,
        "trainer_greet",
        "Master Torin",
    )?;

    let mut dialogues = project.records(Table::Dialogues).to_vec();
    dialogues.push(merchant_dlg);
    dialogues.push(trainer_dlg);

    let merchant = NpcDefinition {
        id: ContentId::new("merchant_mara")?,
        name: "Merchant Mara".to_string(),
        description: String::new(),
        model_id: None,
        dialogue_id: Some(ContentId::new("merchant_greet")?),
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
    let trainer = NpcDefinition {
        id: ContentId::new("master_torin")?,
        name: "Master Torin".to_string(),
        description: String::new(),
        model_id: None,
        dialogue_id: Some(ContentId::new("trainer_greet")?),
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

    let mut npcs = project.records(Table::Npcs).to_vec();
    npcs.push(serde_json::to_value(&merchant)?);
    npcs.push(serde_json::to_value(&trainer)?);

    project.apply(
        vec![
            (
                DocKey::Table(Table::Dialogues),
                Some(serde_json::Value::Array(dialogues)),
            ),
            (
                DocKey::Table(Table::Npcs),
                Some(serde_json::Value::Array(npcs)),
            ),
        ],
        None,
    );
    project.save()?;

    let db_before = ContentDatabase::load_campaign(&root)?;
    let findings_before = Validator::new(&db_before).validate_all();
    let service_findings_before: Vec<_> = findings_before
        .iter()
        .filter(|f| matches!(f, CampaignValidationError::MissingNpcServiceAction { .. }))
        .collect();
    assert_eq!(
        service_findings_before.len(),
        2,
        "expected 2 MissingNpcServiceAction findings before repair, got {findings_before:?}"
    );
    assert!(
        validate_project(&project)?
            .iter()
            .any(|f| f.is_missing_npc_service_action),
        "expected validate_project to flag MissingNpcServiceAction"
    );

    let repaired = repair_all_service_dialogues(&mut project)?;
    assert_eq!(repaired, 2);
    project.save()?;

    let db_after = ContentDatabase::load_campaign(&root)?;
    let findings_after = Validator::new(&db_after).validate_all();
    let service_findings_after: Vec<_> = findings_after
        .iter()
        .filter(|f| matches!(f, CampaignValidationError::MissingNpcServiceAction { .. }))
        .collect();
    assert!(
        service_findings_after.is_empty(),
        "expected 0 MissingNpcServiceAction findings after repair, got {service_findings_after:?}"
    );
    assert!(
        !validate_project(&project)?
            .iter()
            .any(|f| f.is_missing_npc_service_action),
        "expected validate_project to report 0 MissingNpcServiceAction findings after repair"
    );

    Ok(())
}

#[test]
fn test_party_document_round_trips_new_character_fields() -> Result<(), Box<dyn std::error::Error>>
{
    let ron_text = r#"(
        characters: [
            (
                id: "ada",
                name: "Ada",
                sex: Female,
                alignment: Good,
                model_id: "hero",
                max_hp: 24,
                portrait_color: (0.2, 0.4, 0.6),
                portrait_path: Some("assets/portraits/ada.png"),
                description: "Shield-maiden of the borderlands.",
                lore_file: Some("data/lore/ada.ron"),
                starting_gold: 75,
                starting_gems: 3,
                in_party: true,
            ),
        ],
    )"#;

    let value = Table::Party.parse(ron_text)?;
    let rendered = Table::Party.render(&value)?;
    let reparsed = Table::Party.parse(&rendered)?;
    assert_eq!(value, reparsed);

    let first = reparsed
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or("expected first character")?;
    assert_eq!(first["sex"], "Female");
    assert_eq!(first["alignment"], "Good");
    assert_eq!(first["portrait_path"], "assets/portraits/ada.png");
    assert_eq!(first["description"], "Shield-maiden of the borderlands.");
    assert_eq!(first["lore_file"], "data/lore/ada.ron");
    assert_eq!(first["starting_gold"], 75);
    assert_eq!(first["starting_gems"], 3);
    Ok(())
}
