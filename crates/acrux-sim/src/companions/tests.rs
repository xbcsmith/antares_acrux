// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::movement::FlatGround;
use crate::save_game::SaveGameManager;
use acrux_domain::banter::BanterDatabase;
use acrux_domain::companion::CompanionDatabase;
use acrux_domain::party::PartyDefinition;
use acrux_domain::quest::QuestDatabase;
use acrux_domain::resources::RestDuration;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::WorldPos;
use acrux_protocol::GameCommand;
use acrux_protocol::economy::EconomyCommand;

type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(crate) fn id(slug: &str) -> ContentId {
    ContentId::new(slug).unwrap_or_else(|_| unreachable!("test slugs are valid"))
}

/// A two-member party with `sera` as a companion, her quest chain, and banter.
pub(crate) fn sim_with_companions(
    starting_approval: i16,
) -> Result<Simulation, Box<dyn std::error::Error>> {
    let rules = RulesContent {
        classes: acrux_domain::classes::ClassDatabase::from_ron(
            r#"[(id: "knight", name: "Knight", hit_die: 10)]"#,
        )?,
        races: acrux_domain::races::RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)?,
        items: acrux_domain::items::ItemDatabase::from_ron(
            r#"[(id: "ration", name: "Ration", item_type: Consumable((effect: IsFood(1))), base_cost: 2)]"#,
        )?,
        quests: QuestDatabase::from_ron_str(
            r#"[(id: "sera_1", name: "One", stages: [(name: "A", objectives: [TalkToNpc(npc_id: "elder")])]),
                (id: "sera_2", name: "Two", stages: [(name: "A", objectives: [TalkToNpc(npc_id: "elder")])])]"#,
        )?,
        companions: CompanionDatabase::from_ron(&format!(
            r#"[(id: "sera_arc", character_id: "sera", starting_approval: {starting_approval},
                personal_quests: [(quest_id: "sera_1", min_tier: Warm), (quest_id: "sera_2", min_tier: Warm)],
                camp_scenes: [(id: "fire", min_tier: Warm, once: true,
                               lines: [(speaker: "sera_arc", text: "Warm tonight.")])])]"#
        ))?,
        banter: BanterDatabase::from_ron(
            r#"[(id: "chat", lines: [(speaker: "sera_arc", text: "Nice day."), (speaker: "roland", text: "Aye.")],
                 trigger: (requires_members: ["sera"]), cooldown_minutes: 45)]"#,
        )?,
        ..RulesContent::default()
    };
    let definition: PartyDefinition = ron::from_str(
        r#"(starting_gold: 1, members: [
            (id: "roland", name: "Roland", model_id: "hero", class_id: Some("knight"), race_id: Some("human")),
            (id: "sera", name: "Sera", model_id: "hero", class_id: Some("knight"), race_id: Some("human")),
        ])"#,
    )?;
    let mut sim = Simulation::new(5);
    sim.set_rules(rules);
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)?;
    Ok(sim)
}

fn companion_events(events: &[GameEvent]) -> Vec<&CompanionEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Companion(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn complete(sim: &mut Simulation, quest: &str) -> TestResult {
    let rules = Arc::clone(&sim.rules);
    QuestEngine::new(&rules.quests).complete_stage(&mut sim.economy.quest_log, &id(quest), 0)?;
    Ok(())
}

fn run_seconds(sim: &mut Simulation, secs: f32) -> Vec<GameEvent> {
    let mut events = Vec::new();
    for _ in 0..(secs / 0.25) as u32 {
        events.extend(sim.step(GameCommand::Advance { delta_secs: 0.25 }));
    }
    events
}

#[test]
fn test_modify_companion_approval_with_various_deltas_emits_expected_events() -> TestResult {
    // (start, delta, expected approval, tier change expected)
    let cases = [
        (0, 10, 10, false),
        (0, 21, 21, true),
        (0, i16::MAX, 100, true),
        (0, i16::MIN, -100, true),
        (100, 5, 100, false),
    ];
    for (start, delta, expected, tier_change) in cases {
        let mut sim = sim_with_companions(start)?;
        let events = sim.modify_companion_approval(&id("sera_arc"), delta);
        assert_eq!(
            sim.companion_approval(&id("sera_arc")),
            expected,
            "{start}+{delta}"
        );
        let has_tier = companion_events(&events)
            .iter()
            .any(|e| matches!(e, CompanionEvent::TierChanged { .. }));
        assert_eq!(has_tier, tier_change, "{start}+{delta}");
    }
    let mut sim = sim_with_companions(0)?;
    assert!(sim.modify_companion_approval(&id("nobody"), 5).is_empty());
    Ok(())
}

#[test]
fn test_personal_quest_chain_unlocks_by_tier_then_by_completed_predecessor() -> TestResult {
    let mut sim = sim_with_companions(0)?;
    let events = sim.modify_companion_approval(&id("sera_arc"), 10);
    assert!(
        !sim.quest_log().is_active(&id("sera_1")),
        "tier not reached"
    );
    assert!(
        companion_events(&events)
            .iter()
            .all(|e| !matches!(e, CompanionEvent::PersonalQuestUnlocked { .. }))
    );

    let events = sim.modify_companion_approval(&id("sera_arc"), 20);
    assert!(sim.quest_log().is_active(&id("sera_1")));
    assert!(companion_events(&events).iter().any(|e| matches!(
        e,
        CompanionEvent::PersonalQuestUnlocked { quest_id, .. } if quest_id.as_str() == "sera_1"
    )));
    assert!(
        !sim.quest_log().is_active(&id("sera_2")),
        "predecessor unfinished"
    );

    complete(&mut sim, "sera_1")?;
    // The periodic check notices the completed quest.
    let events = run_seconds(&mut sim, BANTER_CHECK_INTERVAL_SECS);
    assert!(sim.quest_log().is_active(&id("sera_2")));
    let unlocked = companion_events(&events)
        .iter()
        .filter(|e| matches!(e, CompanionEvent::PersonalQuestUnlocked { .. }))
        .count();
    assert_eq!(unlocked, 1);
    Ok(())
}

#[test]
fn test_advance_banter_respects_interval_and_cooldown() -> TestResult {
    let mut sim = sim_with_companions(0)?;
    let banter_count = |events: &[GameEvent]| {
        companion_events(events)
            .iter()
            .filter(|e| matches!(e, CompanionEvent::Banter { .. }))
            .count()
    };
    assert_eq!(
        banter_count(&run_seconds(&mut sim, 29.0)),
        0,
        "before the interval"
    );
    let events = run_seconds(&mut sim, 2.0);
    assert_eq!(banter_count(&events), 1);
    let names: Vec<_> = companion_events(&events)
        .into_iter()
        .filter_map(|e| match e {
            CompanionEvent::Banter {
                lines,
                speaker_uids,
                ..
            } => Some((lines.clone(), speaker_uids.iter().all(Option::is_some))),
            _ => None,
        })
        .collect();
    assert_eq!(names[0].0[0].0, "Sera");
    assert_eq!(names[0].0[1].0, "Roland");
    assert!(names[0].1);
    // 30 game minutes later the 45 minute cooldown still holds, 60 later it does not.
    assert_eq!(banter_count(&run_seconds(&mut sim, 30.0)), 0);
    assert_eq!(banter_count(&run_seconds(&mut sim, 30.0)), 1);
    Ok(())
}

#[test]
fn test_field_rest_plays_a_once_camp_scene_only_once() -> TestResult {
    let mut sim = sim_with_companions(30)?;
    let uids: Vec<_> = sim
        .party()
        .map(|p| p.members().iter().map(|m| m.uid).collect())
        .unwrap_or_default();
    let mut scenes = 0;
    for _ in 0..2 {
        if let Some(party) = sim.party.as_mut() {
            for member in party.members_mut() {
                if let Some(sheet) = member.sheet.as_mut() {
                    sheet.inventory.add(id("ration"), 0)?;
                }
            }
        }
        let events = sim.step(GameCommand::Economy(EconomyCommand::Rest {
            duration: RestDuration::Long,
        }));
        scenes += companion_events(&events)
            .iter()
            .filter(|e| matches!(e, CompanionEvent::CampScene { .. }))
            .count();
    }
    assert_eq!(uids.len(), 2);
    assert_eq!(scenes, 1);
    Ok(())
}

#[test]
fn test_snapshot_round_trip_restores_approval_banter_and_scenes() -> TestResult {
    let mut sim = sim_with_companions(30)?;
    sim.modify_companion_approval(&id("sera_arc"), -5);
    run_seconds(&mut sim, 31.0);
    sim.economy
        .companions
        .seen_scenes
        .insert((id("sera_arc"), id("fire")));
    let dir = tempfile::tempdir()?;
    let manager = SaveGameManager::new(dir.path());
    manager.save("slot", &sim.snapshot())?;

    let mut restored = Simulation::new(1);
    restored.restore(manager.load("slot")?)?;
    assert_eq!(restored.economy.companions, sim.economy.companions);
    assert_eq!(
        restored.economy.companions.approvals.get(&id("sera_arc")),
        Some(&25)
    );
    assert!(
        restored
            .economy
            .companions
            .banter
            .played_once
            .contains(&id("chat"))
    );
    Ok(())
}

#[test]
fn test_script_modify_companion_approval_reaches_state_or_fails() -> TestResult {
    use acrux_protocol::ScriptNotice;
    use acrux_script::ScriptCommand;
    // (reference, expected approval after, expect Ok)
    let cases = [
        ("sera_arc", 10, true),
        ("sera", 10, true),
        ("ghost", 0, false),
    ];
    for (reference, expected, ok) in cases {
        let mut sim = sim_with_companions(0)?;
        let mut events = Vec::new();
        let mut spawned = Vec::new();
        let result = sim.apply_script_command(
            ScriptCommand::ModifyCompanionApproval {
                companion: reference.to_string(),
                delta: 10,
            },
            &FlatGround,
            &mut events,
            &mut spawned,
        );
        assert_eq!(result.is_ok(), ok, "{reference}");
        assert_eq!(
            sim.companion_approval(&id("sera_arc")),
            expected,
            "{reference}"
        );
        let logged = events.iter().any(|e| {
            matches!(
                e,
                GameEvent::Script(ScriptNotice::CompanionApprovalChanged { .. })
            )
        });
        assert_eq!(logged, ok, "{reference}");
    }
    Ok(())
}
