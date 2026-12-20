// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Stronghold validation findings, building pad flattening, and the
//! `campaign.ron` stronghold path override.

use acrux_domain::areas::AreaGenerator;
use acrux_domain::stronghold::{StrongholdDefinition, StrongholdPrerequisite};
use acrux_domain::types::ContentId;
use acrux_sdk::{
    CampaignValidationError as E, ContentDatabase, DatabaseError, Severity, Validator,
};
use std::fs;
use std::path::{Path, PathBuf};

type Err = Box<dyn std::error::Error>;
type Mutate = fn(&mut StrongholdDefinition, &ContentId);
type Expect = fn(&E) -> bool;

fn campaign_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign")
}

fn unknown(finding: &E, kind: &str, target: &str) -> bool {
    matches!(finding, E::UnknownRulesReference { target_kind, target_id, .. }
        if *target_kind == kind && target_id.as_str() == target)
}

fn impossible(finding: &E, needle: &str) -> bool {
    matches!(finding, E::InvalidStrongholdPrerequisite { reason, .. } if reason.contains(needle))
}

fn building(slot: &ContentId, tier: u32) -> StrongholdPrerequisite {
    StrongholdPrerequisite::Building {
        slot: slot.clone(),
        tier,
    }
}

#[test]
fn test_validate_stronghold_with_bad_content_reports_expected_finding() -> Result<(), Err> {
    // Each case receives an id that exists nowhere in the campaign.
    let cases: [(&str, Mutate, Severity, Expect); 14] = [
        (
            "hub area",
            |k, ghost| k.hub_area = ghost.clone(),
            Severity::Error,
            |f| unknown(f, "area", "ghost"),
        ),
        (
            "dungeon hub",
            |k, _| {
                if let Ok(id) = ContentId::new("dungeon_crypt") {
                    k.hub_area = id;
                }
            },
            Severity::Warning,
            |f| matches!(f, E::StrongholdHubNotOutdoor { .. }),
        ),
        (
            "ruined model",
            |k, ghost| k.building_slots[0].ruined_model_id = ghost.clone(),
            Severity::Error,
            |f| unknown(f, "model", "ghost"),
        ),
        (
            "tier model",
            |k, ghost| k.building_slots[0].tiers[1].model_id = ghost.clone(),
            Severity::Error,
            |f| unknown(f, "model", "ghost"),
        ),
        (
            "recipe item",
            |k, ghost| k.recipes[0].item_id = ghost.clone(),
            Severity::Error,
            |f| unknown(f, "item", "ghost"),
        ),
        (
            "mission reward item",
            |k, ghost| k.missions[0].rewards.items.push(ghost.clone()),
            Severity::Error,
            |f| unknown(f, "item", "ghost"),
        ),
        (
            "siege reward item",
            |k, ghost| k.sieges[0].rewards.items.push(ghost.clone()),
            Severity::Error,
            |f| unknown(f, "item", "ghost"),
        ),
        (
            "siege monster",
            |k, ghost| k.sieges[0].attackers[0].monster_id = ghost.clone(),
            Severity::Error,
            |f| unknown(f, "monster", "ghost"),
        ),
        (
            "quest prerequisite",
            |k, ghost| {
                k.specialists[0]
                    .prerequisites
                    .push(StrongholdPrerequisite::Quest(ghost.clone()));
            },
            Severity::Error,
            |f| unknown(f, "quest", "ghost"),
        ),
        (
            "slot prerequisite",
            |k, ghost| k.missions[0].prerequisites.push(building(ghost, 1)),
            Severity::Error,
            |f| unknown(f, "building slot", "ghost"),
        ),
        (
            "tier prerequisite",
            |k, _| {
                let slot = k.building_slots[0].id.clone();
                k.recipes[0].prerequisites.push(building(&slot, 3));
            },
            Severity::Error,
            |f| impossible(f, "has no tier 3"),
        ),
        (
            "self-referencing tier",
            |k, _| {
                let slot = k.building_slots[2].id.clone();
                k.building_slots[2].tiers[0]
                    .prerequisites
                    .push(building(&slot, 1));
            },
            Severity::Error,
            |f| impossible(f, "depends on itself"),
        ),
        (
            "resource without a source",
            |k, ghost| {
                k.recipes[0].resource_cost.insert(ghost.clone(), 1);
            },
            Severity::Warning,
            |f| matches!(f, E::UnobtainableStrongholdResource { resource_id } if resource_id.as_str() == "ghost"),
        ),
        (
            "overlapping pads",
            |k, _| k.building_slots[1].position = k.building_slots[0].position,
            Severity::Warning,
            |f| matches!(f, E::OverlappingBuildingPads { .. }),
        ),
    ];

    let db = ContentDatabase::load_campaign(&campaign_dir())?;
    let ghost = ContentId::new("ghost")?;
    for (name, mutate, severity, expect) in cases {
        let mut db = db.clone();
        let keep = db.rules.stronghold.as_mut().ok_or("no stronghold")?;
        mutate(keep, &ghost);
        let findings = Validator::new(&db).validate_stronghold();
        assert!(
            findings.len() == 1 && expect(&findings[0]) && findings[0].severity() == severity,
            "{name}: {findings:?}"
        );
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
fn test_load_campaign_with_stronghold_flattens_pads_in_the_hub_area() -> Result<(), Err> {
    let db = ContentDatabase::load_campaign(&campaign_dir())?;
    let keep = db.rules.stronghold.as_ref().ok_or("no stronghold")?;
    let area = db.area(&keep.hub_area).ok_or("no hub area")?;
    let AreaGenerator::Outdoor(config) = &area.generator else {
        return Err("hub area is not outdoor".into());
    };
    let pads: Vec<_> = keep.building_slots.iter().map(|s| s.pad_stamp()).collect();
    assert_eq!(pads.len(), 3);
    assert!(config.stamps.ends_with(&pads), "{:?}", config.stamps);
    Ok(())
}

#[test]
fn test_load_campaign_with_stronghold_override_returns_expected() -> Result<(), Err> {
    let tmp = tempfile::tempdir()?;
    copy_dir(&campaign_dir(), tmp.path())?;
    fs::write(
        tmp.path().join("data/bastion.ron"),
        r#"(id: "bastion", name: "Bastion", kind: "bastion", hub_area: "outdoor_meadow")"#,
    )?;
    let metadata = fs::read_to_string(tmp.path().join("campaign.ron"))?;
    let end = metadata.rfind(')').ok_or("bad campaign.ron")?;

    type Check = fn(&Result<ContentDatabase, DatabaseError>) -> bool;
    let cases: [(&str, Check); 3] = [
        (
            "data/bastion.ron",
            |r| matches!(r, Ok(db) if db.rules.stronghold.as_ref().is_some_and(|k| k.id.as_str() == "bastion")),
        ),
        ("data/missing.ron", |r| {
            matches!(r, Err(DatabaseError::Stronghold { .. }))
        }),
        ("../bastion.ron", |r| {
            matches!(r, Err(DatabaseError::UnsafeStrongholdPath { .. }))
        }),
    ];
    for (path, expect) in cases {
        let text = format!("{}    stronghold: Some(\"{path}\"),\n)\n", &metadata[..end]);
        fs::write(tmp.path().join("campaign.ron"), text)?;
        let result = ContentDatabase::load_campaign(tmp.path());
        assert!(expect(&result), "{path}: {:?}", result.err());
    }
    Ok(())
}
