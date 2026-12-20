// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Campaign Builder's headless end-to-end path: create, edit terrain,
//! script, validate, save, package, install, and load.

use acrux_sdk::database::ContentDatabase;
use acrux_sdk::editor::document::DocKey;
use acrux_sdk::editor::validate::validate_project;
use acrux_sdk::editor::wizard::{Template, create_and_bind};
use acrux_sdk::editor::{EditorProject, area, preview};
use acrux_sdk::packager::CampaignPackager;
use acrux_sdk::{CampaignSpec, init_campaign};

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
