// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::classes::ClassDatabase;
use crate::races::RaceDatabase;
use crate::skills::SkillDatabase;
use crate::stats::Stats;

fn id(s: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::new(s)?)
}

fn rules() -> Result<RulesContent, Box<dyn std::error::Error>> {
    Ok(RulesContent {
        classes: ClassDatabase::from_ron(
            r#"[(id: "knight", name: "Knight", hit_die: 10),
            (id: "rogue", name: "Rogue", hit_die: 8)]"#,
        )?,
        races: RaceDatabase::from_ron(
            r#"[(id: "human", name: "Human"), (id: "elf", name: "Elf")]"#,
        )?,
        skills: SkillDatabase::from_ron(
            r#"[(id: "stealth", name: "Stealth", category: Utility, scaling: Linear(per_level: 0), max_rank: 20)]"#,
        )?,
        feats: FeatDatabase::from_ron(
            r#"[
        (id: "tough", name: "Tough"),
        (id: "might13", name: "A", prerequisites: [MinAttribute(attribute: Might, value: 13)]),
        (id: "lvl4", name: "B", prerequisites: [MinLevel(4)]),
        (id: "rogue_only", name: "C", prerequisites: [Class("rogue")]),
        (id: "sneaky", name: "D", prerequisites: [MinSkill(skill_id: "stealth", rank: 5)]),
        (id: "chain", name: "E", prerequisites: [Feat("tough")]),
        (id: "elven", name: "F", prerequisites: [Race("elf")]),
        ]"#,
        )?,
        ..RulesContent::default()
    })
}

fn hero(rules: &RulesContent) -> Result<CharacterSheet, Box<dyn std::error::Error>> {
    let class = rules.classes.get(&id("knight")?).ok_or("class")?;
    let race = rules.races.get(&id("human")?).ok_or("race")?;
    Ok(CharacterSheet::create(
        id("h")?,
        "H",
        class,
        race,
        Stats::default(),
    ))
}

#[test]
fn test_unmet_prerequisites_by_kind_reports_failures() -> Result<(), Box<dyn std::error::Error>> {
    let rules = rules()?;
    let mut sheet = hero(&rules)?;
    sheet.stats.might = crate::stats::AttributePair::new(13);
    sheet.level = 4;
    sheet.extra_classes.push(crate::character::ClassLevel {
        class_id: id("rogue")?,
        levels: 1,
    });
    sheet.skill_ranks.insert(id("stealth")?, 5);
    sheet.feats.insert(id("tough")?);
    let met = ["tough", "might13", "lvl4", "rogue_only", "sneaky", "chain"];
    for feat in met {
        assert!(
            rules
                .feats
                .unmet_prerequisites(&id(feat)?, &sheet, &rules)
                .is_empty(),
            "{feat}"
        );
    }
    // Race fails, and every other kind fails on a fresh sheet.
    let fresh = hero(&rules)?;
    for feat in ["might13", "lvl4", "rogue_only", "sneaky", "chain", "elven"] {
        assert_eq!(
            rules
                .feats
                .unmet_prerequisites(&id(feat)?, &fresh, &rules)
                .len(),
            1,
            "{feat}"
        );
    }
    assert!(
        rules
            .feats
            .unmet_prerequisites(&id("elven")?, &sheet, &rules)
            .len()
            == 1
    );
    Ok(())
}

#[test]
fn test_take_feat_enforces_slots_and_rules() -> Result<(), Box<dyn std::error::Error>> {
    let rules = rules()?;
    let mut sheet = hero(&rules)?;
    let db = &rules.feats;
    assert_eq!(
        db.take_feat(&mut sheet, &id("nope")?, &rules),
        Err(FeatError::UnknownFeat(id("nope")?))
    );
    assert!(matches!(
        db.take_feat(&mut sheet, &id("lvl4")?, &rules),
        Err(FeatError::Unmet { .. })
    ));
    db.take_feat(&mut sheet, &id("tough")?, &rules)?;
    assert_eq!(
        db.take_feat(&mut sheet, &id("tough")?, &rules),
        Err(FeatError::AlreadyHeld(id("tough")?))
    );
    // Level 1 has one slot.
    assert_eq!(
        db.take_feat(&mut sheet, &id("chain")?, &rules),
        Err(FeatError::NoFreeSlot { slots: 1, taken: 1 })
    );
    sheet.level = 3;
    assert!(db.can_take(&id("chain")?, &sheet, &rules));
    db.take_feat(&mut sheet, &id("chain")?, &rules)?;
    assert_eq!(sheet.feats.len(), 2);
    Ok(())
}

#[test]
fn test_take_feat_grants_lasting_bonuses_that_level_ups_keep()
-> Result<(), Box<dyn std::error::Error>> {
    let rules = rules()?;
    let db = FeatDatabase::from_ron(
        r#"[(id: "gifted", name: "Gifted", passive: [MaxHpPerLevel(2), SpellPoints(3),
             Skill(skill_id: "stealth", bonus: 2)])]"#,
    )?;
    let mut sheet = hero(&rules)?;
    let (hp, sp) = (sheet.hp.base, sheet.sp.base);
    db.take_feat(&mut sheet, &id("gifted")?, &rules)?;
    assert_eq!((sheet.hp.base, sheet.sp.base), (hp + 2, sp + 3));
    assert_eq!(sheet.feat_bonuses.skills.get(&id("stealth")?), Some(&2));

    sheet.experience = 100_000;
    let class = rules.classes.get(&sheet.class_id).ok_or("class")?;
    let up = crate::progression::level_up(&mut sheet, class, &rules.levels, &mut |_| 1)?;
    let rolled = (1 + sheet.stats.endurance.modifier()).max(1);
    assert_eq!(i32::from(up.hp_gained), rolled + 2);
    assert!(sheet.sp.base >= sp + 3, "level up keeps the feat points");
    Ok(())
}

#[test]
fn test_from_ron_rejects_bad_prerequisite_graphs() {
    let cases = [
        (
            r#"[(id: "a", name: "A", prerequisites: [Feat("a")])]"#,
            false,
        ),
        (
            r#"[(id: "a", name: "A", prerequisites: [Feat("zzz")])]"#,
            false,
        ),
        (
            r#"[(id: "a", name: "A", prerequisites: [Feat("b")]),
                (id: "b", name: "B", prerequisites: [Feat("c")]),
                (id: "c", name: "C", prerequisites: [Feat("a")])]"#,
            false,
        ),
        (
            r#"[(id: "a", name: "A", prerequisites: [Feat("b"), Feat("c")]),
                (id: "b", name: "B", prerequisites: [Feat("c")]),
                (id: "c", name: "C")]"#,
            true,
        ),
        (r#"[(id: "a", name: "A"), (id: "a", name: "B")]"#, false),
        (r#"[(id: "a", name: " ")]"#, false),
    ];
    for (text, ok) in cases {
        assert_eq!(FeatDatabase::from_ron(text).is_ok(), ok, "{text}");
    }
}

#[test]
fn test_feats_wire_format_parses_maneuvers_and_passives() -> Result<(), Box<dyn std::error::Error>>
{
    let db = FeatDatabase::from_ron(
        r#"[(id: "knockdown", name: "Knockdown", maneuver: Some(Knockdown),
             maneuver_condition: Some("prone"),
             passive: [AttackBonus(1), MovementM(1.5), Skill(skill_id: "stealth", bonus: 2),
                       MaxHpPerLevel(1), SpellPoints(3)],
             metamagic: Some(Quicken))]"#,
    )?;
    let rules = RulesContent {
        feats: db,
        ..RulesContent::default()
    };
    let mut sheet = hero(&self::rules()?)?;
    sheet.level = 5;
    sheet.feats.insert(id("knockdown")?);
    let totals = rules.feats.passive_totals(&sheet);
    assert_eq!(
        (totals.attack, totals.max_hp, totals.spell_points),
        (1, 5, 3)
    );
    assert_eq!(totals.skills.get(&id("stealth")?), Some(&2));
    let known = rules.feats.maneuvers_known(&sheet);
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].kind, ManeuverKind::Knockdown);
    assert_eq!(known[0].condition, Some(id("prone")?));
    assert!(known[0].kind.profile().applies_condition);
    assert_eq!(
        rules.feats.metamagic_known(&sheet),
        vec![Metamagic::Quicken]
    );
    Ok(())
}
