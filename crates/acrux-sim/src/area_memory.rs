// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What an area remembers once the party has left it: who was defeated there
//! and how its doors were left.
//!
//! Entity uids do not survive an area change or a save, so the host names each
//! authored actor and door with a stable key.

use crate::simulation::rejected;
use crate::{DoorState, Simulation};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::snapshot::{SavedBody, SavedDoor};
use std::collections::{BTreeMap, BTreeSet};

/// Remembered area state owned by the [`Simulation`].
#[derive(Debug, Default)]
pub(crate) struct AreaMemory {
    defeated: BTreeSet<String>,
    doors: BTreeMap<String, SavedDoor>,
    /// Items lying in the current area, with their keys.
    ground_items: BTreeMap<EntityUid, (String, Vec<ContentId>)>,
    /// Keys of the actors and doors in the current area.
    actor_keys: BTreeMap<EntityUid, String>,
    door_keys: BTreeMap<EntityUid, String>,
    /// Bodies left in areas, by actor key.
    bodies: BTreeMap<String, SavedBody>,
    /// Keys of the bodies in the current area.
    body_keys: BTreeMap<EntityUid, String>,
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

    /// Names an item lying in the area, so that picking it up grants `items`
    /// and is remembered. [`Self::is_defeated`] is `true` for `key` once taken.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// sim.register_ground_item(EntityUid::new(), "meadow/helm", Vec::new());
    /// assert!(!sim.is_defeated("meadow/helm"));
    /// ```
    pub fn register_ground_item(
        &mut self,
        uid: EntityUid,
        key: impl Into<String>,
        items: Vec<ContentId>,
    ) {
        self.memory.ground_items.insert(uid, (key.into(), items));
    }

    /// Moves a ground item into the party packs, all of it or none of it.
    pub(crate) fn pick_up(&mut self, uid: EntityUid, events: &mut Vec<GameEvent>) {
        let Some((key, items)) = self.memory.ground_items.get(&uid).cloned() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let before = self.party.clone();
        let mut given = Vec::new();
        for item in &items {
            if let Err(reason) = self.give_items(item, 1, &mut given) {
                self.party = before;
                events.push(rejected(&reason));
                return;
            }
        }
        events.append(&mut given);
        self.memory.ground_items.remove(&uid);
        self.memory.defeated.insert(key);
        self.interactables.remove(&uid);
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

    /// Remembers that the body `uid` belongs to the named area actor, if it
    /// has a key, so it is still there on a later visit and in saves.
    pub(crate) fn note_body(&mut self, uid: EntityUid) {
        if let Some(key) = self.memory.actor_keys.get(&uid).cloned() {
            self.memory.body_keys.insert(uid, key);
        }
    }

    /// Bodies remembered from other areas, with those in the current area as
    /// they stand now.
    pub(crate) fn saved_bodies(&self) -> BTreeMap<String, SavedBody> {
        let mut bodies = self.memory.bodies.clone();
        for (uid, key) in &self.memory.body_keys {
            let (Some(body), Some(purse)) = (self.interactables.get(uid), self.bodies.get(uid))
            else {
                continue;
            };
            bodies.insert(
                key.clone(),
                SavedBody {
                    name: body.name.clone(),
                    position: body.position,
                    gold: purse.gold,
                    gems: purse.gems,
                    items: self
                        .economy
                        .containers
                        .get(uid)
                        .cloned()
                        .unwrap_or_default(),
                },
            );
        }
        bodies
    }

    /// Puts back the body of the area actor named `key`, if one was left
    /// there, with what it still carries. Returns its identifier and state.
    /// The host shows it lying down instead of placing the actor.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).register_area_body("crypt/ghoul", 2.0).is_none());
    /// ```
    pub fn register_area_body(
        &mut self,
        key: &str,
        radius_m: f32,
    ) -> Option<(EntityUid, SavedBody)> {
        let saved = self.memory.bodies.get(key)?.clone();
        let uid = self.register_interactable(crate::SimInteractable {
            name: saved.name.clone(),
            kind: acrux_domain::interaction::InteractableKind::Body,
            position: saved.position,
            radius_m,
        });
        self.economy.containers.insert(uid, saved.items.clone());
        self.bodies.insert(
            uid,
            crate::simulation::BodyPurse {
                gold: saved.gold,
                gems: saved.gems,
            },
        );
        self.memory.body_keys.insert(uid, key.to_string());
        Some((uid, saved))
    }

    /// Records the current area's doors and forgets its live ids.
    pub(crate) fn leave_area_memory(&mut self) {
        self.memory.doors = self.saved_doors();
        self.memory.actor_keys.clear();
        self.memory.door_keys.clear();
        self.memory.ground_items.clear();
        self.memory.bodies = self.saved_bodies();
        self.memory.body_keys.clear();
    }

    /// Replaces what is remembered with a save. The live ids are dropped, so
    /// nothing from before the load is written over it.
    pub(crate) fn restore_area_memory(
        &mut self,
        defeated: BTreeSet<String>,
        doors: BTreeMap<String, SavedDoor>,
        bodies: BTreeMap<String, SavedBody>,
    ) {
        self.memory = AreaMemory {
            defeated,
            doors,
            bodies,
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
    fn test_pick_up_ground_item_takes_all_or_nothing() -> Result<(), Box<dyn std::error::Error>> {
        let data =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let party =
            acrux_domain::party::PartyDefinition::load_from_file(&data.join("characters.ron"))?;
        for (item, taken) in [("steel_helm", true), ("no_such_item", false)] {
            let mut sim = Simulation::new(1);
            sim.set_rules(acrux_domain::rules::RulesContent::load_from_dir(&data)?);
            sim.spawn_party(&party, WorldPos::ZERO, 0.0, &crate::FlatGround)?;
            let uid = sim.register_interactable(SimInteractable {
                name: "Dented Helm".to_string(),
                kind: InteractableKind::GroundItem,
                position: WorldPos::ZERO,
                radius_m: 2.0,
            });
            sim.register_ground_item(uid, "meadow/helm", vec![ContentId::new(item)?]);
            sim.step(acrux_protocol::GameCommand::Interact { target_uid: uid });
            assert_eq!(sim.is_defeated("meadow/helm"), taken, "{item}");
            assert_eq!(sim.interactable(uid).is_none(), taken, "{item}");
        }
        Ok(())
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
