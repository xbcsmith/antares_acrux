// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Skill-check and condition tests for dialogue.

use super::*;

fn id(s: &str) -> ContentId {
    ContentId::new(s).expect("valid slug in test")
}

fn choice(check: Option<ChoiceCheck>, conditions: Vec<DialogueCondition>) -> DialogueChoice {
    DialogueChoice {
        text: "x".to_string(),
        target: None,
        conditions,
        actions: Vec::new(),
        check,
    }
}

fn check(kind: CheckKind, dc: i32) -> ChoiceCheck {
    ChoiceCheck {
        kind,
        dc,
        scope: SkillCheckScope::default(),
        on_success: Some(1),
        on_failure: None,
        success_actions: Vec::new(),
        failure_actions: Vec::new(),
    }
}

#[test]
fn test_tags_label_with_checks_and_requirements_returns_expected() {
    let skill = CheckKind::Skill {
        skill_id: id("persuasion"),
    };
    let stat = CheckKind::Stat {
        attribute: Attribute::Might,
    };
    let cases = [
        (
            choice(Some(check(skill, 14)), vec![]),
            vec!["[Persuasion DC 14]"],
        ),
        (choice(Some(check(stat, 12)), vec![]), vec!["[Might DC 12]"]),
        (
            choice(
                None,
                vec![
                    DialogueCondition::Class(id("knight")),
                    DialogueCondition::All(vec![
                        DialogueCondition::Race(id("half_elf")),
                        DialogueCondition::Alignment(Alignment::Good),
                        DialogueCondition::HasGold(1),
                    ]),
                ],
            ),
            vec!["[Class: Knight]", "[Race: Half Elf]", "[Alignment: Good]"],
        ),
        (choice(None, vec![DialogueCondition::HasGold(1)]), vec![]),
    ];
    for (c, expected) in cases {
        let labels: Vec<_> = c.tags().iter().map(ChoiceTag::label).collect();
        assert_eq!(labels, expected);
    }
}

struct Speaker;

impl DialogueContext for Speaker {
    fn quest_active(&self, _: &ContentId) -> bool {
        false
    }
    fn quest_completed(&self, _: &ContentId) -> bool {
        false
    }
    fn quest_stage(&self, _: &ContentId) -> Option<usize> {
        None
    }
    fn item_count(&self, _: &ContentId) -> u32 {
        0
    }
    fn gold(&self) -> u64 {
        0
    }
    fn level(&self) -> u32 {
        1
    }
    fn flag(&self, _: &str) -> bool {
        false
    }
    fn reputation(&self, _: &ContentId) -> i16 {
        0
    }
    fn skill_check(&self, _: &ContentId, _: u8, _: SkillCheckScope) -> bool {
        false
    }
    fn has_class(&self, class: &ContentId) -> bool {
        class.as_str() == "knight"
    }
    fn is_race(&self, race: &ContentId) -> bool {
        race.as_str() == "elf"
    }
    fn is_alignment(&self, a: Alignment) -> bool {
        a == Alignment::Good
    }
    fn stat_value(&self, _: Attribute) -> u8 {
        14
    }
    fn companion_approval(&self, _: &ContentId) -> i16 {
        20
    }
}

#[test]
fn test_evaluate_new_conditions_matches_speaker() {
    use DialogueCondition as C;
    let cases = [
        (C::Class(id("knight")), true),
        (C::Class(id("mage")), false),
        (C::Race(id("elf")), true),
        (C::Race(id("orc")), false),
        (C::Alignment(Alignment::Good), true),
        (C::Alignment(Alignment::Evil), false),
        (
            C::StatAtLeast {
                attribute: Attribute::Might,
                value: 14,
            },
            true,
        ),
        (
            C::StatAtLeast {
                attribute: Attribute::Might,
                value: 15,
            },
            false,
        ),
        (
            C::CompanionApproval {
                companion_id: id("mira"),
                at_least: 20,
            },
            true,
        ),
        (
            C::CompanionApproval {
                companion_id: id("mira"),
                at_least: 21,
            },
            false,
        ),
    ];
    for (condition, expected) in cases {
        assert_eq!(condition.evaluate(&Speaker), expected, "{condition:?}");
    }
}

#[test]
fn test_validate_checked_choices_rejects_bad_checks() {
    let tree = |c: DialogueChoice| DialogueTree {
        id: id("t"),
        speaker: "Npc".to_string(),
        root: 0,
        nodes: BTreeMap::from([
            (
                0,
                DialogueNode {
                    text: String::new(),
                    speaker: None,
                    conditions: vec![],
                    actions: vec![],
                    choices: vec![c],
                },
            ),
            (
                1,
                DialogueNode {
                    text: String::new(),
                    speaker: None,
                    conditions: vec![],
                    actions: vec![],
                    choices: vec![],
                },
            ),
        ]),
    };
    let stat = || CheckKind::Stat {
        attribute: Attribute::Luck,
    };
    let mut with_target = choice(Some(check(stat(), 10)), vec![]);
    with_target.target = Some(1);
    let mut missing = check(stat(), 10);
    missing.on_failure = Some(9);
    let cases = [
        (choice(Some(check(stat(), 10)), vec![]), true),
        (with_target, false),
        (choice(Some(check(stat(), 0)), vec![]), false),
        (choice(Some(check(stat(), 51)), vec![]), false),
        (choice(Some(missing), vec![]), false),
    ];
    for (c, ok) in cases {
        assert_eq!(tree(c).validate().is_ok(), ok);
    }
}
