// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Feat, companion, banter, and dialogue-reference validation.

use acrux_domain::banter::BanterDatabase;
use acrux_domain::companion::CompanionDatabase;
use acrux_domain::dialogue::DialogueDatabase;
use acrux_domain::feats::FeatDatabase;
use acrux_sdk::{CampaignValidationError as E, ContentDatabase, Validator};
use std::path::PathBuf;

type Err = Box<dyn std::error::Error>;

fn unknown(findings: &[E], kind: &str, target: &str) -> bool {
    findings.iter().any(|f| {
        matches!(f, E::UnknownRulesReference { source_kind, target_id, .. }
            if *source_kind == kind && target_id.as_str() == target)
    })
}

fn feat(extra: &str) -> String {
    format!(r#"[(id: "f", name: "F", {extra})]"#)
}

fn dialogue(choice: &str) -> String {
    format!(
        r#"[(id: "t", speaker: "T", root: 1, nodes: {{ 1: (text: "hi", choices: [{choice}]) }})]"#
    )
}

#[derive(Clone, Copy)]
enum Target {
    Feats,
    Companions,
    Banter,
    Dialogues,
}

type Case = (&'static str, Target, String, &'static str, &'static str);

#[test]
fn test_validate_rules_with_bad_build_content_reports_expected_finding() -> Result<(), Err> {
    let companion = |body: &str| format!(r#"[(id: "c", character_id: "roland", {body})]"#);
    let banter = |trigger: &str| {
        format!(r#"[(id: "b", lines: [(speaker: "roland", text: "x")], trigger: ({trigger}))]"#)
    };
    let cases: Vec<Case> = vec![
        (
            "feat class",
            Target::Feats,
            feat(r#"prerequisites: [Class("ghost")]"#),
            "feat",
            "ghost",
        ),
        (
            "feat race",
            Target::Feats,
            feat(r#"prerequisites: [Race("ghost")]"#),
            "feat",
            "ghost",
        ),
        (
            "feat skill",
            Target::Feats,
            feat(r#"prerequisites: [MinSkill(skill_id: "ghost", rank: 1)]"#),
            "feat",
            "ghost",
        ),
        (
            "feat passive skill",
            Target::Feats,
            feat(r#"passive: [Skill(skill_id: "ghost", bonus: 1)]"#),
            "feat",
            "ghost",
        ),
        (
            "maneuver condition",
            Target::Feats,
            feat(r#"maneuver: Some(Knockdown), maneuver_condition: Some("ghost")"#),
            "feat",
            "ghost",
        ),
        (
            "companion character",
            Target::Companions,
            companion("").replace("roland", "ghost"),
            "companion",
            "ghost",
        ),
        (
            "companion quest",
            Target::Companions,
            companion(r#"personal_quests: [(quest_id: "ghost", min_tier: Warm)]"#),
            "companion",
            "ghost",
        ),
        (
            "camp scene dialogue",
            Target::Companions,
            companion(r#"camp_scenes: [(id: "s", min_tier: Warm, dialogue_id: Some("ghost"))]"#),
            "companion",
            "ghost",
        ),
        (
            "banter area",
            Target::Banter,
            banter(r#"areas: ["ghost"]"#),
            "banter",
            "ghost",
        ),
        (
            "banter member",
            Target::Banter,
            banter(r#"requires_members: ["ghost"]"#),
            "banter",
            "ghost",
        ),
        (
            "banter tier companion",
            Target::Banter,
            banter(r#"min_tier: Some(("ghost", Warm))"#),
            "banter",
            "ghost",
        ),
        (
            "dialogue check skill",
            Target::Dialogues,
            dialogue(r#"(text: "x", check: Some((kind: Skill(skill_id: "ghost"), dc: 10)))"#),
            "dialogue",
            "ghost",
        ),
        (
            "dialogue approval companion",
            Target::Dialogues,
            dialogue(
                r#"(text: "x", conditions: [CompanionApproval(companion_id: "ghost", at_least: 1)])"#,
            ),
            "dialogue",
            "ghost",
        ),
        (
            "dialogue check action approval",
            Target::Dialogues,
            dialogue(
                r#"(text: "x", check: Some((kind: Skill(skill_id: "persuasion"), dc: 10,
                    failure_actions: [ModifyApproval(companion_id: "ghost", delta: 1)])))"#,
            ),
            "dialogue",
            "ghost",
        ),
    ];

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    for (name, target, text, kind, ghost) in cases {
        let mut db = ContentDatabase::load_campaign(&dir)?;
        match target {
            Target::Feats => db.rules.feats = FeatDatabase::from_ron(&text)?,
            Target::Companions => db.rules.companions = CompanionDatabase::from_ron(&text)?,
            Target::Banter => db.rules.banter = BanterDatabase::from_ron(&text)?,
            Target::Dialogues => db.rules.dialogues = DialogueDatabase::from_ron_str(&text)?,
        }
        let findings = Validator::new(&db).validate_rules();
        assert!(unknown(&findings, kind, ghost), "{name}: got {findings:#?}");
    }
    Ok(())
}

#[test]
fn test_validate_rules_with_shared_character_or_bad_level_reports_finding() -> Result<(), Err> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let mut db = ContentDatabase::load_campaign(&dir)?;
    db.rules.companions = CompanionDatabase::from_ron(
        r#"[(id: "a", character_id: "roland"), (id: "b", character_id: "roland")]"#,
    )?;
    db.rules.feats = FeatDatabase::from_ron(&feat("prerequisites: [MinLevel(9999)]"))?;
    let findings = Validator::new(&db).validate_rules();
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, E::DuplicateCompanionCharacter { character_id, .. } if character_id.as_str() == "roland")),
        "{findings:#?}"
    );
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, E::InvalidFeatValue { .. })
                && f.severity() == acrux_sdk::Severity::Warning),
        "{findings:#?}"
    );
    Ok(())
}
