// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dialogue sessions exercised through the public command interface.

// Test setup failures should panic loudly; there is nothing to recover to.
#![allow(clippy::expect_used)]

use super::*;
use crate::{FlatGround, SimInteractable};
use acrux_domain::dialogue::{ChoiceTag, DialogueDatabase};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::PartyDefinition;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::WorldPos;
use acrux_protocol::GameCommand;

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("test slug is valid")
}

const TREE: &str = r#"[(
    id: "elder", speaker: "Elder", root: 0,
    nodes: {
        0: (text: "Greetings", choices: [
            (text: "Persuade", check: Some((
                kind: Skill(skill_id: "persuasion"), dc: 15, scope: ActiveLeader,
                on_success: Some(1), on_failure: Some(2),
                success_actions: [SetFlag(flag: "won", value: true)],
                failure_actions: [SetFlag(flag: "lost", value: true)],
            ))),
            (text: "For the Temple", conditions: [Class("cleric")], target: Some(1)),
            (text: "Leave"),
        ]),
        1: (text: "Very well"),
        2: (text: "No"),
    },
)]"#;

fn rules() -> RulesContent {
    RulesContent {
        classes: acrux_domain::classes::ClassDatabase::from_ron(
            r#"[(id: "knight", name: "Knight", hit_die: 10),
                (id: "cleric", name: "Cleric", hit_die: 8,
                 skill_grants: [(skill_id: "persuasion", flat_bonus: 6)])]"#,
        )
        .expect("classes"),
        races: acrux_domain::races::RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)
            .expect("races"),
        skills: acrux_domain::skills::SkillDatabase::from_ron(
            r#"[(id: "persuasion", name: "Persuasion", category: Utility,
                 scaling: Linear(per_level: 0), max_rank: 20)]"#,
        )
        .expect("skills"),
        npcs: acrux_domain::npc::NpcDatabase::from_ron(
            r#"[(id: "elder", name: "Elder", dialogue_id: Some("elder"))]"#,
        )
        .expect("npcs"),
        dialogues: DialogueDatabase::from_ron_str(TREE).expect("dialogues"),
        ..RulesContent::default()
    }
}

/// A knight (lead) and a cleric, plus the elder NPC standing at the origin.
fn setup(seed: u64) -> (Simulation, EntityUid, EntityUid, EntityUid) {
    let definition: PartyDefinition = ron::from_str(
        r#"(members: [
        (id: "roland", name: "Roland", model_id: "hero", class_id: Some("knight"), race_id: Some("human")),
        (id: "sera", name: "Sera", model_id: "hero", class_id: Some("cleric"), race_id: Some("human")),
    ])"#,
    )
    .expect("party");
    let mut sim = Simulation::new(seed);
    sim.set_rules(rules());
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    let members = sim.party().expect("spawned").members().to_vec();
    let (roland, sera) = (members[0].uid, members[1].uid);
    let npc = sim.register_interactable(SimInteractable {
        name: "Elder".to_string(),
        kind: InteractableKind::Npc,
        position: WorldPos::ZERO,
        radius_m: 2.0,
    });
    sim.bind_actor_definition(npc, acrux_domain::interaction::ActorKind::Npc, &id("elder"));
    for uid in [roland, sera] {
        sim.step(GameCommand::MoveEntity {
            entity_uid: uid,
            target: WorldPos::from_xyz(1.0, 0.0, 0.0),
        });
    }
    (sim, roland, sera, npc)
}

fn dialogue(events: &[GameEvent]) -> Vec<&DialogueEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Dialogue(d) => Some(d),
            _ => None,
        })
        .collect()
}

fn command(sim: &mut Simulation, command: DialogueCommand) -> Vec<GameEvent> {
    sim.step(GameCommand::Dialogue(command))
}

fn begin(sim: &mut Simulation, npc: EntityUid) -> Vec<GameEvent> {
    command(
        sim,
        DialogueCommand::Begin {
            tree_id: id("elder"),
            npc_uid: Some(npc),
        },
    )
}

fn rolled(events: &[GameEvent]) -> Option<(EntityUid, u8, bool)> {
    dialogue(events).into_iter().find_map(|d| match d {
        DialogueEvent::CheckRolled {
            member,
            natural,
            success,
            ..
        } => Some((*member, *natural, *success)),
        _ => None,
    })
}

fn choices(events: &[GameEvent]) -> Vec<ChoiceView> {
    dialogue(events)
        .into_iter()
        .rev()
        .find_map(|d| match d {
            DialogueEvent::NodeShown { choices, .. } => Some(choices.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn test_success_chance_percent_with_various_bonuses_returns_expected() {
    let cases = [
        (0, 15, 30),
        (6, 15, 60),
        (0, 1, 100),
        (0, 21, 0),
        (20, 15, 100),
    ];
    for (bonus, dc, expected) in cases {
        assert_eq!(
            success_chance_percent(bonus, dc),
            expected,
            "{bonus} vs {dc}"
        );
    }
}

#[test]
fn test_speaker_switch_in_and_out_of_range_changes_tags_and_roller() {
    let (mut sim, roland, sera, npc) = setup(1);
    let events = begin(&mut sim, npc);
    let views = choices(&events);
    let indices: Vec<_> = views.iter().map(|v| v.index).collect();
    assert_eq!(
        indices,
        [0, 2],
        "the cleric reply is hidden from the knight"
    );
    let preview = views[0].preview.clone().expect("checked reply previews");
    assert_eq!(
        (
            preview.member,
            preview.bonus,
            preview.success_chance_percent
        ),
        (roland, 0, 30)
    );
    assert_eq!(
        views[0].tags,
        [ChoiceTag::Skill {
            skill_id: id("persuasion"),
            dc: 15
        }]
    );

    // Out of range: rejected, speaker unchanged.
    sim.step(GameCommand::MoveEntity {
        entity_uid: sera,
        target: WorldPos::from_xyz(SPEAKER_SWITCH_RANGE_M + 1.0, 0.0, 0.0),
    });
    let events = command(&mut sim, DialogueCommand::SwitchSpeaker { member: sera });
    assert!(matches!(
        events.as_slice(),
        [GameEvent::CommandRejected { .. }]
    ));
    assert_eq!(sim.dialogue_speaker(), Some(roland));

    // In range: the cleric speaks, sees her reply, and rolls her own bonus.
    sim.step(GameCommand::MoveEntity {
        entity_uid: sera,
        target: WorldPos::from_xyz(SPEAKER_SWITCH_RANGE_M - 1.0, 0.0, 0.0),
    });
    let events = command(&mut sim, DialogueCommand::SwitchSpeaker { member: sera });
    assert!(dialogue(&events).contains(&&DialogueEvent::SpeakerChanged { member: sera }));
    let views = choices(&events);
    assert_eq!(views.iter().map(|v| v.index).collect::<Vec<_>>(), [0, 1, 2]);
    assert!(views[1].tags.contains(&ChoiceTag::Class(id("cleric"))));
    let preview = views[0].preview.clone().expect("preview");
    assert_eq!((preview.member, preview.bonus), (sera, 6));

    let events = command(&mut sim, DialogueCommand::Choose { index: 0 });
    let (member, natural, _) = rolled(&events).expect("a roll");
    assert_eq!(member, sera);
    assert!((1..=20).contains(&natural));
}

#[test]
fn test_choose_checked_reply_is_deterministic_and_applies_outcome() {
    let run = |seed| {
        let (mut sim, _, _, npc) = setup(seed);
        begin(&mut sim, npc);
        let events = command(&mut sim, DialogueCommand::Choose { index: 0 });
        let (_, natural, success) = rolled(&events).expect("a roll");
        let node = dialogue(&events).into_iter().find_map(|d| match d {
            DialogueEvent::NodeShown { node, .. } => Some(*node),
            _ => None,
        });
        // Terminal outcome nodes end the session.
        assert!(!sim.dialogue_active());
        (
            natural,
            success,
            node,
            sim.flags().get("won"),
            sim.flags().get("lost"),
        )
    };
    assert_eq!(run(5), run(5), "same seed, same outcome");
    let outcomes: Vec<_> = (0..40).map(run).collect();
    assert!(
        outcomes
            .iter()
            .map(|o| o.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 1,
        "different seeds roll differently"
    );
    for (natural, success, node, won, lost) in outcomes {
        assert_eq!(success, natural >= 15, "bonus 0 vs DC 15");
        assert_eq!((won, lost), (success, !success));
        assert_eq!(node, Some(if success { 1 } else { 2 }));
    }
}

#[test]
fn test_dialogue_session_gates_movement_and_clock_until_ended() {
    let (mut sim, _, _, npc) = setup(1);
    begin(&mut sim, npc);
    assert!(sim.dialogue_active());
    let blocked = [
        GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(5.0, 0.0, 5.0),
        },
        GameCommand::SteerLead {
            direction: [1.0, 0.0],
            run: false,
        },
        GameCommand::Interact { target_uid: npc },
    ];
    for command in blocked {
        let events = sim.step(command);
        assert!(matches!(
            events.as_slice(),
            [GameEvent::CommandRejected { .. }]
        ));
    }
    let before = sim.time;
    for _ in 0..400 {
        sim.step(GameCommand::Advance { delta_secs: 0.25 });
    }
    assert_eq!(sim.time, before, "clock frozen");

    let events = command(&mut sim, DialogueCommand::End);
    assert_eq!(dialogue(&events).len(), 1);
    for _ in 0..400 {
        sim.step(GameCommand::Advance { delta_secs: 0.25 });
    }
    assert_ne!(sim.time, before, "clock runs again");
}

#[test]
fn test_load_area_during_a_conversation_ends_it() {
    let (mut sim, _, _, npc) = setup(1);
    begin(&mut sim, npc);
    let events = sim.step(GameCommand::LoadArea {
        area_id: id("elsewhere"),
    });
    assert!(matches!(
        dialogue(&events).as_slice(),
        [DialogueEvent::Ended { .. }]
    ));
    assert!(!sim.dialogue_active());
}

#[test]
fn test_interact_with_npc_having_dialogue_starts_session() {
    let (mut sim, roland, _, npc) = setup(1);
    let events = sim.step(GameCommand::Interact { target_uid: npc });
    assert!(matches!(
        dialogue(&events).first(),
        Some(DialogueEvent::Started { npc_uid: Some(uid), .. }) if *uid == npc
    ));
    assert_eq!(sim.dialogue_speaker(), Some(roland));
}

#[test]
fn test_skill_checks_count_grants_from_a_second_class() {
    let (mut sim, roland, _, _) = setup(1);
    let sheet = sim
        .party
        .as_mut()
        .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == roland))
        .and_then(|m| m.sheet.as_mut())
        .expect("sheet");
    sheet.level = 2;
    sheet
        .extra_classes
        .push(acrux_domain::character::ClassLevel {
            class_id: id("cleric"),
            levels: 1,
        });
    let member = sim.party().and_then(|p| p.member(roland)).expect("member");
    let breakdown = sim.skill_breakdown(member, &id("persuasion"));
    assert_eq!(breakdown.map(|b| b.class), Some(6));
}
