// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Unit tests for [`Simulation`].

use super::*;

fn definition(count: usize) -> PartyDefinition {
    let members = (0..count)
        .map(|i| format!(r#"(id: "m{i}", name: "M{i}", model_id: "hero_knight")"#))
        .collect::<Vec<_>>()
        .join(",");
    let Ok(def) = ron::from_str(&format!("(starting_gold: 10, members: [{members}])")) else {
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
    let events = run(&mut sim, STUCK_TIMEOUT_SECS + 0.5, &Walled);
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
fn test_respawn_keeps_gold() {
    let mut sim = sim_with_party(2);
    let mut def = definition(2);
    def.starting_gold = 999;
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
