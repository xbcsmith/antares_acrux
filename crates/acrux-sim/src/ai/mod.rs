// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Runtime brains driving NPCs and monsters from their authored
//! [`AiProfile`](acrux_domain::ai::AiProfile).

mod behavior;
mod perception;

pub use perception::{EYE_HEIGHT_M, HOSTILE_MEMORY_SECS, PERCEPTION_INTERVAL_SECS, SUSPICION_SECS};

use crate::actors::{ActorSpawn, SimWaypoint};
use crate::movement::{MovementWorld, yaw_toward};
use crate::route::{Route, RouteStatus};
use acrux_domain::ai::{AiBehavior, AlertState};
use acrux_domain::interaction::ActorKind;
use acrux_domain::models::AnimationAction;
use acrux_domain::skills::SkillResolver;
use acrux_domain::types::{ContentId, EntityUid, TimeOfDay, WorldPos};
use behavior::{PatrolCursor, schedule_entry, wander_destination};
use perception::{Awareness, Sense, sense};
use rand::RngExt;
use rand_chacha::ChaCha8Rng;
use std::collections::BTreeMap;

/// Distance at which an engaging or investigating actor stops.
pub const MELEE_REACH_M: f32 = 1.5;
/// Seconds an actor stands still after being interacted with.
pub const INTERACTION_PAUSE_SECS: f32 = 3.0;
const ANCHOR_RADIUS_M: f32 = 0.5;
const RETRY_PAUSE_SECS: f32 = 3.0;

/// A party member as the actors perceive them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Contact {
    pub(crate) uid: EntityUid,
    pub(crate) position: WorldPos,
    pub(crate) stealth_modifier: i32,
    pub(crate) moving: bool,
}

/// Everything a brain may consult during one tick.
pub(crate) struct AiContext<'a> {
    pub(crate) world: &'a dyn MovementWorld,
    pub(crate) rng: &'a mut ChaCha8Rng,
    pub(crate) waypoints: &'a BTreeMap<ContentId, SimWaypoint>,
    pub(crate) party: &'a [Contact],
    pub(crate) time_of_day: TimeOfDay,
    pub(crate) walk_speed: f32,
    pub(crate) run_speed: f32,
}

/// One ambient NPC or monster.
#[derive(Debug, Clone)]
pub(crate) struct Actor {
    pub(crate) uid: EntityUid,
    pub(crate) spawn: ActorSpawn,
    pub(crate) position: WorldPos,
    pub(crate) yaw_rad: f32,
    /// Horizontal speed over the last tick.
    pub(crate) speed_mps: f32,
    /// Speed the actor intends to move at.
    pub(crate) gait_mps: f32,
    pub(crate) route: Option<Route>,
    pub(crate) awareness: Awareness,
    pub(crate) ambient: Option<AnimationAction>,
    patrol: PatrolCursor,
    pause_secs: f32,
    interaction_pause_secs: f32,
}

impl Actor {
    pub(crate) fn new(uid: EntityUid, spawn: ActorSpawn, walk_speed: f32) -> Self {
        Self {
            uid,
            position: spawn.position,
            yaw_rad: spawn.yaw_rad,
            speed_mps: 0.0,
            gait_mps: walk_speed,
            route: None,
            awareness: Awareness::default(),
            ambient: None,
            patrol: PatrolCursor::default(),
            pause_secs: 0.0,
            interaction_pause_secs: 0.0,
            spawn,
        }
    }

    /// Stops and turns toward whoever is interacting with the actor.
    pub(crate) fn hold_for_interaction(&mut self, member: WorldPos) {
        self.interaction_pause_secs = INTERACTION_PAUSE_SECS;
        self.route = None;
        self.speed_mps = 0.0;
        self.face(member);
    }

    fn face(&mut self, point: WorldPos) {
        if let Some(yaw) = yaw_toward(self.position, point) {
            self.yaw_rad = yaw;
        }
    }

    /// Senses, decides, and moves for `dt` seconds.
    pub(crate) fn tick(&mut self, ctx: &mut AiContext<'_>, dt: f32) {
        let before = self.awareness.alert;
        self.perceive(ctx, dt);
        if self.awareness.alert != before {
            // A new priority replaces whatever the actor was walking to.
            self.route = None;
            self.pause_secs = 0.0;
        }
        self.ambient = None;
        let start = self.position;
        if self.interaction_pause_secs > 0.0 {
            self.interaction_pause_secs -= dt;
        } else {
            match self.awareness.alert {
                AlertState::Unaware => self.ambient_behavior(ctx, dt),
                AlertState::Suspicious => self.approach(ctx, ctx.walk_speed),
                AlertState::Hostile => self.approach(ctx, ctx.run_speed),
            }
            self.walk(ctx.world, dt);
        }
        self.speed_mps = start.distance_xz(self.position) / dt;
    }

    fn perceive(&mut self, ctx: &mut AiContext<'_>, dt: f32) {
        self.awareness.decay(dt);
        let Some(profile) = self.spawn.profile.perception else {
            return;
        };
        self.awareness.next_check_secs -= dt;
        if self.awareness.next_check_secs > 0.0 {
            return;
        }
        self.awareness.next_check_secs = PERCEPTION_INTERVAL_SECS;
        let mut sensed: Vec<(Contact, Sense)> = ctx
            .party
            .iter()
            .filter_map(|c| {
                sense(
                    &profile,
                    self.position,
                    self.yaw_rad,
                    c.position,
                    c.moving,
                    ctx.world,
                )
                .map(|s| (*c, s))
            })
            .collect();
        // Once engaged, keeping track of the target needs no roll.
        if self.awareness.alert == AlertState::Hostile
            && let Some((contact, _)) = sensed
                .iter()
                .find(|(c, _)| Some(c.uid) == self.awareness.target)
        {
            self.awareness.remember(contact.uid, contact.position);
            return;
        }
        sensed.sort_by(|a, b| {
            let distance = |c: &Contact| self.position.distance(c.position);
            distance(&a.0).total_cmp(&distance(&b.0))
        });
        let noticed = sensed.iter().find(|(contact, _)| {
            SkillResolver::perception_beats_stealth(
                ctx.rng.random_range(1..=20),
                profile.perception_modifier,
                ctx.rng.random_range(1..=20),
                contact.stealth_modifier,
            )
        });
        if let Some((contact, kind)) = noticed {
            let can_engage = self.spawn.kind == ActorKind::Monster;
            self.awareness
                .notice(can_engage, contact.uid, contact.position, *kind);
        }
    }

    /// Closes on the last known position and holds at reach.
    fn approach(&mut self, ctx: &AiContext<'_>, speed: f32) {
        let goal = self.awareness.last_known;
        self.gait_mps = speed;
        if self.position.distance_xz(goal) <= MELEE_REACH_M {
            self.route = None;
            self.face(goal);
            return;
        }
        let goal = ctx.world.project_to_nav(goal).unwrap_or(goal);
        match &mut self.route {
            Some(route) => {
                if !route.retarget(ctx.world, self.position, goal) {
                    self.route = None;
                }
            }
            None => self.route = Route::plan(ctx.world, self.position, goal),
        }
    }

    fn walk(&mut self, world: &dyn MovementWorld, dt: f32) {
        let Some(route) = &mut self.route else {
            return;
        };
        let status = route.follow(
            world,
            self.uid,
            &mut self.position,
            &mut self.yaw_rad,
            self.gait_mps,
            dt,
        );
        let reached = match status {
            RouteStatus::Moving => return,
            RouteStatus::Arrived => true,
            RouteStatus::Stuck if route.recover(world, self.position) => return,
            RouteStatus::Stuck => false,
        };
        self.route = None;
        self.finish_walk(reached);
    }

    /// Reached, or gave up on, the current destination.
    fn finish_walk(&mut self, reached: bool) {
        if self.awareness.alert != AlertState::Unaware {
            return;
        }
        match &self.spawn.profile.behavior {
            AiBehavior::Wander { pause_seconds, .. } => self.pause_secs = *pause_seconds,
            AiBehavior::Patrol {
                waypoint_ids,
                route_mode,
                pause_seconds,
            } => {
                let len = if waypoint_ids.is_empty() {
                    self.spawn.route.len()
                } else {
                    waypoint_ids.len()
                };
                self.pause_secs = *pause_seconds;
                self.patrol.advance(len, *route_mode);
            }
            // Posts are held without a rest, so a new schedule entry applies
            // at once; only a failed walk waits before retrying.
            AiBehavior::Idle | AiBehavior::Schedule { .. } => {
                self.pause_secs = if reached { 0.0 } else { RETRY_PAUSE_SECS };
            }
        }
    }

    fn ambient_behavior(&mut self, ctx: &mut AiContext<'_>, dt: f32) {
        self.gait_mps = ctx.walk_speed;
        if self.route.is_some() {
            return;
        }
        // Standing at the post is not "resting", so check it before the pause.
        let post = match &self.spawn.profile.behavior {
            AiBehavior::Idle => Some((self.spawn.position, self.spawn.yaw_rad, None)),
            AiBehavior::Schedule { entries } => {
                schedule_entry(entries, ctx.time_of_day).and_then(|entry| {
                    let marker = ctx.waypoints.get(&entry.waypoint_id)?;
                    Some((marker.position, marker.yaw_rad, Some(entry.animation)))
                })
            }
            _ => None,
        };
        if let Some((position, yaw, animation)) = post {
            let target = ctx.world.project_to_nav(position).unwrap_or(position);
            if self.position.distance_xz(target) <= ANCHOR_RADIUS_M {
                self.yaw_rad = yaw;
                self.ambient = animation;
                return;
            }
        }
        if self.pause_secs > 0.0 {
            self.pause_secs -= dt;
            return;
        }
        let destination = match &self.spawn.profile.behavior {
            AiBehavior::Idle | AiBehavior::Schedule { .. } => {
                post.map(|(position, ..)| ctx.world.project_to_nav(position).unwrap_or(position))
            }
            AiBehavior::Wander {
                home_pos,
                radius_m,
                pause_seconds,
            } => {
                let point = wander_destination(
                    ctx.world,
                    ctx.rng,
                    self.position,
                    home_pos.unwrap_or(self.spawn.position),
                    *radius_m,
                );
                if point.is_none() {
                    self.pause_secs = pause_seconds.max(RETRY_PAUSE_SECS);
                }
                point
            }
            AiBehavior::Patrol {
                waypoint_ids,
                route_mode,
                ..
            } => {
                let ids = if waypoint_ids.is_empty() {
                    &self.spawn.route
                } else {
                    waypoint_ids
                };
                if self.patrol.finished {
                    None
                } else {
                    let marker = ids
                        .get(self.patrol.index)
                        .and_then(|id| ctx.waypoints.get(id));
                    if marker.is_none() {
                        self.patrol.advance(ids.len(), *route_mode);
                    }
                    marker.map(|m| ctx.world.project_to_nav(m.position).unwrap_or(m.position))
                }
            }
        };
        if let Some(destination) = destination {
            self.route = Route::plan(ctx.world, self.position, destination);
            if self.route.is_none() {
                self.finish_walk(false);
            }
        }
    }
}
