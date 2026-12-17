// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Interactables, doors, and approach-then-interact orders.

use crate::Simulation;
use crate::movement::{MovementWorld, yaw_toward};
use crate::route::Route;
use crate::simulation::rejected;
use acrux_domain::interaction::{
    INTERACTION_MAX_HEIGHT_DELTA_M, InteractableKind, is_within_interaction_range,
};
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_protocol::GameEvent;

/// A door will not close on anyone this close to its center.
pub const DOORWAY_CLEARANCE_M: f32 = 0.9;
/// Fraction of the interaction radius at which an approach aims to stop.
const APPROACH_FRACTION: f32 = 0.75;
/// A target that moves this far is approached afresh.
const TARGET_MOVED_M: f32 = 0.5;

/// An interactable registered with the simulation.
///
/// # Examples
///
/// ```
/// use acrux_domain::interaction::InteractableKind;
/// use acrux_domain::types::WorldPos;
/// use acrux_sim::SimInteractable;
///
/// let chest = SimInteractable {
///     name: "Chest".to_string(),
///     kind: InteractableKind::Container,
///     position: WorldPos::ZERO,
///     radius_m: 2.0,
/// };
/// assert_eq!(chest.kind.verb(), "Open");
/// ```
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

/// Whether a door is open and whether it can be opened.
///
/// # Examples
///
/// ```
/// use acrux_sim::DoorState;
///
/// assert_eq!(DoorState::default(), DoorState { open: false, locked: false });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DoorState {
    /// Whether the doorway is passable.
    pub open: bool,
    /// Whether interaction is refused.
    pub locked: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Pending {
    pub(crate) uid: EntityUid,
    target_at: WorldPos,
}

/// Plans a walk to within reach of a target, preferring the near side.
fn approach_route(
    world: &dyn MovementWorld,
    from: WorldPos,
    target: WorldPos,
    radius_m: f32,
) -> Option<Route> {
    let (dx, dz) = (from.x() - target.x(), from.z() - target.z());
    let length = dx.hypot(dz).max(f32::EPSILON);
    let reach = (radius_m * APPROACH_FRACTION).min(length);
    let near = WorldPos::from_xyz(
        target.x() + dx / length * reach,
        target.y(),
        target.z() + dz / length * reach,
    );
    [near, target].into_iter().find_map(|candidate| {
        let goal = world.project_to_nav(candidate).unwrap_or(candidate);
        Route::plan(world, from, goal)
    })
}

impl Simulation {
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

    /// Sets a registered door's state. Returns `false` if `uid` is not a door.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::interaction::InteractableKind;
    /// # use acrux_domain::types::WorldPos;
    /// # use acrux_sim::{DoorState, SimInteractable, Simulation};
    /// let mut sim = Simulation::new(1);
    /// let uid = sim.register_interactable(SimInteractable {
    ///     name: "Gate".to_string(),
    ///     kind: InteractableKind::Door,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 2.0,
    /// });
    /// let locked = DoorState { open: false, locked: true };
    /// assert!(sim.register_door(uid, locked));
    /// assert_eq!(sim.door_state(uid), Some(locked));
    /// ```
    pub fn register_door(&mut self, uid: EntityUid, state: DoorState) -> bool {
        let is_door = self
            .interactables
            .get(&uid)
            .is_some_and(|i| i.kind == InteractableKind::Door);
        if is_door {
            self.doors.insert(uid, state);
        }
        is_door
    }

    /// State of a registered door.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::types::EntityUid;
    /// # use acrux_sim::Simulation;
    /// assert_eq!(Simulation::new(1).door_state(EntityUid::new()), None);
    /// ```
    #[must_use]
    pub fn door_state(&self, uid: EntityUid) -> Option<DoorState> {
        self.doors.get(&uid).copied()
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
        match &self.pending {
            Some(pending) => Some(pending.uid),
            None => None,
        }
    }

    pub(crate) fn cancel_pending(&mut self, events: &mut Vec<GameEvent>) {
        if let Some(pending) = self.pending.take() {
            events.push(GameEvent::InteractionCancelled {
                target_uid: pending.uid,
            });
        }
    }

    pub(crate) fn interact(
        &mut self,
        target_uid: EntityUid,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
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
        if self.pending_interaction() != Some(target_uid) {
            self.cancel_pending(events);
        }
        if is_within_interaction_range(actor_pos, position, radius) {
            self.complete_interaction(target_uid, events);
            return;
        }
        let Some(route) = approach_route(world, actor_pos, position, radius) else {
            self.cancel_pending(events);
            events.push(rejected("there is no way to reach that"));
            return;
        };
        self.orders.insert(actor_uid, route);
        self.pending = Some(Pending {
            uid: target_uid,
            target_at: position,
        });
        events.push(GameEvent::InteractionQueued {
            actor_uid,
            target_uid,
        });
    }

    /// Completes, re-plans, or abandons the queued interaction.
    pub(crate) fn update_pending(
        &mut self,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(pending) = self.pending else {
            return;
        };
        let (Some(party), Some(target)) = (&self.party, self.interactables.get(&pending.uid))
        else {
            self.cancel_pending(events);
            return;
        };
        let (lead_uid, lead_pos) = (party.lead_member_uid(), party.lead().position);
        let (position, radius) = (target.position, target.radius_m);
        if is_within_interaction_range(lead_pos, position, radius) {
            self.complete_interaction(pending.uid, events);
            return;
        }
        let walking = self.orders.contains_key(&lead_uid);
        let moved = position.distance_xz(pending.target_at);
        if moved > TARGET_MOVED_M || (!walking && moved > f32::EPSILON) {
            if let Some(route) = approach_route(world, lead_pos, position, radius) {
                self.orders.insert(lead_uid, route);
                self.pending = Some(Pending {
                    target_at: position,
                    ..pending
                });
                return;
            }
            self.orders.remove(&lead_uid);
        }
        if !self.orders.contains_key(&lead_uid) {
            self.cancel_pending(events);
        }
    }

    fn doorway_occupied(&self, door: WorldPos) -> bool {
        let inside = |p: WorldPos| {
            p.distance_xz(door) < DOORWAY_CLEARANCE_M
                && (p.y() - door.y()).abs() <= INTERACTION_MAX_HEIGHT_DELTA_M
        };
        self.party
            .iter()
            .flat_map(|p| p.members())
            .any(|m| inside(m.position))
            || self.actors.iter().any(|a| inside(a.position))
    }

    fn complete_interaction(&mut self, target_uid: EntityUid, events: &mut Vec<GameEvent>) {
        self.pending = None;
        let Some(target) = self.interactables.get(&target_uid).cloned() else {
            return;
        };
        let door = self.doors.get(&target_uid).copied();
        let closing_on_someone =
            door.is_some_and(|d| d.open && !d.locked) && self.doorway_occupied(target.position);
        let Some(party) = &mut self.party else {
            return;
        };
        let slot = party.lead_slot();
        let lead = &mut party.members_mut()[slot];
        if let Some(yaw) = yaw_toward(lead.position, target.position) {
            lead.yaw_rad = yaw;
        }
        let (actor_uid, lead_pos) = (lead.uid, lead.position);
        self.orders.remove(&actor_uid);

        if door.is_some_and(|d| d.locked) {
            events.push(GameEvent::DoorLocked {
                actor_uid,
                target_uid,
                name: target.name,
            });
            return;
        }
        if closing_on_someone {
            events.push(rejected("someone is standing in the doorway"));
            return;
        }
        // Reaching a living monster is an attack on it.
        if target.kind == InteractableKind::Monster && self.monster_alive(target_uid) {
            self.ordered_attack = Some(target_uid);
        }
        if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == target_uid) {
            actor.hold_for_interaction(lead_pos);
        }
        events.push(GameEvent::Interacted {
            actor_uid,
            target_uid,
            kind: target.kind,
            name: target.name,
        });
        if let Some(state) = self.doors.get_mut(&target_uid) {
            state.open = !state.open;
            events.push(GameEvent::DoorStateChanged {
                target_uid,
                open: state.open,
            });
        }
        if target.kind == InteractableKind::GroundItem {
            self.pick_up(target_uid, events);
        }
        if target.kind == InteractableKind::Body {
            self.take_purse(target_uid, events);
        }
    }
}

impl Simulation {
    /// Hands the party the coin and gems a searched body carried, once.
    fn take_purse(&mut self, uid: EntityUid, events: &mut Vec<GameEvent>) {
        let Some(purse) = self.bodies.get_mut(&uid).map(std::mem::take) else {
            return;
        };
        let Some(party) = self.party.as_mut() else {
            return;
        };
        party.gold = party.gold.saturating_add(u64::from(purse.gold));
        party.gems = party.gems.saturating_add(purse.gems);
        if purse.gold > 0 || purse.gems > 0 {
            events.push(GameEvent::Economy(
                acrux_protocol::economy::EconomyEvent::GoldChanged { gold: party.gold },
            ));
        }
    }
}
