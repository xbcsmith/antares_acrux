// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

use crate::actors::ActorSpawn;
use crate::{FlatGround, SimInteractable, Simulation};
use acrux_domain::character::CharacterSheet;
use acrux_domain::dialogue::DialogueAction;
use acrux_domain::interaction::{ActorKind, InteractableKind};
use acrux_domain::party::PartyDefinition;
use acrux_domain::quest::QuestEngine;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::combat::CombatCommand;
use acrux_protocol::quest::QuestNotice;
use acrux_protocol::{GameCommand, GameEvent};
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn id(slug: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::new(slug)?)
}

/// The test campaign party at the origin with one active quest, `probe`,
/// whose only objective is `objective` and whose reward is 7 gold.
fn sim_with_quest(objective: &str) -> Result<Simulation, Box<dyn std::error::Error>> {
    sim_with_quest_rewarding(objective, "Gold(7)")
}

/// As [`sim_with_quest`], with `reward` instead of the gold. `goblin_trouble`
/// is defined but not started.
fn sim_with_quest_rewarding(
    objective: &str,
    reward: &str,
) -> Result<Simulation, Box<dyn std::error::Error>> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
    let mut rules = RulesContent::load_from_dir(&data)?;
    rules.quests = acrux_domain::quest::QuestDatabase::from_ron_str(&format!(
        r#"[(id: "probe", name: "Probe", rewards: [{reward}],
            stages: [(name: "A", objectives: [{objective}])]),
        (id: "goblin_trouble", name: "Goblins",
            stages: [(name: "A", objectives: [KillMonsters(monster_id: "goblin", quantity: 2)])])]"#
    ))?;
    let mut sim = Simulation::new(5);
    sim.set_rules(rules);
    let def = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
    sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)?;
    sim.step(GameCommand::LoadArea {
        area_id: id("outdoor_meadow")?,
    });
    QuestEngine::new(&sim.rules.quests).start(&mut sim.economy.quest_log, &id("probe")?, 1)?;
    Ok(sim)
}

/// Registers an actor bound to `definition` at `x` meters east of the party.
fn actor(
    sim: &mut Simulation,
    kind: ActorKind,
    definition: &str,
    x: f32,
) -> Result<EntityUid, Box<dyn std::error::Error>> {
    let position = WorldPos::from_xyz(x, 0.0, 0.0);
    let uid = sim.register_interactable(SimInteractable {
        name: definition.to_string(),
        kind: InteractableKind::from(kind),
        position,
        radius_m: 2.0,
    });
    sim.register_actor(
        uid,
        ActorSpawn {
            kind,
            position,
            yaw_rad: 0.0,
            profile: Default::default(),
            route: Vec::new(),
            triggers: Vec::new(),
        },
    );
    sim.bind_actor_definition(uid, kind, &id(definition)?);
    if kind == ActorKind::Monster {
        assert!(sim.bind_monster(uid, id(definition)?));
    }
    Ok(uid)
}

fn advance(sim: &mut Simulation) -> Vec<GameEvent> {
    sim.step(GameCommand::Advance { delta_secs: 0.1 })
}

/// Hands the first party member one `item`.
fn give(sim: &mut Simulation, item: &str) -> TestResult {
    sim.give_items(&id(item)?, 1, &mut Vec::new())?;
    Ok(())
}

#[test]
fn test_update_quests_with_each_objective_kind_completes_and_rewards() -> TestResult {
    type Act = fn(&mut Simulation) -> Result<Vec<GameEvent>, Box<dyn std::error::Error>>;
    let cases: [(&str, Act); 6] = [
        (r#"TalkToNpc(npc_id: "elder_maren")"#, |sim| {
            let uid = actor(sim, ActorKind::Npc, "elder_maren", 1.0)?;
            Ok(sim.step(GameCommand::Interact { target_uid: uid }))
        }),
        (
            r#"DeliverItem(item_id: "ration", npc_id: "smith_oren", quantity: 1)"#,
            |sim| {
                give(sim, "ration")?;
                let uid = actor(sim, ActorKind::Npc, "smith_oren", 1.0)?;
                Ok(sim.step(GameCommand::Interact { target_uid: uid }))
            },
        ),
        (
            r#"CollectItems(item_id: "short_bow", quantity: 1)"#,
            |sim| {
                give(sim, "short_bow")?;
                Ok(advance(sim))
            },
        ),
        (
            r#"ReachLocation(area_id: "outdoor_meadow", position: ((0.0, 0.0, 0.0)), radius_m: 5.0)"#,
            |sim| Ok(advance(sim)),
        ),
        (
            r#"EscortNpc(npc_id: "elder_maren", area_id: "outdoor_meadow",
                position: ((20.0, 0.0, 0.0)), radius_m: 3.0)"#,
            |sim| {
                actor(sim, ActorKind::Npc, "elder_maren", 20.0)?;
                Ok(advance(sim))
            },
        ),
        (r#"CustomFlag(flag: "lever_pulled", value: true)"#, |sim| {
            sim.economy.flags.set("lever_pulled", true);
            Ok(advance(sim))
        }),
    ];
    for (objective, act) in cases {
        let mut sim = sim_with_quest(objective)?;
        let gold = sim.party().ok_or("party")?.gold;
        let events = act(&mut sim)?;
        let done = GameEvent::Quest(QuestNotice::Completed {
            quest_id: id("probe")?,
        });
        assert!(events.contains(&done), "{objective}: {events:?}");
        assert_eq!(
            sim.party().ok_or("party")?.gold,
            gold + 7,
            "reward for {objective}"
        );
    }
    Ok(())
}

#[test]
fn test_interact_with_monster_starts_combat_once_in_reach_and_kill_counts() -> TestResult {
    // (kind, definition, distance, fights at once, fights after walking)
    let cases = [
        (ActorKind::Monster, "goblin", 1.0, true, true),
        (ActorKind::Monster, "goblin", 8.0, false, true),
        (ActorKind::Npc, "elder_maren", 1.0, false, false),
    ];
    for (kind, definition, x, at_once, after_walking) in cases {
        let mut sim = sim_with_quest(r#"KillMonsters(monster_id: "goblin", quantity: 1)"#)?;
        let target = actor(&mut sim, kind, definition, x)?;
        sim.step(GameCommand::Interact { target_uid: target });
        assert_eq!(sim.combat_active(), at_once, "{definition} at {x}");
        for _ in 0..100 {
            if sim.combat_active() {
                break;
            }
            advance(&mut sim);
        }
        assert_eq!(sim.combat_active(), after_walking, "{definition} at {x}");
        if !after_walking {
            continue;
        }
        let goblin = sim.combat.monsters.get_mut(&target).ok_or("goblin")?;
        goblin.hp = 0;
        goblin.dead = true;
        sim.step(GameCommand::Combat(CombatCommand::EndTurn));
        assert!(
            sim.quest_log().is_completed(&id("probe")?),
            "kill at {x} not counted"
        );
    }
    Ok(())
}

/// The party member named `slug`.
fn sheet<'a>(
    sim: &'a Simulation,
    slug: &str,
) -> Result<&'a CharacterSheet, Box<dyn std::error::Error>> {
    let member = sim
        .party()
        .ok_or("party")?
        .members()
        .iter()
        .find(|m| m.id.as_str() == slug)
        .ok_or("member")?;
    Ok(member.sheet.as_ref().ok_or("sheet")?)
}

fn rejected(events: &[GameEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, GameEvent::CommandRejected { .. }))
}

#[test]
fn test_quest_rewards_with_progression_kinds_are_granted() -> TestResult {
    type Check = fn(&Simulation) -> Result<bool, Box<dyn std::error::Error>>;
    let cases: [(&str, Check); 3] = [
        // 12000 split six ways takes everyone past level 2.
        ("Experience(12000)", |sim| {
            let sheet = sheet(sim, "roland")?;
            Ok(sheet.experience == 2000 && sheet.level == 2)
        }),
        // The lead is a knight, so the first arcane caster learns it.
        (r#"LearnSpell("lightning_line")"#, |sim| {
            Ok(sheet(sim, "ilvara")?
                .known_spells
                .contains(&id("lightning_line")?))
        }),
        (r#"UnlockQuest("goblin_trouble")"#, |sim| {
            Ok(sim.quest_log().is_active(&id("goblin_trouble")?))
        }),
    ];
    for (reward, granted) in cases {
        let flag = r#"CustomFlag(flag: "done", value: true)"#;
        let mut sim = sim_with_quest_rewarding(flag, reward)?;
        sim.economy.flags.set("done", true);
        let events = advance(&mut sim);
        assert!(!rejected(&events), "{reward}: {events:?}");
        assert!(granted(&sim)?, "{reward}");
    }
    Ok(())
}

#[test]
fn test_dialogue_progression_actions_apply_to_the_lead() -> TestResult {
    let mut sim = sim_with_quest(r#"TalkToNpc(npc_id: "elder_maren")"#)?;
    let spell = DialogueAction::LearnSpell(id("lightning_line")?);

    let events = sim.apply_dialogue_actions(std::slice::from_ref(&spell));
    assert!(rejected(&events), "a knight cannot learn it: {events:?}");
    assert!(
        !sheet(&sim, "ilvara")?
            .known_spells
            .contains(&id("lightning_line")?)
    );

    sim.step(GameCommand::SelectLeadSlot { slot: 3 });
    let events = sim.apply_dialogue_actions(&[spell, DialogueAction::GrantExperience(600)]);
    assert!(!rejected(&events), "{events:?}");
    let mage = sheet(&sim, "ilvara")?;
    assert!(mage.known_spells.contains(&id("lightning_line")?));
    assert_eq!(mage.experience, 100);
    Ok(())
}
