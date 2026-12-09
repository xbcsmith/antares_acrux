// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tests of ambient actors driven through [`Simulation`].

use super::*;
use crate::{FlatGround, SimInteractable};
use acrux_domain::ai::{AiBehavior, PerceptionProfile, RouteMode, ScheduleEntry};
use acrux_domain::types::TimeOfDay;
use acrux_protocol::GameCommand;
use std::collections::BTreeMap;

fn id(name: &str) -> ContentId {
    let Ok(id) = ContentId::new(name) else {
        panic!("valid id");
    };
    id
}

fn sim_with_party_at(x: f32, z: f32) -> Simulation {
    let Ok(def) = ron::from_str(
        r#"(members: [(id: "a", name: "Ada", model_id: "hero", stealth_modifier: -100)])"#,
    ) else {
        panic!("valid party RON");
    };
    let mut sim = Simulation::new(11);
    let spawn = WorldPos::from_xyz(x, 0.0, z);
    assert!(sim.spawn_party(&def, spawn, 0.0, &FlatGround).is_ok());
    sim
}

fn add_actor(sim: &mut Simulation, kind: ActorKind, profile: AiProfile) -> EntityUid {
    let uid = sim.register_interactable(SimInteractable {
        name: "Actor".to_string(),
        kind: kind.into(),
        position: WorldPos::ZERO,
        radius_m: 2.0,
    });
    assert!(sim.register_actor(
        uid,
        ActorSpawn {
            kind,
            position: WorldPos::ZERO,
            yaw_rad: 0.0,
            profile,
            route: vec![id("east"), id("north")],
            triggers: vec![id("tripwire")],
        },
    ));
    uid
}

fn markers(sim: &mut Simulation) {
    let at = |x, z| SimWaypoint {
        position: WorldPos::from_xyz(x, 0.0, z),
        yaw_rad: 0.0,
    };
    sim.set_area_markers(
        BTreeMap::from([(id("east"), at(4.0, 0.0)), (id("north"), at(0.0, 4.0))]),
        vec![SimTrigger {
            id: id("tripwire"),
            position: WorldPos::from_xyz(0.0, 0.0, 30.0),
            shape: TriggerShape::Sphere { radius: 2.0 },
        }],
    );
}

fn run(sim: &mut Simulation, seconds: f32) -> Vec<GameEvent> {
    let mut events = Vec::new();
    let mut elapsed = 0.0;
    while elapsed < seconds {
        events.extend(sim.step(GameCommand::Advance { delta_secs: 0.05 }));
        elapsed += 0.05;
    }
    events
}

fn state(sim: &Simulation, uid: EntityUid) -> ActorState {
    let Some(state) = sim.actor(uid) else {
        panic!("actor must exist");
    };
    state
}

fn behavior(behavior: AiBehavior) -> AiProfile {
    AiProfile {
        behavior,
        perception: None,
    }
}

#[test]
fn test_wandering_actor_moves_stays_in_radius_and_is_deterministic() {
    let play = || {
        let mut sim = sim_with_party_at(50.0, 50.0);
        let uid = add_actor(
            &mut sim,
            ActorKind::Npc,
            behavior(AiBehavior::Wander {
                home_pos: None,
                radius_m: 4.0,
                pause_seconds: 0.2,
            }),
        );
        let mut path = Vec::new();
        for _ in 0..60 {
            run(&mut sim, 0.5);
            path.push(state(&sim, uid).position);
            // Interaction range follows the actor.
            assert_eq!(
                sim.interactable(uid).map(|i| i.position),
                path.last().copied()
            );
        }
        path
    };
    let path = play();
    assert!(
        path.iter()
            .all(|p| p.distance_xz(WorldPos::ZERO) <= 4.0 + 1e-3)
    );
    assert!(path.windows(2).filter(|w| w[0] != w[1]).count() > 10);
    assert_eq!(path, play());
}

#[test]
fn test_patrol_uses_spawn_route_and_visits_waypoints_in_turn() {
    let mut sim = sim_with_party_at(50.0, 50.0);
    markers(&mut sim);
    let uid = add_actor(
        &mut sim,
        ActorKind::Npc,
        behavior(AiBehavior::Patrol {
            waypoint_ids: Vec::new(),
            route_mode: RouteMode::Once,
            pause_seconds: 0.5,
        }),
    );
    run(&mut sim, 2.1);
    assert!(
        state(&sim, uid)
            .position
            .distance_xz(WorldPos::from_xyz(4.0, 0.0, 0.0))
            < 0.2
    );
    run(&mut sim, 6.0);
    let end = WorldPos::from_xyz(0.0, 0.0, 4.0);
    assert!(state(&sim, uid).position.distance_xz(end) < 0.2);
    assert_eq!(state(&sim, uid).speed_mps, 0.0);
}

#[test]
fn test_schedule_moves_anchor_and_animation_with_the_clock() {
    let mut sim = sim_with_party_at(50.0, 50.0);
    markers(&mut sim);
    let entry = |time, waypoint: &str, animation| ScheduleEntry {
        time,
        waypoint_id: id(waypoint),
        animation,
    };
    let uid = add_actor(
        &mut sim,
        ActorKind::Npc,
        behavior(AiBehavior::Schedule {
            entries: vec![
                entry(TimeOfDay::Morning, "east", AnimationAction::Interact),
                entry(TimeOfDay::Night, "north", AnimationAction::Idle),
            ],
        }),
    );
    for (hour, x, z, ambient) in [
        (9, 4.0, 0.0, AnimationAction::Interact),
        (23, 0.0, 4.0, AnimationAction::Idle),
    ] {
        sim.time.hour = hour;
        run(&mut sim, 5.0);
        let now = state(&sim, uid);
        assert!(now.position.distance_xz(WorldPos::from_xyz(x, 0.0, z)) < 0.6);
        assert_eq!(now.ambient, Some(ambient), "hour {hour}");
    }
}

#[test]
fn test_perception_escalates_monsters_but_not_npcs() {
    for (kind, expected, combat) in [
        (ActorKind::Monster, AlertState::Hostile, true),
        (ActorKind::Npc, AlertState::Suspicious, false),
    ] {
        let mut sim = sim_with_party_at(0.0, 8.0);
        let uid = add_actor(
            &mut sim,
            kind,
            AiProfile {
                behavior: AiBehavior::Idle,
                perception: Some(PerceptionProfile {
                    sight_range_m: 12.0,
                    sight_fov_deg: 90.0,
                    hearing_range_m: 4.0,
                    perception_modifier: 0,
                }),
            },
        );
        let events = run(&mut sim, 5.0);
        let now = state(&sim, uid);
        assert_eq!(now.alert, expected, "{kind:?}");
        assert_eq!(sim.in_combat(), combat, "{kind:?}");
        // Both close in on the party and hold at reach.
        let gap = now.position.distance_xz(WorldPos::from_xyz(0.0, 0.0, 8.0));
        assert!((1.0..=1.5).contains(&gap), "{kind:?}: {gap}");
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::AlertChanged {
                alert: AlertState::Suspicious,
                target_uid: Some(_),
                ..
            }
        )));
    }
}

#[test]
fn test_trigger_entry_reports_once_and_alerts_listed_actors() {
    let mut sim = sim_with_party_at(0.0, 30.0);
    markers(&mut sim);
    let uid = add_actor(&mut sim, ActorKind::Monster, AiProfile::default());
    let events = run(&mut sim, 1.0);
    let entries = events
        .iter()
        .filter(|e| matches!(e, GameEvent::TriggerEntered { .. }))
        .count();
    assert_eq!(entries, 1);
    assert_eq!(state(&sim, uid).alert, AlertState::Suspicious);
}

#[test]
fn test_interaction_halts_a_wandering_actor_that_the_lead_chased() {
    let mut sim = sim_with_party_at(0.0, 9.0);
    markers(&mut sim);
    let uid = add_actor(
        &mut sim,
        ActorKind::Npc,
        behavior(AiBehavior::Patrol {
            waypoint_ids: vec![id("east"), id("north")],
            route_mode: RouteMode::Loop,
            pause_seconds: 0.0,
        }),
    );
    sim.step(GameCommand::Interact { target_uid: uid });
    let mut met = false;
    for _ in 0..200 {
        let events = sim.step(GameCommand::Advance { delta_secs: 0.05 });
        if events
            .iter()
            .any(|e| matches!(e, GameEvent::Interacted { .. }))
        {
            met = true;
            break;
        }
    }
    assert!(met, "the lead must catch the moving actor");
    let stopped_at = state(&sim, uid).position;
    run(&mut sim, 1.0);
    assert_eq!(state(&sim, uid).position, stopped_at);
}
