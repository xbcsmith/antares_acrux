// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party orders: destinations, formations, following, and stuck recovery.

use crate::Simulation;
use crate::movement::{MovementWorld, walk, yaw_toward};
use crate::route::{Route, RouteStatus};
use crate::simulation::rejected;
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_nav::formation::{FormationKind, PartyFollowMode, anchor_from_motion, companion_targets};
use acrux_protocol::GameEvent;

/// Companions start following once farther than this from their slot.
pub const COMPANION_FOLLOW_DISTANCE_M: f32 = 1.2;
/// A stuck follower farther than this from the lead is brought back.
pub const CATCH_UP_DISTANCE_M: f32 = 25.0;
/// Pause before a follower that gave up tries again.
const FOLLOW_RETRY_SECS: f32 = 3.0;

/// Formation targets, projected only once navigation data exists.
pub(crate) fn formation_targets(
    world: &dyn MovementWorld,
    formation: FormationKind,
    anchor: WorldPos,
    heading: f32,
    count: usize,
) -> Vec<WorldPos> {
    let ready = world.navigation_ready();
    companion_targets(formation, anchor, heading, count, |p| {
        if ready {
            world.project_to_nav(p)
        } else {
            Some(p)
        }
    })
}

impl Simulation {
    /// Current party formation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::formation::FormationKind;
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::Simulation;
    /// let mut sim = Simulation::new(1);
    /// sim.step(GameCommand::SetFormation { formation: FormationKind::Wedge });
    /// assert_eq!(sim.formation(), FormationKind::Wedge);
    /// ```
    #[must_use]
    pub const fn formation(&self) -> FormationKind {
        self.formation
    }

    /// Current follow mode.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::formation::PartyFollowMode;
    /// # use acrux_sim::Simulation;
    /// assert_eq!(Simulation::new(1).follow_mode(), PartyFollowMode::FollowAll);
    /// ```
    #[must_use]
    pub const fn follow_mode(&self) -> PartyFollowMode {
        self.follow_mode
    }

    /// Whether a member is marked to hold position.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::types::EntityUid;
    /// # use acrux_sim::Simulation;
    /// assert!(!Simulation::new(1).is_held(EntityUid::new()));
    /// ```
    #[must_use]
    pub fn is_held(&self, uid: EntityUid) -> bool {
        self.held.contains(&uid)
    }

    /// Companions that currently follow the lead, in slot order.
    fn followers(&self) -> Vec<EntityUid> {
        let Some(party) = &self.party else {
            return Vec::new();
        };
        let lead = party.lead_member_uid();
        party
            .members()
            .iter()
            .map(|m| m.uid)
            .filter(|uid| *uid != lead && self.follow_mode.follows(self.held.contains(uid)))
            .collect()
    }

    pub(crate) fn party_gait_mps(&self) -> f32 {
        if self.is_running() {
            self.controls.run_speed_mps
        } else {
            self.controls.walk_speed_mps
        }
    }

    pub(crate) fn set_formation(
        &mut self,
        formation: FormationKind,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if formation == self.formation {
            return;
        }
        self.formation = formation;
        events.push(GameEvent::FormationChanged { formation });
        self.regroup(world);
    }

    pub(crate) fn set_follow_mode(
        &mut self,
        mode: PartyFollowMode,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if mode == self.follow_mode {
            return;
        }
        self.follow_mode = mode;
        events.push(GameEvent::FollowModeChanged { mode });
        self.drop_non_followers();
        self.regroup(world);
    }

    pub(crate) fn set_member_hold(
        &mut self,
        entity_uid: EntityUid,
        hold: bool,
        events: &mut Vec<GameEvent>,
    ) {
        if self
            .party
            .as_ref()
            .and_then(|p| p.member(entity_uid))
            .is_none()
        {
            events.push(rejected("that is not a party member"));
            return;
        }
        let changed = if hold {
            self.held.insert(entity_uid)
        } else {
            self.held.remove(&entity_uid)
        };
        if changed {
            events.push(GameEvent::MemberHoldChanged { entity_uid, hold });
            self.drop_non_followers();
        }
    }

    fn drop_non_followers(&mut self) {
        let Some(party) = &self.party else {
            return;
        };
        let lead = party.lead_member_uid();
        let followers = self.followers();
        self.orders
            .retain(|uid, _| *uid == lead || followers.contains(uid));
    }

    /// Sends the followers to their slots around the lead, or around the
    /// lead's destination while the lead is walking to one.
    fn regroup(&mut self, world: &dyn MovementWorld) {
        let followers = self.followers();
        let Some(party) = &self.party else {
            return;
        };
        let lead = party.lead();
        let (anchor, heading) = match self.orders.get(&lead.uid) {
            Some(route) => {
                let goal = route.destination();
                (
                    goal,
                    yaw_toward(lead.position, goal).unwrap_or(lead.yaw_rad),
                )
            }
            None => (lead.position, lead.yaw_rad),
        };
        let targets = formation_targets(world, self.formation, anchor, heading, followers.len());
        for (uid, target) in followers.into_iter().zip(targets) {
            if let Some(member) = party.member(uid)
                && let Some(route) = Route::plan(world, member.position, target)
            {
                self.orders.insert(uid, route);
            }
        }
    }

    pub(crate) fn order_party(
        &mut self,
        target: WorldPos,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if !target.to_array().iter().all(|v| v.is_finite()) {
            events.push(rejected("destination is not finite"));
            return;
        }
        self.cancel_pending(events);
        let followers = self.followers();
        let Some(party) = &self.party else {
            events.push(rejected("there is no party"));
            return;
        };
        self.steer = [0.0; 2];
        let lead = party.lead();
        let (lead_uid, lead_pos) = (lead.uid, lead.position);
        let heading = yaw_toward(lead_pos, target).unwrap_or(lead.yaw_rad);
        let goal = world.project_to_nav(target).unwrap_or(target);
        let Some(route) = Route::plan(world, lead_pos, goal) else {
            events.push(rejected("there is no way to get there"));
            return;
        };
        let slots = formation_targets(world, self.formation, goal, heading, followers.len());
        self.orders.clear();
        self.orders.insert(lead_uid, route);
        events.push(GameEvent::MoveOrdered { target });
        for (uid, slot) in followers.into_iter().zip(slots) {
            let Some(position) = self.member_position(uid) else {
                continue;
            };
            match Route::plan(world, position, slot) {
                Some(route) => {
                    self.orders.insert(uid, route);
                }
                None => events.push(GameEvent::MovementBlocked { entity_uid: uid }),
            }
        }
    }

    fn member_position(&self, uid: EntityUid) -> Option<WorldPos> {
        self.party.as_ref()?.member(uid).map(|m| m.position)
    }

    pub(crate) fn advance_party(
        &mut self,
        dt: f32,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        self.velocities.clear();
        self.follow_cooldowns.retain(|_, secs| {
            *secs -= dt;
            *secs > 0.0
        });
        let Some(party) = &self.party else {
            return;
        };
        let lead_uid = party.lead_member_uid();
        let starts: Vec<(EntityUid, WorldPos)> = party
            .members()
            .iter()
            .map(|m| (m.uid, m.position))
            .collect();

        self.steer_lead(dt, world);
        self.walk_member(lead_uid, dt, world, events);
        self.follow_lead(dt, &starts, world, events);
        for (uid, _) in starts.iter().filter(|(uid, _)| *uid != lead_uid) {
            self.walk_member(*uid, dt, world, events);
        }

        for (uid, start) in starts {
            let Some(position) = self.member_position(uid) else {
                continue;
            };
            let velocity = [
                (position.x() - start.x()) / dt,
                (position.z() - start.z()) / dt,
            ];
            self.velocities.insert(uid, velocity);
            if position != start {
                events.push(GameEvent::EntityMoved {
                    entity_uid: uid,
                    position,
                });
            }
        }
        self.update_pending(world, events);
    }

    fn steer_lead(&mut self, dt: f32, world: &dyn MovementWorld) {
        if self.steer == [0.0; 2] {
            return;
        }
        let distance = self.party_gait_mps() * dt;
        let [dx, dz] = self.steer;
        let Some(party) = &mut self.party else {
            return;
        };
        let slot = party.lead_slot();
        let lead = &mut party.members_mut()[slot];
        let goal_x = lead.position.x() + dx * distance;
        let goal_z = lead.position.z() + dz * distance;
        lead.yaw_rad = dx.atan2(dz);
        if let Some(next) = walk(world, lead.position, goal_x, goal_z, distance) {
            lead.position = next;
        }
    }

    /// Keeps followers in formation while the lead is on the move, and sends
    /// after any follower that has fallen far behind.
    fn follow_lead(
        &mut self,
        dt: f32,
        starts: &[(EntityUid, WorldPos)],
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let followers = self.followers();
        let Some(party) = &self.party else {
            return;
        };
        let lead = party.lead().clone();
        let start = starts
            .iter()
            .find(|(uid, _)| *uid == lead.uid)
            .map_or(lead.position, |(_, p)| *p);
        let velocity = [
            (lead.position.x() - start.x()) / dt,
            (lead.position.z() - start.z()) / dt,
        ];
        let (anchor, heading) = anchor_from_motion(lead.position, lead.yaw_rad, velocity);
        let targets = formation_targets(world, self.formation, anchor, heading, followers.len());
        // During a MovePartyTo each member already has its own destination.
        let leading = self.steer != [0.0; 2] || self.pending.is_some();

        for (uid, target) in followers.into_iter().zip(targets) {
            let Some(position) = self.member_position(uid) else {
                continue;
            };
            let stranded = position.distance_xz(lead.position) > CATCH_UP_DISTANCE_M;
            let routed = self.orders.contains_key(&uid);
            if self.follow_cooldowns.contains_key(&uid) || !(leading || stranded) {
                continue;
            }
            let reachable = match self.orders.get_mut(&uid) {
                Some(route) => route.retarget(world, position, target),
                None if position.distance_xz(target) <= COMPANION_FOLLOW_DISTANCE_M => true,
                None => match Route::plan(world, position, target) {
                    Some(route) => {
                        self.orders.insert(uid, route);
                        true
                    }
                    None => false,
                },
            };
            if !reachable {
                if routed {
                    self.orders.remove(&uid);
                }
                self.give_up(uid, world, events);
            }
        }
    }

    fn walk_member(
        &mut self,
        uid: EntityUid,
        dt: f32,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let speed = self.party_gait_mps();
        let Some(party) = &mut self.party else {
            return;
        };
        let (Some(route), Some(member)) = (
            self.orders.get_mut(&uid),
            party.members_mut().iter_mut().find(|m| m.uid == uid),
        ) else {
            return;
        };
        let status = route.follow(
            world,
            uid,
            &mut member.position,
            &mut member.yaw_rad,
            speed,
            dt,
        );
        let position = member.position;
        match status {
            RouteStatus::Moving => {}
            RouteStatus::Arrived => {
                self.orders.remove(&uid);
            }
            RouteStatus::Stuck => {
                let retried = route.repaths > 0;
                let abandon = (retried && self.may_catch_up(uid))
                    || !self
                        .orders
                        .get_mut(&uid)
                        .is_some_and(|route| route.recover(world, position));
                if abandon {
                    self.orders.remove(&uid);
                    self.give_up(uid, world, events);
                }
            }
        }
    }

    fn may_catch_up(&self, uid: EntityUid) -> bool {
        !self.in_combat()
            && self.followers().contains(&uid)
            && self.party.as_ref().is_some_and(|p| {
                p.member(uid).is_some_and(|m| {
                    m.position.distance_xz(p.lead().position) > CATCH_UP_DISTANCE_M
                })
            })
    }

    /// A member cannot walk any farther: recover a stranded follower, or
    /// report the blockage.
    fn give_up(&mut self, uid: EntityUid, world: &dyn MovementWorld, events: &mut Vec<GameEvent>) {
        if !self.may_catch_up(uid) {
            self.follow_cooldowns.insert(uid, FOLLOW_RETRY_SECS);
            events.push(GameEvent::MovementBlocked { entity_uid: uid });
            return;
        }
        let followers = self.followers();
        let Some(index) = followers.iter().position(|f| *f == uid) else {
            return;
        };
        let formation = self.formation;
        let Some(party) = &mut self.party else {
            return;
        };
        let lead = party.lead().clone();
        let slot = formation_targets(world, formation, lead.position, lead.yaw_rad, index + 1)
            .pop()
            .unwrap_or(lead.position);
        let safe = world
            .resolve_step(lead.position, slot.x(), slot.z())
            .unwrap_or(lead.position);
        if let Some(member) = party.members_mut().iter_mut().find(|m| m.uid == uid) {
            member.position = safe;
            events.push(GameEvent::CompanionCaughtUp {
                entity_uid: uid,
                position: safe,
            });
        }
    }
}
