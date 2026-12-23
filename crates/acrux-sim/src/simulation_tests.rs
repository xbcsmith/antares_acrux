// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Unit tests for [`Simulation`].

use super::*;
use crate::interact::DoorState;
use crate::interact::SimInteractable;
use crate::movement::PathOutcome;
use crate::route::{ARRIVAL_EPSILON_M, MAX_REPATHS, STUCK_TIMEOUT_SECS};
use acrux_domain::interaction::InteractableKind;
use acrux_nav::formation::slot_position;

fn definition(count: usize) -> PartyDefinition {
    let members = (0..count)
        .map(|i| {
            let gold = if i == 0 { 10 } else { 0 };
            format!(r#"(id: "m{i}", name: "M{i}", model_id: "hero_knight", starting_gold: {gold})"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    let Ok(def) = ron::from_str(&format!("(members: [{members}])")) else {
        panic!("valid party RON");
    };
    def
}

fn sim_with_party(count: usize) -> Simulation {
    let mut sim = Simulation::new(7);
    assert!(
        sim.spawn_party(&definition(count), WorldPos::ZERO, 0.0, &FlatGround)
            .is_ok()
    );
    sim
}

fn run(sim: &mut Simulation, seconds: f32, world: &dyn MovementWorld) -> Vec<GameEvent> {
    let mut events = Vec::new();
    let mut elapsed = 0.0;
    while elapsed < seconds {
        events.extend(sim.step_with_world(GameCommand::Advance { delta_secs: 0.05 }, world));
        elapsed += 0.05;
    }
    events
}

fn lead_pos(sim: &Simulation) -> WorldPos {
    let Some(party) = sim.party() else {
        panic!("party must exist");
    };
    party.lead().position
}

fn chest(sim: &mut Simulation, x: f32) -> EntityUid {
    sim.register_interactable(SimInteractable {
        name: "Chest".to_string(),
        kind: InteractableKind::Container,
        position: WorldPos::from_xyz(x, 0.0, 0.0),
        radius_m: 2.0,
    })
}

struct Walled;

impl MovementWorld for Walled {
    fn resolve_step(&self, _from: WorldPos, _x: f32, _z: f32) -> Option<WorldPos> {
        None
    }
}

#[test]
fn test_spawn_party_gives_each_member_its_own_position() {
    let sim = sim_with_party(6);
    let Some(party) = sim.party() else {
        panic!("party must exist");
    };
    let members = party.members();
    assert_eq!(members.len(), 6);
    for (i, a) in members.iter().enumerate() {
        for b in &members[i + 1..] {
            assert!(a.position.distance_xz(b.position) > 0.5);
        }
    }
}

#[test]
fn test_lead_commands_switch_and_reject() {
    let mut sim = sim_with_party(3);
    let events = sim.step(GameCommand::SelectLeadSlot { slot: 1 });
    assert!(matches!(events.as_slice(), [GameEvent::LeadChanged { .. }]));
    assert!(sim.step(GameCommand::SelectLeadSlot { slot: 1 }).is_empty());
    assert!(matches!(
        sim.step(GameCommand::SelectLeadSlot { slot: 5 }).as_slice(),
        [GameEvent::CommandRejected { .. }]
    ));
    sim.step(GameCommand::CycleLead);
    assert_eq!(sim.party().map(Party::lead_slot), Some(2));
}

#[test]
fn test_move_party_to_walks_everyone_there() {
    let mut sim = sim_with_party(4);
    let target = WorldPos::from_xyz(10.0, 0.0, 0.0);
    sim.step(GameCommand::MovePartyTo { target });
    run(&mut sim, 6.0, &FlatGround);
    assert!(lead_pos(&sim).distance_xz(target) <= ARRIVAL_EPSILON_M);
    let near = sim.party().map(|p| {
        p.members()
            .iter()
            .all(|m| m.position.distance_xz(target) < 5.0)
    });
    assert_eq!(near, Some(true));
}

#[test]
fn test_move_party_to_rejects_non_finite_target() {
    let mut sim = sim_with_party(1);
    let events = sim.step(GameCommand::MovePartyTo {
        target: WorldPos::from_xyz(f32::NAN, 0.0, 0.0),
    });
    assert!(matches!(
        events.as_slice(),
        [GameEvent::CommandRejected { .. }]
    ));
}

#[test]
fn test_steer_moves_lead_and_companions_follow() {
    let mut sim = sim_with_party(2);
    sim.step(GameCommand::SteerLead {
        direction: [0.0, 5.0],
        run: false,
    });
    run(&mut sim, 3.0, &FlatGround);
    let lead = lead_pos(&sim);
    assert!(
        (lead.z() - 6.0).abs() < 0.2,
        "2 m/s for 3 s, got {}",
        lead.z()
    );
    let companion = sim.party().map(|p| p.members()[1].position);
    assert!(companion.is_some_and(|p| p.z() > 2.0));
}

#[test]
fn test_companions_do_not_outpace_a_walking_lead() {
    let mut sim = sim_with_party(2);
    sim.step(GameCommand::SteerLead {
        direction: [1.0, 0.0],
        run: false,
    });
    let companion = |sim: &Simulation| sim.party().map(|p| p.members()[1].position);
    let mut previous = companion(&sim);
    for _ in 0..40 {
        run(&mut sim, 0.05, &FlatGround);
        let now = companion(&sim);
        let moved = previous.zip(now).map(|(a, b)| a.distance_xz(b));
        assert!(moved.is_some_and(|d| d <= 2.0 * 0.05 + 1e-4), "{moved:?}");
        previous = now;
    }
}

#[test]
fn test_interact_in_range_is_immediate() {
    let mut sim = sim_with_party(1);
    let uid = chest(&mut sim, 1.5);
    let events = sim.step(GameCommand::Interact { target_uid: uid });
    assert!(matches!(events.as_slice(), [GameEvent::Interacted { .. }]));
}

#[test]
fn test_interact_out_of_range_approaches_then_interacts() {
    let mut sim = sim_with_party(1);
    let uid = chest(&mut sim, 9.0);
    let events = sim.step(GameCommand::Interact { target_uid: uid });
    assert!(matches!(
        events.as_slice(),
        [GameEvent::InteractionQueued { .. }]
    ));
    assert_eq!(sim.pending_interaction(), Some(uid));
    let events = run(&mut sim, 4.0, &FlatGround);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::Interacted { .. }))
    );
    assert_eq!(sim.pending_interaction(), None);
    let x = lead_pos(&sim).x();
    assert!((6.9..=7.5).contains(&x), "stops at the radius, got {x}");
}

#[test]
fn test_new_order_cancels_queued_interaction() {
    let mut sim = sim_with_party(1);
    let uid = chest(&mut sim, 9.0);
    sim.step(GameCommand::Interact { target_uid: uid });
    let events = sim.step(GameCommand::CancelOrders);
    assert_eq!(
        events,
        vec![GameEvent::InteractionCancelled { target_uid: uid }]
    );
}

#[test]
fn test_blocked_movement_times_out_and_cancels_interaction() {
    let mut sim = sim_with_party(1);
    let uid = chest(&mut sim, 9.0);
    sim.step(GameCommand::Interact { target_uid: uid });
    // One initial attempt plus the re-paths, each timing out.
    let patience = f32::from(MAX_REPATHS + 1) * STUCK_TIMEOUT_SECS;
    let events = run(&mut sim, patience + 0.5, &Walled);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, GameEvent::MovementBlocked { .. }))
    );
    assert!(events.contains(&GameEvent::InteractionCancelled { target_uid: uid }));
}

#[test]
fn test_advance_moves_the_clock_and_ignores_bad_delta() {
    let mut sim = Simulation::new(1);
    let start = sim.time;
    sim.step(GameCommand::Advance {
        delta_secs: f32::NAN,
    });
    assert_eq!(sim.time, start);
    run(&mut sim, 2.1, &FlatGround);
    assert_eq!(sim.time.minute, start.minute + 2);
}

#[test]
fn test_clock_follows_the_campaign_minutes_per_second() {
    // (minutes per second, expected minutes after 2.1 s)
    for (rate, expected) in [(0.0, 0), (1.0, 2), (10.0, 21)] {
        let mut sim = Simulation::new(1);
        let mut rules = acrux_domain::rules::RulesContent::default();
        rules.levels.system.time.minutes_per_second = rate;
        sim.set_rules(rules);
        let start = u32::from(sim.time.hour) * 60 + u32::from(sim.time.minute);
        run(&mut sim, 2.1, &FlatGround);
        let now = u32::from(sim.time.hour) * 60 + u32::from(sim.time.minute);
        assert_eq!(now - start, expected, "rate {rate}");
    }
}

#[test]
fn test_travel_between_areas_costs_the_campaign_travel_minutes()
-> Result<(), Box<dyn std::error::Error>> {
    let (a, b) = (
        acrux_domain::types::ContentId::new("a")?,
        acrux_domain::types::ContentId::new("b")?,
    );
    // (travel minutes, expected minutes spent on the second load)
    for (travel, expected) in [(0, 0), (10, 10), (90, 90)] {
        let mut sim = Simulation::new(1);
        let mut rules = acrux_domain::rules::RulesContent::default();
        rules.levels.system.time.travel_minutes = travel;
        sim.set_rules(rules);
        let at = |sim: &Simulation| {
            (
                u32::from(sim.time.hour) * 60 + u32::from(sim.time.minute),
                sim.time.second,
            )
        };
        let start = at(&sim);
        sim.step(GameCommand::LoadArea { area_id: a.clone() });
        assert_eq!(at(&sim), start, "the first area is free");
        sim.step(GameCommand::LoadArea { area_id: b.clone() });
        assert_eq!(at(&sim).0 - start.0, expected, "travel {travel}");
    }
    Ok(())
}

#[test]
fn test_respawn_keeps_gold() {
    let mut sim = sim_with_party(2);
    let mut def = definition(2);
    def.members[0].starting_gold = 999;
    assert!(
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
            .is_ok()
    );
    assert_eq!(sim.party().map(|p| p.gold), Some(10));
}

#[test]
fn test_identical_command_sequences_are_deterministic() {
    let play = || {
        let mut sim = sim_with_party(3);
        sim.step(GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(4.0, 0.0, 7.0),
        });
        run(&mut sim, 3.0, &FlatGround);
        sim.party()
            .map(|p| p.members().iter().map(|m| m.position).collect::<Vec<_>>())
    };
    assert_eq!(play(), play());
}

fn member(sim: &Simulation, slot: usize) -> (EntityUid, WorldPos) {
    let Some(member) = sim.party().and_then(|p| p.members().get(slot)) else {
        panic!("member {slot} must exist");
    };
    (member.uid, member.position)
}

#[test]
fn test_follow_modes_decide_who_walks_with_the_lead() {
    let cases = [
        (PartyFollowMode::FollowAll, [true, true]),
        (PartyFollowMode::HoldSelected, [false, true]),
        (PartyFollowMode::SoloLeader, [false, false]),
    ];
    for (mode, expected) in cases {
        let mut sim = sim_with_party(3);
        let (held, held_start) = member(&sim, 1);
        let other_start = member(&sim, 2).1;
        sim.step(GameCommand::SetMemberHold {
            entity_uid: held,
            hold: true,
        });
        sim.step(GameCommand::SetFollowMode { mode });
        sim.step(GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(0.0, 0.0, 12.0),
        });
        run(&mut sim, 5.0, &FlatGround);
        let moved = [(1, held_start), (2, other_start)]
            .map(|(slot, start)| member(&sim, slot).1.distance_xz(start) > 5.0);
        assert_eq!(moved, expected, "{mode:?}");
    }
}

#[test]
fn test_changing_formation_regroups_followers_into_the_new_slots() {
    let mut sim = sim_with_party(2);
    let events = sim.step(GameCommand::SetFormation {
        formation: FormationKind::Spread,
    });
    assert_eq!(
        events,
        vec![GameEvent::FormationChanged {
            formation: FormationKind::Spread
        }]
    );
    run(&mut sim, 3.0, &FlatGround);
    let slot = slot_position(FormationKind::Spread, WorldPos::ZERO, 0.0, 0);
    assert!(member(&sim, 1).1.distance_xz(slot) <= ARRIVAL_EPSILON_M);
}

/// Nobody can step anywhere west of `x = -20`.
struct Pit;

impl MovementWorld for Pit {
    fn resolve_step(&self, from: WorldPos, x: f32, z: f32) -> Option<WorldPos> {
        (from.x() > -20.0).then(|| WorldPos::from_xyz(x, from.y(), z))
    }
}

/// Reports every destination as cut off.
struct Severed;

impl MovementWorld for Severed {
    fn resolve_step(&self, from: WorldPos, x: f32, z: f32) -> Option<WorldPos> {
        Some(WorldPos::from_xyz(x, from.y(), z))
    }
    fn find_path(&self, _from: WorldPos, _to: WorldPos) -> PathOutcome {
        PathOutcome::Unreachable
    }
}

#[test]
fn test_stuck_follower_catches_up_only_when_far_and_following() {
    let cases = [
        (-30.0, false, false, true),
        (-30.0, true, false, false),
        (-22.0, false, false, false),
        // Stranded, but a hostile-aware monster means the party is in combat.
        (-30.0, false, true, false),
    ];
    for (x, held, hostile, caught_up) in cases {
        let mut sim = sim_with_party(2);
        if hostile {
            let monster = sim.register_interactable(SimInteractable {
                name: "Goblin".to_string(),
                kind: InteractableKind::Monster,
                position: WorldPos::from_xyz(200.0, 0.0, 200.0),
                radius_m: 1.0,
            });
            sim.register_actor(
                monster,
                crate::actors::ActorSpawn {
                    kind: acrux_domain::interaction::ActorKind::Monster,
                    position: WorldPos::from_xyz(200.0, 0.0, 200.0),
                    yaw_rad: 0.0,
                    profile: Default::default(),
                    route: Vec::new(),
                    triggers: Vec::new(),
                },
            );
            if let Some(actor) = sim.actors.iter_mut().find(|a| a.uid == monster) {
                actor.awareness.alert = acrux_domain::ai::AlertState::Hostile;
            }
        }
        let (companion, _) = member(&sim, 1);
        sim.step(GameCommand::MoveEntity {
            entity_uid: companion,
            target: WorldPos::from_xyz(x, 0.0, 0.0),
        });
        if held {
            sim.step(GameCommand::SetMemberHold {
                entity_uid: companion,
                hold: true,
            });
            sim.step(GameCommand::SetFollowMode {
                mode: PartyFollowMode::HoldSelected,
            });
        }
        sim.step_with_world(
            GameCommand::SteerLead {
                direction: [0.0, 1.0],
                run: false,
            },
            &Pit,
        );
        let mut events = Vec::new();
        for _ in 0..100 {
            // Keep the monster hostile-aware: its alert would otherwise decay.
            if hostile {
                for actor in &mut sim.actors {
                    actor.awareness.alert = acrux_domain::ai::AlertState::Hostile;
                }
            }
            events.extend(run(&mut sim, 0.05, &Pit));
        }
        let recovered = events
            .iter()
            .any(|e| matches!(e, GameEvent::CompanionCaughtUp { .. }));
        assert_eq!(recovered, caught_up, "x {x} held {held} hostile {hostile}");
        let distance = member(&sim, 1).1.distance_xz(lead_pos(&sim));
        assert_eq!(
            distance < 10.0,
            caught_up,
            "x {x} held {held} hostile {hostile}"
        );
    }
}

#[test]
fn test_unreachable_destinations_are_refused() {
    let mut sim = sim_with_party(1);
    let uid = chest(&mut sim, 9.0);
    for command in [
        GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(5.0, 0.0, 0.0),
        },
        GameCommand::Interact { target_uid: uid },
    ] {
        let events = sim.step_with_world(command, &Severed);
        assert!(matches!(
            events.as_slice(),
            [GameEvent::CommandRejected { .. }]
        ));
    }
}

#[test]
fn test_door_interaction_respects_lock_and_occupied_doorway() {
    let door_state = |open, locked| DoorState { open, locked };
    // (initial, x of the door, opens afterwards)
    let cases = [
        (door_state(false, false), 1.5, true),
        (door_state(true, false), 1.5, false),
        (door_state(false, true), 1.5, false),
        // The lead stands in this open doorway, so it must stay open.
        (door_state(true, false), 0.3, true),
    ];
    for (initial, x, open) in cases {
        let mut sim = sim_with_party(1);
        let uid = sim.register_interactable(SimInteractable {
            name: "Gate".to_string(),
            kind: InteractableKind::Door,
            position: WorldPos::from_xyz(x, 0.0, 0.0),
            radius_m: 2.0,
        });
        assert!(sim.register_door(uid, initial));
        let events = sim.step(GameCommand::Interact { target_uid: uid });
        assert_eq!(
            sim.door_state(uid).map(|d| d.open),
            Some(open),
            "{initial:?}"
        );
        let locked = events
            .iter()
            .any(|e| matches!(e, GameEvent::DoorLocked { .. }));
        assert_eq!(locked, initial.locked, "{initial:?}");
        let changed = events
            .iter()
            .any(|e| matches!(e, GameEvent::DoorStateChanged { .. }));
        assert_eq!(changed, initial.open != open, "{initial:?}");
    }
}

#[test]
fn test_recruit_grants_starting_purse_once_not_on_inn_rejoin()
-> Result<(), Box<dyn std::error::Error>> {
    let def = PartyDefinition::from_ron(
        r#"(characters: [
            (id: "lead", name: "Lead", model_id: "hero_knight", in_party: true, starting_gold: 10, starting_gems: 1),
            (id: "ally", name: "Ally", model_id: "hero_knight", in_party: false, starting_gold: 35, starting_gems: 4),
        ])"#,
    )?;
    let rules = acrux_domain::rules::RulesContent {
        npcs: acrux_domain::npc::NpcDatabase::from_ron(
            r#"[(id: "inn", name: "Inn", features: (is_innkeeper: true))]"#,
        )?,
        ..Default::default()
    };
    let mut sim = Simulation::new(7);
    sim.set_rules(rules);
    sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)?;

    assert_eq!(sim.party().map(|p| (p.gold, p.gems)), Some((10, 1)));
    let ally_id = ContentId::new("ally")?;
    let mut events = Vec::new();
    sim.recruit(&ally_id, &mut events)?;
    assert_eq!(sim.party().map(|p| (p.gold, p.gems)), Some((45, 5)));

    let ally_uid = sim
        .party()
        .ok_or("party")?
        .members()
        .iter()
        .find(|m| m.id == ally_id)
        .ok_or("ally in party")?
        .uid;
    let inn_id = ContentId::new("inn")?;
    sim.step(GameCommand::Economy(
        acrux_protocol::economy::EconomyCommand::LeaveAtInn {
            npc_id: inn_id.clone(),
            member: ally_uid,
        },
    ));
    sim.step(GameCommand::Economy(
        acrux_protocol::economy::EconomyCommand::JoinFromInn {
            npc_id: inn_id,
            character_id: ally_id,
        },
    ));
    assert_eq!(sim.party().map(|p| (p.gold, p.gems)), Some((45, 5)));
    Ok(())
}

#[test]
fn test_test_campaign_wayfarer_combat_and_peaceful_paths_end_to_end()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::ActorSpawn;
    use acrux_domain::interaction::ActorKind;
    use acrux_domain::rules::RulesContent;
    use acrux_protocol::ScriptNotice;
    use acrux_protocol::combat::CombatOutcome;
    use acrux_protocol::dialogue::DialogueCommand;

    let data_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
    let rules = RulesContent::load_from_dir(&data_dir)?;
    let party_def = PartyDefinition::load_from_file(&data_dir.join("characters.ron"))?;
    let wayfarer_id = ContentId::new("wayfarer")?;

    let spawn_wayfarer_sim = || -> Result<(Simulation, EntityUid), Box<dyn std::error::Error>> {
        let mut sim = Simulation::new(19);
        sim.set_rules(rules.clone());
        sim.spawn_party(&party_def, WorldPos::ZERO, 0.0, &FlatGround)?;
        let pos = WorldPos::from_xyz(0.0, 0.0, 2.0);
        let uid = sim.register_interactable(SimInteractable {
            name: "Wary Wayfarer".to_string(),
            kind: ActorKind::Npc.into(),
            position: pos,
            radius_m: 3.0,
        });
        sim.register_actor(
            uid,
            ActorSpawn {
                kind: ActorKind::Npc,
                position: pos,
                yaw_rad: std::f32::consts::PI,
                profile: Default::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        sim.note_npc_definition(uid, &wayfarer_id);
        Ok((sim, uid))
    };

    // 1. Combat path: "Draw your weapon!" -> boss fight with support goblin.
    let (mut combat_sim, wayfarer_uid) = spawn_wayfarer_sim()?;
    combat_sim.step(GameCommand::Interact {
        target_uid: wayfarer_uid,
    });
    assert!(combat_sim.dialogue_active());

    let events = combat_sim.step(GameCommand::Dialogue(DialogueCommand::Choose { index: 4 }));
    assert!(!combat_sim.dialogue_active());
    assert!(combat_sim.combat_active());
    assert!(!combat_sim.can_flee());
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Script(ScriptNotice::ActorDespawned { uid }) if *uid == wayfarer_uid
    )));
    let spawned_defs: Vec<ContentId> = events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Script(ScriptNotice::ActorSpawned { definition_id, .. }) => {
                Some(definition_id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        spawned_defs,
        vec![
            ContentId::new("wayfarer_ambusher")?,
            ContentId::new("goblin")?
        ]
    );

    for monster in combat_sim.combat.monsters.values_mut() {
        monster.hp = 0;
        monster.dead = true;
    }
    let mut out = Vec::new();
    combat_sim.finish(CombatOutcome::Victory, &mut out);
    assert!(combat_sim.flags().get("wayfarer_defeated"));
    assert!(combat_sim.should_suppress_npc(&wayfarer_id));

    // 2. Peaceful path: "[Knight] By my oath, stand aside." -> suppress_flag without combat.
    let (mut peaceful_sim, wayfarer_uid) = spawn_wayfarer_sim()?;
    peaceful_sim.step(GameCommand::Interact {
        target_uid: wayfarer_uid,
    });
    assert!(peaceful_sim.dialogue_active());
    peaceful_sim.step(GameCommand::Dialogue(DialogueCommand::Choose { index: 2 }));
    assert!(!peaceful_sim.dialogue_active());
    assert!(!peaceful_sim.combat_active());
    assert!(peaceful_sim.flags().get("wayfarer_pacified"));
    assert!(peaceful_sim.actor(wayfarer_uid).is_none());
    assert!(peaceful_sim.should_suppress_npc(&wayfarer_id));
    Ok(())
}
