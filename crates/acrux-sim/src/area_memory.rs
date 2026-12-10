// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What an area remembers once the party has left it: who was defeated there
//! and how its doors were left.
//!
//! Entity uids do not survive an area change or a save, so the host names each
//! authored actor and door with a stable key.

use crate::{DoorState, Simulation};
use acrux_domain::types::EntityUid;
use acrux_protocol::snapshot::SavedDoor;
use std::collections::{BTreeMap, BTreeSet};

/// Remembered area state owned by the [`Simulation`].
#[derive(Debug, Default)]
pub(crate) struct AreaMemory {
    defeated: BTreeSet<String>,
    doors: BTreeMap<String, SavedDoor>,
    /// Keys of the actors and doors in the current area.
    actor_keys: BTreeMap<EntityUid, String>,
    door_keys: BTreeMap<EntityUid, String>,
}

impl Simulation {
    /// Names a registered area actor, so that defeating it is remembered.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// sim.set_actor_key(EntityUid::new(), "crypt/ghoul");
    /// assert!(!sim.is_defeated("crypt/ghoul"));
    /// ```
    pub fn set_actor_key(&mut self, uid: EntityUid, key: impl Into<String>) {
        self.memory.actor_keys.insert(uid, key.into());
    }

    /// Whether the actor named `key` has fallen. The host should not place it
    /// again.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_sim::Simulation;
    /// assert!(!Simulation::new(1).is_defeated("crypt/ghoul"));
    /// ```
    #[must_use]
    pub fn is_defeated(&self, key: &str) -> bool {
        self.memory.defeated.contains(key)
    }

    /// Registers a door placed by an area, in the state it was last left in,
    /// or `authored` on a first visit. Returns the state in effect.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::interaction::InteractableKind;
    /// use acrux_domain::types::WorldPos;
    /// use acrux_sim::{DoorState, SimInteractable, Simulation};
    ///
    /// let mut sim = Simulation::new(1);
    /// let uid = sim.register_interactable(SimInteractable {
    ///     name: "Gate".to_string(),
    ///     kind: InteractableKind::Door,
    ///     position: WorldPos::ZERO,
    ///     radius_m: 2.0,
    /// });
    /// let shut = DoorState::default();
    /// assert_eq!(sim.register_area_door(uid, "crypt/gate", shut), shut);
    /// ```
    pub fn register_area_door(
        &mut self,
        uid: EntityUid,
        key: impl Into<String>,
        authored: DoorState,
    ) -> DoorState {
        let key = key.into();
        let state = self.memory.doors.get(&key).map_or(authored, |d| DoorState {
            open: d.open,
            locked: d.locked,
        });
        if self.register_door(uid, state) {
            self.memory.door_keys.insert(uid, key);
        }
        state
    }

    pub(crate) fn remember_defeat(&mut self, uid: EntityUid) {
        if let Some(key) = self.memory.actor_keys.get(&uid) {
            self.memory.defeated.insert(key.clone());
        }
    }

    /// Remembered doors, with those in the current area as they stand now.
    pub(crate) fn saved_doors(&self) -> BTreeMap<String, SavedDoor> {
        let mut doors = self.memory.doors.clone();
        for (uid, key) in &self.memory.door_keys {
            if let Some(state) = self.doors.get(uid) {
                let saved = SavedDoor {
                    open: state.open,
                    locked: state.locked,
                };
                doors.insert(key.clone(), saved);
            }
        }
        doors
    }

    pub(crate) fn saved_defeated(&self) -> BTreeSet<String> {
        self.memory.defeated.clone()
    }

    /// Records the current area's doors and forgets its live ids.
    pub(crate) fn leave_area_memory(&mut self) {
        self.memory.doors = self.saved_doors();
        self.memory.actor_keys.clear();
        self.memory.door_keys.clear();
    }

    /// Replaces what is remembered with a save. The live ids are dropped, so
    /// nothing from before the load is written over it.
    pub(crate) fn restore_area_memory(
        &mut self,
        defeated: BTreeSet<String>,
        doors: BTreeMap<String, SavedDoor>,
    ) {
        self.memory = AreaMemory {
            defeated,
            doors,
            ..AreaMemory::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimInteractable;
    use acrux_domain::interaction::InteractableKind;
    use acrux_domain::types::WorldPos;

    fn door(sim: &mut Simulation) -> (EntityUid, DoorState) {
        let uid = sim.register_interactable(SimInteractable {
            name: "Gate".to_string(),
            kind: InteractableKind::Door,
            position: WorldPos::ZERO,
            radius_m: 2.0,
        });
        let state = sim.register_area_door(uid, "crypt/gate", DoorState::default());
        (uid, state)
    }

    #[test]
    fn test_door_state_follows_the_save_across_areas_and_loads() {
        let open = DoorState {
            open: true,
            locked: false,
        };
        let mut sim = Simulation::new(1);
        let (uid, _) = door(&mut sim);
        let shut_save = sim.snapshot();
        sim.doors.insert(uid, open);
        sim.clear_area();
        assert_eq!(door(&mut sim).1, open, "left open");

        let open_save = sim.snapshot();
        for (save, expected) in [(shut_save, DoorState::default()), (open_save, open)] {
            assert!(sim.restore(save).is_ok());
            sim.clear_area();
            assert_eq!(door(&mut sim).1, expected);
        }
    }
}
