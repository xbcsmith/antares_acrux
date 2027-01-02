// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Host API for ambient actors, area markers, and trigger volumes.

use crate::Simulation;
use crate::ai::{Actor, AiContext, Contact};
use crate::movement::MovementWorld;
use acrux_domain::ai::{AiProfile, AlertState};
use acrux_domain::areas::TriggerShape;
use acrux_domain::interaction::ActorKind;
use acrux_domain::models::AnimationAction;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::GameEvent;

/// Speed above which a party member can be heard.
const AUDIBLE_SPEED_MPS: f32 = 0.1;

/// An authored area waypoint.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_sim::SimWaypoint;
///
/// let gate = SimWaypoint { position: WorldPos::ZERO, yaw_rad: 0.0 };
/// assert_eq!(gate.position, WorldPos::ZERO);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimWaypoint {
    /// Position in meters.
    pub position: WorldPos,
    /// Facing for actors stationed here, in radians.
    pub yaw_rad: f32,
}

/// An authored trigger volume.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::TriggerShape;
/// use acrux_domain::types::{ContentId, WorldPos};
/// use acrux_sim::SimTrigger;
///
/// let trigger = SimTrigger {
///     id: ContentId::new("gate").expect("valid slug"),
///     position: WorldPos::ZERO,
///     shape: TriggerShape::Sphere { radius: 2.0 },
/// };
/// assert!(trigger.contains(WorldPos::from_xyz(1.0, 0.0, 0.0)));
/// assert!(!trigger.contains(WorldPos::from_xyz(3.0, 0.0, 0.0)));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SimTrigger {
    /// Identifier from the area definition.
    pub id: ContentId,
    /// Center in meters.
    pub position: WorldPos,
    /// Volume geometry (boxes are axis-aligned).
    pub shape: TriggerShape,
}

impl SimTrigger {
    /// Whether `point` lies inside the volume.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::areas::TriggerShape;
    /// # use acrux_domain::types::{ContentId, WorldPos};
    /// # use acrux_sim::SimTrigger;
    /// let pad = SimTrigger {
    ///     id: ContentId::new("pad").expect("valid slug"),
    ///     position: WorldPos::ZERO,
    ///     shape: TriggerShape::Box { half_extents: [1.0, 1.0, 3.0] },
    /// };
    /// assert!(pad.contains(WorldPos::from_xyz(0.0, 0.0, 2.5)));
    /// ```
    #[must_use]
    pub fn contains(&self, point: WorldPos) -> bool {
        match self.shape {
            TriggerShape::Sphere { radius } => self.position.distance(point) <= radius,
            TriggerShape::Box { half_extents } => {
                let center = self.position.to_array();
                point
                    .to_array()
                    .iter()
                    .zip(center)
                    .zip(half_extents)
                    .all(|((p, c), half)| (p - c).abs() <= half)
            }
        }
    }
}

/// How an area actor starts out.
///
/// # Examples
///
/// ```
/// use acrux_domain::ai::AiProfile;
/// use acrux_domain::interaction::ActorKind;
/// use acrux_domain::types::WorldPos;
/// use acrux_sim::ActorSpawn;
///
/// let spawn = ActorSpawn {
///     kind: ActorKind::Npc,
///     position: WorldPos::ZERO,
///     yaw_rad: 0.0,
///     profile: AiProfile::default(),
///     route: Vec::new(),
///     triggers: Vec::new(),
/// };
/// assert_eq!(spawn.kind, ActorKind::Npc);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ActorSpawn {
    /// NPC or monster; only monsters turn hostile.
    pub kind: ActorKind,
    /// Spawn and home position.
    pub position: WorldPos,
    /// Spawn facing in radians.
    pub yaw_rad: f32,
    /// Authored behavior and senses.
    pub profile: AiProfile,
    /// Waypoints used by a patrol that lists none of its own.
    pub route: Vec<ContentId>,
    /// Triggers that alert this actor.
    pub triggers: Vec<ContentId>,
}

/// Current state of an actor, for presentation.
///
/// # Examples
///
/// ```
/// use acrux_domain::ai::AlertState;
/// use acrux_domain::interaction::ActorKind;
/// use acrux_domain::types::WorldPos;
/// use acrux_sim::ActorState;
///
/// let state = ActorState {
///     kind: ActorKind::Monster,
///     position: WorldPos::ZERO,
///     yaw_rad: 0.0,
///     speed_mps: 0.0,
///     alert: AlertState::Unaware,
///     ambient: None,
/// };
/// assert!(state.ambient.is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActorState {
    /// NPC or monster.
    pub kind: ActorKind,
    /// Feet position in meters.
    pub position: WorldPos,
    /// Facing yaw in radians.
    pub yaw_rad: f32,
    /// Horizontal speed over the last tick.
    pub speed_mps: f32,
    /// Awareness of the party.
    pub alert: AlertState,
    /// Scheduled animation while standing at a schedule anchor.
    pub ambient: Option<AnimationAction>,
}

/// What a crowd steering system needs to know about one walker.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::{EntityUid, WorldPos};
/// use acrux_sim::CrowdIntent;
///
/// let standing = CrowdIntent {
///     uid: EntityUid::new(),
///     position: WorldPos::ZERO,
///     goal: None,
///     speed_mps: 2.0,
/// };
/// assert!(standing.goal.is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrowdIntent {
    /// Party member or actor.
    pub uid: EntityUid,
    /// Current position.
    pub position: WorldPos,
    /// Destination, or `None` while standing or directly steered.
    pub goal: Option<WorldPos>,
    /// Intended gait speed in meters per second (always positive).
    pub speed_mps: f32,
}

impl Simulation {
    /// Replaces the area's waypoints and trigger volumes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_sim::Simulation;
    /// let mut sim = Simulation::new(1);
    /// sim.set_area_markers(Default::default(), Vec::new());
    /// ```
    pub fn set_area_markers(
        &mut self,
        waypoints: std::collections::BTreeMap<ContentId, SimWaypoint>,
        triggers: Vec<SimTrigger>,
    ) {
        self.waypoints = waypoints;
        self.triggers = triggers;
        self.occupied_triggers.clear();
    }

    /// Gives a registered interactable an AI brain. Returns `false` if `uid`
    /// is not a registered interactable.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::{ActorKind, InteractableKind};
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{ActorSpawn, SimInteractable, Simulation};
    /// let mut sim = Simulation::new(1);
    /// let uid = sim.register_interactable(SimInteractable {
    ///     name: "Elder".to_string(),
    ///     kind: InteractableKind::Npc,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 2.0,
    /// });
    /// let spawn = ActorSpawn {
    ///     kind: ActorKind::Npc,
    ///     position: WorldPos::ZERO,
    ///     yaw_rad: 0.0,
    ///     profile: Default::default(),
    ///     route: Vec::new(),
    ///     triggers: Vec::new(),
    /// };
    /// assert!(sim.register_actor(uid, spawn));
    /// assert_eq!(sim.actor_uids().collect::<Vec<_>>(), [uid]);
    /// assert_eq!(sim.actor(uid).map(|a| a.speed_mps), Some(0.0));
    /// ```
    pub fn register_actor(&mut self, uid: EntityUid, spawn: ActorSpawn) -> bool {
        if !self.interactables.contains_key(&uid) {
            return false;
        }
        self.actors.retain(|a| a.uid != uid);
        self.actors
            .push(Actor::new(uid, spawn, self.controls.walk_speed_mps));
        true
    }

    /// State of one actor.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::types::EntityUid;
    /// # use acrux_sim::Simulation;
    /// assert!(Simulation::new(1).actor(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn actor(&self, uid: EntityUid) -> Option<ActorState> {
        self.actors
            .iter()
            .find(|a| a.uid == uid)
            .map(|a| ActorState {
                kind: a.spawn.kind,
                position: a.position,
                yaw_rad: a.yaw_rad,
                speed_mps: a.speed_mps,
                alert: a.awareness.alert,
                ambient: a.ambient,
            })
    }

    /// Actors in registration order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_sim::Simulation;
    /// assert_eq!(Simulation::new(1).actor_uids().count(), 0);
    /// ```
    pub fn actor_uids(&self) -> impl Iterator<Item = EntityUid> + '_ {
        self.actors.iter().map(|a| a.uid)
    }

    /// Whether a tactical encounter is under way or any monster is hostile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_sim::Simulation;
    /// assert!(!Simulation::new(1).in_combat());
    /// ```
    #[must_use]
    pub fn in_combat(&self) -> bool {
        self.combat_active()
            || self
                .actors
                .iter()
                .any(|a| a.awareness.alert == AlertState::Hostile)
    }

    /// Horizontal speed of a party member or actor over the last tick.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::types::EntityUid;
    /// # use acrux_sim::Simulation;
    /// assert_eq!(Simulation::new(1).speed_of(EntityUid::new()), 0.0);
    /// ```
    #[must_use]
    pub fn speed_of(&self, uid: EntityUid) -> f32 {
        self.velocities.get(&uid).map_or_else(
            || self.actor(uid).map_or(0.0, |a| a.speed_mps),
            |[x, z]| x.hypot(*z),
        )
    }

    /// Positions and destinations of every walker, for crowd steering.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_sim::Simulation;
    /// assert!(Simulation::new(1).crowd_agents().is_empty());
    /// ```
    #[must_use]
    pub fn crowd_agents(&self) -> Vec<CrowdIntent> {
        let speed = self.party_gait_mps();
        let party = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .map(|m| CrowdIntent {
                uid: m.uid,
                position: m.position,
                goal: self.orders.get(&m.uid).map(|r| r.destination()),
                speed_mps: speed,
            });
        let actors = self.actors.iter().map(|a| CrowdIntent {
            uid: a.uid,
            position: a.position,
            goal: a.route.as_ref().map(|r| r.destination()),
            speed_mps: a.gait_mps,
        });
        party.chain(actors).collect()
    }

    pub(crate) fn update_triggers(&mut self, events: &mut Vec<GameEvent>) {
        let Some(party) = &self.party else {
            return;
        };
        for trigger in &self.triggers {
            for member in party.members() {
                let key = (trigger.id.clone(), member.uid);
                if !trigger.contains(member.position) {
                    if self.occupied_triggers.remove(&key) {
                        self.scripts
                            .note_trigger_exit(trigger.id.clone(), member.uid);
                    }
                    continue;
                }
                if !self.occupied_triggers.insert(key) {
                    continue;
                }
                events.push(GameEvent::TriggerEntered {
                    trigger_id: trigger.id.clone(),
                    entity_uid: member.uid,
                });
                for actor in &mut self.actors {
                    if !actor.spawn.triggers.contains(&trigger.id) {
                        continue;
                    }
                    let before = actor.awareness.alert;
                    actor.awareness.alarm(member.uid, member.position);
                    if actor.awareness.alert != before {
                        actor.route = None;
                        events.push(GameEvent::AlertChanged {
                            entity_uid: actor.uid,
                            alert: actor.awareness.alert,
                            target_uid: actor.awareness.target,
                        });
                    }
                }
            }
        }
    }

    pub(crate) fn advance_actors(
        &mut self,
        dt: f32,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if !world.navigation_ready() {
            return;
        }
        let contacts: Vec<Contact> = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .map(|m| Contact {
                uid: m.uid,
                position: m.position,
                stealth_modifier: m.stealth_modifier,
                moving: self.speed_of(m.uid) > AUDIBLE_SPEED_MPS,
            })
            .collect();
        let mut context = AiContext {
            world,
            rng: &mut self.rng,
            waypoints: &self.waypoints,
            party: &contacts,
            time_of_day: self.time.time_of_day(),
            walk_speed: self.controls.walk_speed_mps,
            run_speed: self.controls.run_speed_mps,
        };
        for actor in &mut self.actors {
            if self.combat.is_participant(actor.uid) {
                actor.speed_mps = 0.0;
                actor.route = None;
                continue;
            }
            let (before, start) = (actor.awareness.alert, actor.position);
            actor.tick(&mut context, dt);
            if actor.awareness.alert != before {
                events.push(GameEvent::AlertChanged {
                    entity_uid: actor.uid,
                    alert: actor.awareness.alert,
                    target_uid: actor.awareness.target,
                });
            }
            if actor.position != start {
                if let Some(target) = self.interactables.get_mut(&actor.uid) {
                    target.position = actor.position;
                }
                events.push(GameEvent::EntityMoved {
                    entity_uid: actor.uid,
                    position: actor.position,
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "actor_tests.rs"]
mod tests;
