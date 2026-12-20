// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stronghold exercised through the public command interface.

use crate::{FlatGround, Simulation};
use acrux_domain::party::PartyDefinition;
use acrux_domain::rules::RulesContent;
use acrux_domain::stronghold::{AgentRef, StaffRole, StrongholdDefinition};
use acrux_domain::types::{ContentId, WorldPos};
use acrux_protocol::combat::{CombatCommand, CombatOutcome};
use acrux_protocol::stronghold::{SiegeOutcome, StrongholdCommand, StrongholdEvent};
use acrux_protocol::{GameCommand, GameEvent};
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const KEEP: &str = r#"(
    id: "keep", name: "Keep", kind: "keep", hub_area: "hub",
    starting_treasury: 500,
    starting_resources: {"timber": 20},
    base_stats: (research: 1),
    economy: (daily_stipend: 10, companion_upkeep_per_day: 2),
    building_slots: [(id: "gate", name: "Gate", position: ((0.0, 0.0, 9.0)),
        ruined_model_id: "ruin",
        tiers: [
            (name: "Timber Gate", model_id: "t1", gold_cost: 100,
             resource_cost: {"timber": 5}, build_days: 2, upkeep_per_day: 4,
             bonuses: (security: 3, party_armor_class_bonus: 1)),
            (name: "Stone Gate", model_id: "t2", gold_cost: 100,
             prerequisites: [Flag("masons")]),
        ])],
    specialists: [(id: "tam", name: "Tam", role: Steward, rating: 4, hire_cost: 50,
        upkeep_per_day: 3)],
    missions: [(id: "scout", name: "Scout", days: 1, difficulty: 1, role: Spymaster,
        rewards: (gold: 40, flags: ["scouted"]))],
    recipes: [(id: "brew", name: "Brew", item_id: "healing_potion", gold_cost: 10)],
    sieges: [(id: "raid", name: "Raid", strength: 100, warning_days: 2,
        defeat_gold_loss: 30, rewards: (gold: 70, prestige: 2),
        attackers: [(monster_id: "goblin", position: ((0.0, 0.0, 14.0))),
                    (monster_id: "goblin", position: ((2.0, 0.0, 14.0)))])],
)"#;

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).unwrap_or_else(|_| unreachable!("test slug"))
}

/// The six test heroes standing in the hub of [`KEEP`] with 200 gold.
fn keep() -> Result<Simulation, Box<dyn std::error::Error>> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
    let mut rules = RulesContent::load_from_dir(&data)?;
    rules.stronghold = Some(StrongholdDefinition::from_ron(KEEP)?);
    let party = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
    let mut sim = Simulation::new(5);
    sim.set_rules(rules);
    sim.spawn_party(&party, WorldPos::ZERO, 0.0, &FlatGround)?;
    sim.step(GameCommand::LoadArea { area_id: id("hub") });
    Ok(sim)
}

fn run(sim: &mut Simulation, command: StrongholdCommand) -> Vec<GameEvent> {
    sim.step(GameCommand::Stronghold(command))
}

fn rejected(events: &[GameEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, GameEvent::CommandRejected { .. }))
}

fn pass_days(sim: &mut Simulation, days: u32) -> Vec<GameEvent> {
    sim.time.advance_minutes(days * 24 * 60);
    // Any command lets the stronghold catch up with the clock.
    sim.step(GameCommand::CancelOrders)
}

fn treasury(sim: &Simulation) -> u64 {
    sim.stronghold().map_or(0, |s| s.treasury)
}

fn upgrade_gate() -> StrongholdCommand {
    StrongholdCommand::StartUpgrade {
        slot_id: id("gate"),
    }
}

#[test]
fn test_upgrade_pays_waits_for_the_clock_and_applies_bonuses() -> TestResult {
    let mut sim = keep()?;
    let uid = sim.party().ok_or("party")?.lead_member_uid();
    let armor = sim.combatant(uid).ok_or("combatant")?.armor_class;
    assert!(!rejected(&run(&mut sim, upgrade_gate())));
    assert_eq!(treasury(&sim), 400);
    let timber = |s: &Simulation| s.stronghold().map(|k| k.resources[&id("timber")]);
    assert_eq!(timber(&sim), Some(15));
    assert!(rejected(&run(&mut sim, upgrade_gate())), "already building");

    // One minute short of two days: still a building site.
    sim.time.advance_minutes(2 * 24 * 60 - 1);
    sim.step(GameCommand::CancelOrders);
    assert_eq!(sim.stronghold_tier(Some(&id("gate"))), 0);
    sim.time.advance_minutes(1);
    let events = sim.step(GameCommand::CancelOrders);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Stronghold(StrongholdEvent::ConstructionCompleted { tier: 1, .. })
    )));
    assert_eq!(sim.stronghold_tier(None), 1);
    assert_eq!(sim.stronghold_stats().security, 3);
    assert_eq!(
        sim.combatant(uid).ok_or("combatant")?.armor_class,
        armor + 1
    );
    assert!(rejected(&run(&mut sim, upgrade_gate())), "flag not set");
    Ok(())
}

#[test]
fn test_daily_ticks_apply_income_upkeep_and_arrears() -> TestResult {
    let mut sim = keep()?;
    run(
        &mut sim,
        StrongholdCommand::HireSpecialist {
            specialist_id: id("tam"),
        },
    );
    run(
        &mut sim,
        StrongholdCommand::AssignRole {
            role: StaffRole::Steward,
            agent: Some(AgentRef::Specialist(id("tam"))),
        },
    );
    assert_eq!(sim.stronghold_stats().economy, 4);
    pass_days(&mut sim, 3);
    assert_eq!(treasury(&sim), 450 + 3 * (10 - 3));

    // With income gone and an empty chest the staff stop working.
    sim.stronghold.treasury = 0;
    let mut def = sim.stronghold_definition().cloned().ok_or("definition")?;
    def.economy.daily_stipend = 0;
    let mut rules = sim.rules().clone();
    rules.stronghold = Some(def);
    sim.set_rules(rules);
    pass_days(&mut sim, 1);
    assert_eq!(sim.stronghold().map(|s| s.in_arrears), Some(true));
    assert_eq!(sim.stronghold_stats().economy, 0);
    Ok(())
}

#[test]
fn test_bench_and_recall_move_members_between_party_and_keep() -> TestResult {
    let mut sim = keep()?;
    let wren = sim
        .party()
        .ok_or("party")?
        .members()
        .iter()
        .find(|m| m.id == id("wren"))
        .ok_or("wren")?
        .uid;
    let size = |s: &Simulation| s.party().map(|p| p.members().len());

    sim.step(GameCommand::LoadArea {
        area_id: id("elsewhere"),
    });
    assert!(rejected(&run(
        &mut sim,
        StrongholdCommand::Bench { member: wren }
    )));
    sim.step(GameCommand::LoadArea { area_id: id("hub") });
    assert!(!rejected(&run(
        &mut sim,
        StrongholdCommand::Bench { member: wren }
    )));
    assert_eq!(size(&sim), Some(5));

    // An area change rebuilds the party from the definition without Wren.
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
    let party = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
    sim.spawn_party(&party, WorldPos::ZERO, 0.0, &FlatGround)?;
    assert_eq!(size(&sim), Some(5));

    run(
        &mut sim,
        StrongholdCommand::AssignRole {
            role: StaffRole::Spymaster,
            agent: Some(AgentRef::Companion(id("wren"))),
        },
    );
    assert!(sim.stronghold_stats().security >= 1);
    let recall = StrongholdCommand::Recall {
        character_id: id("wren"),
    };
    assert!(!rejected(&run(&mut sim, recall.clone())));
    assert_eq!(size(&sim), Some(6));
    assert_eq!(sim.stronghold_stats().security, 0, "post vacated");
    assert!(rejected(&run(&mut sim, recall)));
    Ok(())
}

#[test]
fn test_missions_and_research_finish_on_time_and_stash_is_collected() -> TestResult {
    let mut sim = keep()?;
    let tam = AgentRef::Specialist(id("tam"));
    let dispatch = StrongholdCommand::DispatchMission {
        mission_id: id("scout"),
        agent: tam,
    };
    assert!(rejected(&run(&mut sim, dispatch.clone())), "not hired");
    run(
        &mut sim,
        StrongholdCommand::HireSpecialist {
            specialist_id: id("tam"),
        },
    );
    assert!(!rejected(&run(&mut sim, dispatch.clone())));
    assert!(rejected(&run(&mut sim, dispatch.clone())), "away");
    run(
        &mut sim,
        StrongholdCommand::QueueResearch {
            recipe_id: id("brew"),
        },
    );
    let events = pass_days(&mut sim, 1);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Stronghold(StrongholdEvent::MissionResolved { success: true, .. })
    )));
    assert!(sim.flags().get("scouted"));
    assert_eq!(sim.stronghold().map(|s| s.stash.len()), Some(1));
    assert!(!rejected(&run(&mut sim, StrongholdCommand::CollectStash)));
    assert_eq!(sim.stronghold().map(|s| s.stash.len()), Some(0));
    assert!(rejected(&run(&mut sim, dispatch)), "not repeatable");
    Ok(())
}

#[test]
fn test_siege_fought_at_the_keep_resolves_from_the_combat_outcome() -> TestResult {
    for (win, outcome) in [
        (true, SiegeOutcome::Repelled),
        (false, SiegeOutcome::Sacked),
    ] {
        let mut sim = keep()?;
        sim.stronghold.tiers.insert(id("gate"), 1);
        run(&mut sim, StrongholdCommand::TriggerSiege { siege_id: None });
        let events = sim.step(GameCommand::Advance { delta_secs: 0.1 });
        assert!(sim.combat_active(), "{events:?}");
        let before = treasury(&sim);
        let mut events = Vec::new();
        if win {
            for monster in sim.combat.monsters.values_mut() {
                monster.hp = 0;
                monster.dead = true;
            }
            events = sim.step(GameCommand::Combat(CombatCommand::EndTurn));
        }
        for _ in 0..40 {
            if !sim.combat_active() {
                break;
            }
            events = sim.step(GameCommand::Combat(CombatCommand::Flee));
            if sim.combat_active() {
                events = sim.step(GameCommand::Combat(CombatCommand::EndTurn));
            }
        }
        let expected = if win {
            CombatOutcome::Victory
        } else {
            CombatOutcome::Fled
        };
        assert!(
            events.iter().any(|e| matches!(e,
                GameEvent::Combat(acrux_protocol::combat::CombatEvent::Ended { outcome, .. })
                    if *outcome == expected)),
            "{events:?}"
        );
        assert!(
            events.iter().any(|e| matches!(e,
                GameEvent::Stronghold(StrongholdEvent::SiegeResolved { outcome: o, .. })
                    if *o == outcome)),
            "{events:?}"
        );
        assert_eq!(sim.actor_uids().count(), 0, "no attackers linger");
        assert_eq!(treasury(&sim), if win { before + 70 } else { before - 30 });
        assert_eq!(sim.stronghold_tier(None), u32::from(win));
    }
    Ok(())
}

#[test]
fn test_siege_ignored_until_its_deadline_is_settled_without_the_party() -> TestResult {
    let mut sim = keep()?;
    sim.step(GameCommand::LoadArea {
        area_id: id("elsewhere"),
    });
    run(&mut sim, StrongholdCommand::TriggerSiege { siege_id: None });
    sim.step(GameCommand::Advance { delta_secs: 0.1 });
    assert!(!sim.combat_active());
    pass_days(&mut sim, 1);
    assert!(sim.stronghold().is_some_and(|s| s.siege.is_some()));
    // Strength 100 cannot be met, so the keep is sacked.
    let events = pass_days(&mut sim, 1);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Stronghold(StrongholdEvent::SiegeResolved {
            outcome: SiegeOutcome::Sacked,
            gold_lost: 30,
            ..
        })
    )));
    Ok(())
}

#[test]
fn test_stronghold_state_survives_save_and_load() -> TestResult {
    let mut sim = keep()?;
    run(&mut sim, upgrade_gate());
    run(
        &mut sim,
        StrongholdCommand::HireSpecialist {
            specialist_id: id("tam"),
        },
    );
    let wren = sim.party().ok_or("party")?.members()[1].uid;
    run(&mut sim, StrongholdCommand::Bench { member: wren });
    let dir = tempfile::tempdir()?;
    let manager = crate::SaveGameManager::new(dir.path());
    manager.save("keep", &sim.snapshot())?;

    let mut loaded = keep()?;
    loaded.restore(manager.load("keep")?)?;
    assert_eq!(loaded.stronghold(), sim.stronghold());
    pass_days(&mut loaded, 2);
    assert_eq!(loaded.stronghold_tier(Some(&id("gate"))), 1);
    Ok(())
}

#[test]
fn test_finished_building_moves_whoever_stood_on_its_pad() -> TestResult {
    let mut sim = keep()?;
    let uid = sim.party().ok_or("party")?.lead_member_uid();
    sim.step(GameCommand::MoveEntity {
        entity_uid: uid,
        target: WorldPos::from_xyz(0.0, 0.0, 9.5),
    });
    run(&mut sim, upgrade_gate());
    pass_days(&mut sim, 2);
    let at = sim
        .party()
        .and_then(|p| p.member(uid))
        .ok_or("member")?
        .position;
    // Past the 4 m pad around (0, 9), on the side the member stood.
    assert!(at.z() > 13.0 && at.x().abs() < 1e-3, "{at:?}");
    Ok(())
}
