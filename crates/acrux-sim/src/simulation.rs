// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party movement, lead switching, approach-to-interact, and the game clock.

use crate::movement::{FlatGround, MovementWorld, slot_position, walk, yaw_toward};
use acrux_domain::config::ControlsConfig;
use acrux_domain::interaction::{InteractableKind, is_within_interaction_range};
use acrux_domain::party::{Party, PartyDefinition, PartyError};
use acrux_domain::types::{EntityUid, GameTime, WorldPos};
use acrux_protocol::{GameCommand, GameEvent};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::collections::BTreeMap;

/// Longest time slice a single [`GameCommand::Advance`] may simulate.
pub const MAX_ADVANCE_SECS: f32 = 0.25;
/// Seconds without progress after which an order is abandoned.
pub const STUCK_TIMEOUT_SECS: f32 = 2.0;
/// Companions start following once farther than this from their slot.
pub const COMPANION_FOLLOW_DISTANCE_M: f32 = 1.2;

const GAME_MINUTES_PER_SECOND: f32 = 1.0;
const ARRIVAL_EPSILON_M: f32 = 0.1;

/// An interactable registered with the simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct SimInteractable {
    /// Display name.
    pub name: String,
    /// Category.
    pub kind: InteractableKind,
    /// Position of the object's base.
    pub position: WorldPos,
    /// Range at which it can be used.
    pub radius_m: f32,
}

#[derive(Debug, Clone, Copy)]
struct MoveOrder {
    x: f32,
    z: f32,
    stuck_secs: f32,
    best_distance: f32,
}

impl MoveOrder {
    fn new(x: f32, z: f32) -> Self {
        Self {
            x,
            z,
            stuck_secs: 0.0,
            best_distance: f32::INFINITY,
        }
    }
}

/// Deterministic authoritative simulation host.
#[derive(Debug)]
pub struct Simulation {
    /// Current in-game clock.
    pub time: GameTime,
    #[allow(dead_code)] // Seeded now so save/replay stays stable once rules consume it.
    rng: ChaCha8Rng,
    controls: ControlsConfig,
    party: Option<Party>,
    interactables: BTreeMap<EntityUid, SimInteractable>,
    orders: BTreeMap<EntityUid, MoveOrder>,
    steer: [f32; 2],
    steer_run: bool,
    pending: Option<EntityUid>,
    clock_fraction: f32,
}

impl Simulation {
    /// Creates a new simulation instance seeded with the provided 64-bit seed.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(42);
    /// assert_eq!(sim.time.day, 1);
    /// assert!(sim.party().is_none());
    /// ```
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            time: GameTime::default(),
            rng: ChaCha8Rng::seed_from_u64(seed),
            controls: ControlsConfig::default(),
            party: None,
            interactables: BTreeMap::new(),
            orders: BTreeMap::new(),
            steer: [0.0; 2],
            steer_run: false,
            pending: None,
            clock_fraction: 0.0,
        }
    }

    /// Applies movement speeds from `config.ron`.
    ///
    /// The configured interaction radius is not read here: each
    /// [`SimInteractable::radius_m`] is set when it is registered.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::config::ControlsConfig;
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::{FlatGround, Simulation};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// let mut sim = Simulation::new(1);
    /// sim.set_controls(ControlsConfig { run_speed_mps: 8.0, ..ControlsConfig::default() });
    /// sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround).expect("valid party");
    /// sim.step(GameCommand::MovePartyTo { target: WorldPos::from_xyz(0.0, 0.0, 50.0) });
    /// sim.step(GameCommand::Advance { delta_secs: 0.25 });
    /// let z = sim.party().expect("spawned").lead().position.z();
    /// assert!((z - 2.0).abs() < 1e-3);
    /// ```
    pub fn set_controls(&mut self, controls: ControlsConfig) {
        self.controls = controls;
    }

    /// The spawned party, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{FlatGround, Simulation};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// let mut sim = Simulation::new(1);
    /// assert!(sim.party().is_none());
    /// sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround).expect("valid party");
    /// assert_eq!(sim.party().map(|p| p.members().len()), Some(1));
    /// ```
    #[must_use]
    pub fn party(&self) -> Option<&Party> {
        self.party.as_ref()
    }

    /// A registered interactable.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::InteractableKind;
    /// # use acrux_domain::types::{EntityUid, WorldPos};
    /// # use acrux_sim::{SimInteractable, Simulation};
    /// let mut sim = Simulation::new(1);
    /// let uid = sim.register_interactable(SimInteractable {
    ///     name: "Chest".to_string(),
    ///     kind: InteractableKind::Container,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 2.0,
    /// });
    /// assert_eq!(sim.interactable(uid).map(|i| i.name.as_str()), Some("Chest"));
    /// assert!(sim.interactable(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn interactable(&self, uid: EntityUid) -> Option<&SimInteractable> {
        self.interactables.get(&uid)
    }

    /// Target of the queued approach-then-interact order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::InteractableKind;
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::{FlatGround, SimInteractable, Simulation};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// # let mut sim = Simulation::new(1);
    /// # sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround).expect("valid party");
    /// let far_door = sim.register_interactable(SimInteractable {
    ///     name: "Door".to_string(),
    ///     kind: InteractableKind::Door,
    ///     position: WorldPos::from_xyz(0.0, 0.0, 10.0),
    ///     radius_m: 2.0,
    /// });
    /// sim.step(GameCommand::Interact { target_uid: far_door });
    /// assert_eq!(sim.pending_interaction(), Some(far_door));
    /// sim.step(GameCommand::CancelOrders);
    /// assert_eq!(sim.pending_interaction(), None);
    /// ```
    #[must_use]
    pub const fn pending_interaction(&self) -> Option<EntityUid> {
        self.pending
    }

    /// Returns `true` while `uid` is walking.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::{FlatGround, Simulation};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// # let mut sim = Simulation::new(1);
    /// let party = sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround);
    /// let lead = party.expect("valid party").lead_member_uid();
    /// assert!(!sim.is_moving(lead));
    /// sim.step(GameCommand::MovePartyTo { target: WorldPos::from_xyz(0.0, 0.0, 9.0) });
    /// assert!(sim.is_moving(lead));
    /// ```
    #[must_use]
    pub fn is_moving(&self, uid: EntityUid) -> bool {
        self.orders.contains_key(&uid)
            || (self.steer != [0.0; 2]
                && self
                    .party
                    .as_ref()
                    .is_some_and(|p| p.lead_member_uid() == uid))
    }

    /// Gait of any current movement: `false` only while the lead is steered at
    /// walking speed. Check [`Simulation::is_moving`] to see whether a member
    /// is moving at all.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::Simulation;
    /// let mut sim = Simulation::new(1);
    /// sim.step(GameCommand::SteerLead { direction: [0.0, 1.0], run: false });
    /// assert!(!sim.is_running());
    /// sim.step(GameCommand::SteerLead { direction: [0.0, 1.0], run: true });
    /// assert!(sim.is_running());
    /// ```
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.steer == [0.0; 2] || self.steer_run
    }

    /// Spawns the party around `spawn`, replacing any previous party.
    ///
    /// Gold and hit points carry over from the previous party when present.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError`] if the definition is invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{FlatGround, Simulation};
    /// # let mut def: PartyDefinition = ron::from_str(r#"(starting_gold: 5, members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut sim = Simulation::new(1);
    /// let party = sim
    ///     .spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
    ///     .expect("valid party");
    /// assert_eq!(party.lead().position, WorldPos::ZERO);
    /// assert_ne!(party.members()[1].position, WorldPos::ZERO);
    ///
    /// // Respawning keeps the party's gold rather than the definition's.
    /// def.starting_gold = 99;
    /// let party = sim
    ///     .spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
    ///     .expect("valid party");
    /// assert_eq!(party.gold, 5);
    /// ```
    pub fn spawn_party(
        &mut self,
        definition: &PartyDefinition,
        spawn: WorldPos,
        yaw_rad: f32,
        world: &dyn MovementWorld,
    ) -> Result<&Party, PartyError> {
        let mut party = Party::spawn(definition, spawn, yaw_rad)?;
        for (index, member) in party.members_mut().iter_mut().enumerate().skip(1) {
            let (x, z) = slot_position(spawn, yaw_rad, index - 1);
            // Fall back to the spawn point when the slot is inside a wall.
            member.position = world.resolve_step(spawn, x, z).unwrap_or(spawn);
        }
        if let Some(previous) = &self.party {
            party.gold = previous.gold;
            let hit_points: BTreeMap<_, _> = previous
                .members()
                .iter()
                .map(|m| (m.id.clone(), m.hp))
                .collect();
            for member in party.members_mut() {
                if let Some(hp) = hit_points.get(&member.id) {
                    member.hp = (*hp).min(member.max_hp);
                }
            }
        }
        self.orders.clear();
        self.steer = [0.0; 2];
        self.pending = None;
        Ok(&*self.party.insert(party))
    }

    /// Registers an interactable and returns its runtime identifier.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::InteractableKind;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{SimInteractable, Simulation};
    /// let mut sim = Simulation::new(1);
    /// let coin = SimInteractable {
    ///     name: "Coin".to_string(),
    ///     kind: InteractableKind::GroundItem,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 1.0,
    /// };
    /// let first = sim.register_interactable(coin.clone());
    /// let second = sim.register_interactable(coin.clone());
    /// assert_ne!(first, second);
    /// assert_eq!(sim.interactable(second), Some(&coin));
    /// ```
    pub fn register_interactable(&mut self, interactable: SimInteractable) -> EntityUid {
        let uid = EntityUid::new();
        self.interactables.insert(uid, interactable);
        uid
    }

    /// Removes all interactables and queued orders ahead of an area change.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::InteractableKind;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{SimInteractable, Simulation};
    /// let mut sim = Simulation::new(1);
    /// let uid = sim.register_interactable(SimInteractable {
    ///     name: "Door".to_string(),
    ///     kind: InteractableKind::Door,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 2.0,
    /// });
    /// sim.clear_area();
    /// assert!(sim.interactable(uid).is_none());
    /// ```
    pub fn clear_area(&mut self) {
        self.interactables.clear();
        self.orders.clear();
        self.steer = [0.0; 2];
        self.pending = None;
    }

    /// Processes a command on open flat ground.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_protocol::{GameCommand, GameEvent};
    /// # use acrux_sim::Simulation;
    /// let mut sim = Simulation::new(1);
    /// // Without a party there is no lead to change.
    /// let events = sim.step(GameCommand::CycleLead);
    /// assert!(matches!(events.as_slice(), [GameEvent::CommandRejected { .. }]));
    /// ```
    pub fn step(&mut self, command: GameCommand) -> Vec<GameEvent> {
        self.step_with_world(command, &FlatGround)
    }

    /// Processes a command, resolving movement against `world`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::PartyDefinition;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_protocol::GameCommand;
    /// # use acrux_sim::{MovementWorld, Simulation};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// struct Wall;
    /// impl MovementWorld for Wall {
    ///     fn resolve_step(&self, from: WorldPos, x: f32, z: f32) -> Option<WorldPos> {
    ///         (z <= 0.5).then(|| WorldPos::from_xyz(x, from.y(), z))
    ///     }
    /// }
    ///
    /// let mut sim = Simulation::new(1);
    /// sim.spawn_party(&def, WorldPos::ZERO, 0.0, &Wall).expect("valid party");
    /// sim.step_with_world(GameCommand::SteerLead { direction: [0.0, 1.0], run: true }, &Wall);
    /// sim.step_with_world(GameCommand::Advance { delta_secs: 0.25 }, &Wall);
    /// let z = sim.party().expect("spawned").lead().position.z();
    /// assert!(z > 0.0 && z <= 0.5);
    /// ```
    pub fn step_with_world(
        &mut self,
        command: GameCommand,
        world: &dyn MovementWorld,
    ) -> Vec<GameEvent> {
        let mut events = Vec::new();
        match command {
            GameCommand::LoadArea { area_id } => events.push(GameEvent::AreaLoaded { area_id }),
            GameCommand::MoveEntity { entity_uid, target } => {
                self.orders.remove(&entity_uid);
                if let Some(party) = &mut self.party
                    && let Some(member) =
                        party.members_mut().iter_mut().find(|m| m.uid == entity_uid)
                {
                    member.position = target;
                }
                events.push(GameEvent::EntityMoved {
                    entity_uid,
                    position: target,
                });
            }
            GameCommand::SetLeadMember { entity_uid } => {
                self.change_lead(|p| p.set_lead(entity_uid), &mut events);
            }
            GameCommand::SelectLeadSlot { slot } => {
                self.change_lead(|p| p.set_lead_slot(usize::from(slot)), &mut events);
            }
            GameCommand::CycleLead => self.change_lead(
                |p| {
                    let before = p.lead_member_uid();
                    Ok(p.cycle_lead() != before)
                },
                &mut events,
            ),
            GameCommand::MovePartyTo { target } => self.order_party(target, &mut events),
            GameCommand::SteerLead { direction, run } => {
                let length = direction[0].hypot(direction[1]);
                self.steer = if length.is_finite() && length > 1e-4 {
                    [direction[0] / length, direction[1] / length]
                } else {
                    [0.0; 2]
                };
                self.steer_run = run;
                if self.steer != [0.0; 2]
                    && let Some(lead) = self.party.as_ref().map(Party::lead_member_uid)
                {
                    self.orders.remove(&lead);
                    self.cancel_pending(&mut events);
                }
            }
            GameCommand::Interact { target_uid } => self.interact(target_uid, &mut events),
            GameCommand::SetFormation { .. }
            | GameCommand::SetFollowMode { .. }
            | GameCommand::SetMemberHold { .. } => events.push(rejected("not implemented")),
            GameCommand::CancelOrders => {
                self.orders.clear();
                self.steer = [0.0; 2];
                self.cancel_pending(&mut events);
            }
            GameCommand::Advance { delta_secs } => self.advance(delta_secs, world, &mut events),
        }
        events
    }

    fn change_lead(
        &mut self,
        change: impl FnOnce(&mut Party) -> Result<bool, PartyError>,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(party) = &mut self.party else {
            events.push(rejected("there is no party"));
            return;
        };
        let previous = party.lead_member_uid();
        match change(party) {
            Ok(true) => {
                let lead = party.lead_member_uid();
                self.orders.remove(&previous);
                self.orders.remove(&lead);
                self.steer = [0.0; 2];
                self.cancel_pending(events);
                events.push(GameEvent::LeadChanged { entity_uid: lead });
            }
            Ok(false) => {}
            Err(err) => events.push(rejected(&err.to_string())),
        }
    }

    fn cancel_pending(&mut self, events: &mut Vec<GameEvent>) {
        if let Some(target_uid) = self.pending.take() {
            events.push(GameEvent::InteractionCancelled { target_uid });
        }
    }

    fn order_party(&mut self, target: WorldPos, events: &mut Vec<GameEvent>) {
        if !target.to_array().iter().all(|v| v.is_finite()) {
            events.push(rejected("destination is not finite"));
            return;
        }
        self.cancel_pending(events);
        let Some(party) = &self.party else {
            events.push(rejected("there is no party"));
            return;
        };
        self.steer = [0.0; 2];
        let heading = yaw_toward(party.lead().position, target).unwrap_or(party.lead().yaw_rad);
        let lead_uid = party.lead_member_uid();
        self.orders.clear();
        self.orders
            .insert(lead_uid, MoveOrder::new(target.x(), target.z()));
        for (slot, member) in party
            .members()
            .iter()
            .filter(|m| m.uid != lead_uid)
            .enumerate()
        {
            let (x, z) = slot_position(target, heading, slot);
            self.orders.insert(member.uid, MoveOrder::new(x, z));
        }
        events.push(GameEvent::MoveOrdered { target });
    }

    fn interact(&mut self, target_uid: EntityUid, events: &mut Vec<GameEvent>) {
        let Some(target) = self.interactables.get(&target_uid) else {
            events.push(rejected("nothing to interact with"));
            return;
        };
        let (position, radius) = (target.position, target.radius_m);
        let Some(party) = &self.party else {
            events.push(rejected("there is no party"));
            return;
        };
        let lead = party.lead();
        let (actor_uid, actor_pos) = (lead.uid, lead.position);
        self.steer = [0.0; 2];
        if self.pending != Some(target_uid) {
            self.cancel_pending(events);
        }
        if is_within_interaction_range(actor_pos, position, radius) {
            self.complete_interaction(target_uid, events);
        } else {
            self.pending = Some(target_uid);
            self.orders
                .insert(actor_uid, MoveOrder::new(position.x(), position.z()));
            events.push(GameEvent::InteractionQueued {
                actor_uid,
                target_uid,
            });
        }
    }

    fn complete_interaction(&mut self, target_uid: EntityUid, events: &mut Vec<GameEvent>) {
        self.pending = None;
        let Some(target) = self.interactables.get(&target_uid).cloned() else {
            return;
        };
        let Some(party) = &mut self.party else {
            return;
        };
        let slot = party.lead_slot();
        let lead = &mut party.members_mut()[slot];
        if let Some(yaw) = yaw_toward(lead.position, target.position) {
            lead.yaw_rad = yaw;
        }
        let actor_uid = lead.uid;
        self.orders.remove(&actor_uid);
        events.push(GameEvent::Interacted {
            actor_uid,
            target_uid,
            kind: target.kind,
            name: target.name,
        });
    }

    fn advance(&mut self, delta_secs: f32, world: &dyn MovementWorld, events: &mut Vec<GameEvent>) {
        if !delta_secs.is_finite() || delta_secs <= 0.0 {
            return;
        }
        let dt = delta_secs.min(MAX_ADVANCE_SECS);
        self.clock_fraction += dt * GAME_MINUTES_PER_SECOND;
        if self.clock_fraction >= 1.0 {
            let whole = self.clock_fraction.floor();
            self.time.advance_minutes(whole as u32);
            self.clock_fraction -= whole;
        }

        let Some(party) = &mut self.party else {
            return;
        };
        let lead_slot = party.lead_slot();
        let lead_uid = party.lead_member_uid();
        let run_speed = self.controls.run_speed_mps;
        let walk_speed = self.controls.walk_speed_mps;

        if self.steer != [0.0; 2] {
            let speed = if self.steer_run {
                run_speed
            } else {
                walk_speed
            };
            let lead = &mut party.members_mut()[lead_slot];
            let distance = speed * dt;
            let goal_x = lead.position.x() + self.steer[0] * distance;
            let goal_z = lead.position.z() + self.steer[1] * distance;
            lead.yaw_rad = self.steer[0].atan2(self.steer[1]);
            if let Some(next) = walk(world, lead.position, goal_x, goal_z, distance) {
                lead.position = next;
                events.push(GameEvent::EntityMoved {
                    entity_uid: lead.uid,
                    position: next,
                });
            }
        }

        // Idle companions trail the lead until NavMesh formations arrive in Phase 3.
        let leader = party.lead().clone();
        let lead_is_active = self.steer != [0.0; 2] || self.orders.contains_key(&leader.uid);
        if lead_is_active {
            for (slot, member) in party
                .members()
                .iter()
                .filter(|m| m.uid != lead_uid)
                .enumerate()
            {
                let (x, z) = slot_position(leader.position, leader.yaw_rad, slot);
                let goal = WorldPos::from_xyz(x, member.position.y(), z);
                let follows = self.steer != [0.0; 2] || self.pending.is_some();
                if follows && member.position.distance_xz(goal) > COMPANION_FOLLOW_DISTANCE_M {
                    self.orders
                        .entry(member.uid)
                        .and_modify(|order| {
                            order.x = x;
                            order.z = z;
                        })
                        .or_insert_with(|| MoveOrder::new(x, z));
                }
            }
        }

        // Companions keep the lead's gait, matching the animation they play.
        let order_speed = if self.steer == [0.0; 2] || self.steer_run {
            run_speed
        } else {
            walk_speed
        };
        let mut finished = Vec::new();
        for member in party.members_mut() {
            let Some(order) = self.orders.get_mut(&member.uid) else {
                continue;
            };
            let goal = WorldPos::from_xyz(order.x, member.position.y(), order.z);
            let remaining = member.position.distance_xz(goal);
            if remaining <= ARRIVAL_EPSILON_M {
                finished.push(member.uid);
                continue;
            }
            if let Some(yaw) = yaw_toward(member.position, goal) {
                member.yaw_rad = yaw;
            }
            if let Some(next) = walk(world, member.position, order.x, order.z, order_speed * dt) {
                member.position = next;
                events.push(GameEvent::EntityMoved {
                    entity_uid: member.uid,
                    position: next,
                });
            }
            let after = member.position.distance_xz(goal);
            if after < order.best_distance - 0.05 {
                order.best_distance = after;
                order.stuck_secs = 0.0;
            } else {
                order.stuck_secs += dt;
            }
            if after <= ARRIVAL_EPSILON_M {
                finished.push(member.uid);
            } else if order.stuck_secs >= STUCK_TIMEOUT_SECS {
                finished.push(member.uid);
                events.push(GameEvent::MovementBlocked {
                    entity_uid: member.uid,
                });
            }
        }
        for uid in &finished {
            self.orders.remove(uid);
        }

        if let Some(target_uid) = self.pending {
            let in_range = self.interactables.get(&target_uid).is_some_and(|target| {
                is_within_interaction_range(party.lead().position, target.position, target.radius_m)
            });
            if in_range {
                self.complete_interaction(target_uid, events);
            } else if !self.orders.contains_key(&lead_uid) {
                self.cancel_pending(events);
            }
        }
    }
}

fn rejected(reason: &str) -> GameEvent {
    GameEvent::CommandRejected {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;
