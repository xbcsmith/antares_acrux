// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Rules cross-reference validation, packaging, and a deterministic simulation
//! run over `data/test_campaign`.

use acrux_domain::items::database::ItemDatabase;
use acrux_domain::magic::SpellDatabase;
use acrux_domain::quest::QuestDatabase;
use acrux_domain::types::{ContentId, WorldPos};
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sdk::{CampaignPackager, CampaignValidationError as Finding, ContentDatabase, Validator};
use acrux_sim::{FlatGround, Simulation};
use std::path::PathBuf;

fn campaign_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign")
}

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

#[test]
fn test_validate_rules_with_broken_references_reports_each() {
    type Mutation = fn(&mut ContentDatabase);
    type Expect = fn(&Finding) -> bool;
    let cases: [(&str, Mutation, Expect); 6] = [
        (
            "party class",
            |db| {
                if let Some(party) = db.party.as_mut() {
                    party.members[0].class_id = Some(id("no_such_class"));
                }
            },
            |f| {
                matches!(
                    f,
                    Finding::UnknownRulesReference {
                        target_kind: "class",
                        ..
                    }
                )
            },
        ),
        (
            "party starting item",
            |db| {
                if let Some(party) = db.party.as_mut() {
                    party.members[0].starting_items.push(id("no_such_item"));
                }
            },
            |f| {
                matches!(
                    f,
                    Finding::UnknownRulesReference {
                        target_kind: "item",
                        ..
                    }
                )
            },
        ),
        (
            "item spell effect",
            |db| {
                let ron = r#"[(id: "wand", name: "Wand", item_type: Accessory((slot: Ring)),
                    spell_effect: Some("no_such_spell"))]"#;
                match ItemDatabase::from_ron(ron) {
                    Ok(parsed) => db.rules.items = parsed,
                    Err(err) => panic!("fixture RON: {err}"),
                }
            },
            |f| {
                matches!(
                    f,
                    Finding::UnknownRulesReference {
                        target_kind: "spell",
                        ..
                    }
                )
            },
        ),
        (
            "quest npc",
            |db| {
                let ron = r#"[(id: "q", name: "Q", stages: [(name: "s",
                    objectives: [TalkToNpc(npc_id: "nobody")])])]"#;
                match QuestDatabase::from_ron_str(ron) {
                    Ok(parsed) => db.rules.quests = parsed,
                    Err(err) => panic!("fixture RON: {err}"),
                }
            },
            |f| {
                matches!(
                    f,
                    Finding::UnknownRulesReference {
                        target_kind: "npc",
                        ..
                    }
                )
            },
        ),
        (
            "spell area shorter than zero",
            |db| {
                let ron = r#"[(id: "bad", name: "Bad", school: Sorcerer, level: 1, sp_cost: 1,
                    target: Enemy, effects: [], range_m: 10.0, aoe_shape: Some(Sphere(radius_m: -1.0)))]"#;
                match SpellDatabase::from_ron_str(ron) {
                    Ok(parsed) => db.rules.spells = parsed,
                    Err(err) => panic!("fixture RON: {err}"),
                }
            },
            |f| {
                matches!(
                    f,
                    Finding::InvalidTacticalValue {
                        source_kind: "spell",
                        ..
                    }
                )
            },
        ),
        (
            "actor definition",
            |db| {
                if let Some(area) = db.areas.get_mut(&id("outdoor_meadow"))
                    && let Some(actor) = area.actors.first_mut()
                {
                    actor.definition_id = Some(id("no_such_npc"));
                }
            },
            |f| matches!(f, Finding::UnknownActorDefinition { .. }),
        ),
    ];
    for (name, mutate, expected) in cases {
        let mut db = database();
        mutate(&mut db);
        let findings = Validator::new(&db).validate_rules();
        assert!(findings.iter().any(expected), "{name}: {findings:?}");
    }
}

#[test]
fn test_validate_rules_with_test_campaign_reports_nothing() {
    assert!(Validator::new(&database()).validate_rules().is_empty());
}

#[test]
fn test_package_and_install_round_trip_preserves_campaign() -> Result<(), Box<dyn std::error::Error>>
{
    let work = tempfile::tempdir()?;
    let archive = work.path().join("test_campaign.tar.gz");
    let packager = CampaignPackager::default();
    let manifest = packager.package(&campaign_dir(), &archive)?;
    let installed = packager.install(&archive, &work.path().join("campaigns"))?;
    assert!(manifest.files.contains_key("data/items.ron"));
    let reloaded = ContentDatabase::load_campaign(&installed)?;
    assert_eq!(reloaded.rules.items.len(), database().rules.items.len());
    assert!(
        packager
            .install(&archive, &work.path().join("campaigns"))
            .is_err()
    );
    Ok(())
}

/// Runs a fixed command sequence and returns the events with member ids
/// replaced by their party slot, since runtime ids are random UUIDv7 values.
fn run_sequence(
    db: &ContentDatabase,
) -> Result<(Vec<String>, Simulation), Box<dyn std::error::Error>> {
    let party = db.party.as_ref().ok_or("characters.ron")?;
    let mut sim = Simulation::new(7);
    sim.set_rules(db.rules.clone());
    sim.spawn_party(party, WorldPos::ZERO, 0.0, &FlatGround)?;
    let uids: Vec<String> = sim
        .party()
        .ok_or("party")?
        .members()
        .iter()
        .map(|m| m.uid.to_string())
        .collect();
    let commands = [
        GameCommand::CycleLead,
        GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(6.0, 0.0, 6.0),
        },
        GameCommand::Advance { delta_secs: 0.25 },
        GameCommand::Advance { delta_secs: 0.25 },
        GameCommand::SelectLeadSlot { slot: 3 },
        GameCommand::Advance { delta_secs: 0.25 },
    ];
    let mut log = Vec::new();
    for command in commands {
        let events: Vec<GameEvent> = sim.step(command);
        let mut text = format!("{events:?}");
        for (slot, uid) in uids.iter().enumerate() {
            text = text.replace(uid, &format!("member{slot}"));
        }
        log.push(text);
    }
    Ok((log, sim))
}

#[test]
fn test_simulation_with_test_campaign_is_deterministic_and_has_sheets()
-> Result<(), Box<dyn std::error::Error>> {
    let db = database();
    let (first, sim) = run_sequence(&db)?;
    let (second, _) = run_sequence(&db)?;
    assert_eq!(first, second);

    let party = sim.party().ok_or("party")?;
    let mage = party
        .members()
        .iter()
        .find(|m| m.id == id("ilvara"))
        .ok_or("ilvara")?;
    let sheet = mage.sheet.as_ref().ok_or("mage sheet")?;
    assert!(sheet.known_spells.contains(&id("fireball")));
    assert!(sheet.inventory.position(&id("mana_potion")).is_some());
    assert_eq!(u32::from(sheet.hp.current), mage.hp);
    Ok(())
}
