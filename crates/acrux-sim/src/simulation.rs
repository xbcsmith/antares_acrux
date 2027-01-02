// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The simulation host: command dispatch, party spawning, lead switching, and
//! the game clock.

use crate::actors::{SimTrigger, SimWaypoint};
use crate::ai::Actor;
use crate::interact::{DoorState, Pending, SimInteractable};
use crate::movement::{FlatGround, MovementWorld};
use crate::orders::formation_targets;
use crate::route::Route;
use acrux_domain::automap::AutomapMemory;
use acrux_domain::config::{AutomapConfig, ControlsConfig, KeyMap};
use acrux_domain::formation::{FormationKind, PartyFollowMode};
use acrux_domain::journal::JournalLog;
use acrux_domain::party::{Party, PartyDefinition, PartyError, PartyMemberDef};
use acrux_domain::types::{ContentId, EntityUid, GameTime, WorldPos};
use acrux_protocol::snapshot::Lodger;
use acrux_protocol::{GameCommand, GameEvent};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::collections::{BTreeMap, BTreeSet};

/// Longest time slice a single [`GameCommand::Advance`] may simulate.
pub const MAX_ADVANCE_SECS: f32 = 0.25;

/// Coin and gems a slain monster carried, handed over when the body is first
/// searched. Items wait in the body's container.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BodyPurse {
    pub(crate) gold: u32,
    pub(crate) gems: u32,
}

/// Deterministic authoritative simulation host.
#[derive(Debug)]
pub struct Simulation {
    /// Current in-game clock.
    pub time: GameTime,
    pub(crate) rng: ChaCha8Rng,
    pub(crate) controls: ControlsConfig,
    pub(crate) key_overrides: Option<KeyMap>,
    pub(crate) bodies: BTreeMap<EntityUid, BodyPurse>,
    pub(crate) search_bodies: bool,
    pub(crate) party: Option<Party>,
    pub(crate) interactables: BTreeMap<EntityUid, SimInteractable>,
    pub(crate) doors: BTreeMap<EntityUid, DoorState>,
    pub(crate) actors: Vec<Actor>,
    pub(crate) waypoints: BTreeMap<ContentId, SimWaypoint>,
    pub(crate) triggers: Vec<SimTrigger>,
    pub(crate) occupied_triggers: BTreeSet<(ContentId, EntityUid)>,
    pub(crate) orders: BTreeMap<EntityUid, Route>,
    pub(crate) velocities: BTreeMap<EntityUid, [f32; 2]>,
    pub(crate) follow_cooldowns: BTreeMap<EntityUid, f32>,
    pub(crate) formation: FormationKind,
    pub(crate) follow_mode: PartyFollowMode,
    pub(crate) held: BTreeSet<EntityUid>,
    pub(crate) steer: [f32; 2],
    steer_run: bool,
    pub(crate) pending: Option<Pending>,
    clock_fraction: f32,
    pub(crate) rules: std::sync::Arc<acrux_domain::rules::RulesContent>,
    pub(crate) economy: crate::economy::EconomyState,
    pub(crate) combat: crate::combat::CombatState,
    pub(crate) scripts: crate::scripting::ScriptState,
    pub(crate) dialogue: crate::dialogue::DialogueState,
    pub(crate) stronghold: acrux_domain::stronghold::StrongholdState,
    /// Characters waiting at inns.
    pub(crate) lodgers: Vec<Lodger>,
    /// Campaign recruit list from the party definition.
    pub(crate) recruits: Vec<PartyMemberDef>,
    /// Monsters of the siege being fought.
    pub(crate) siege_attackers: Vec<EntityUid>,
    pub(crate) memory: crate::area_memory::AreaMemory,
    /// Occurrences active quests have not seen yet.
    pub(crate) quest_events: Vec<acrux_domain::quest::QuestEvent>,
    /// Monster the party reached for and is about to fight.
    pub(crate) ordered_attack: Option<EntityUid>,
    /// Persistent journal chronicle, quest tracking, and player notes.
    pub(crate) journal: JournalLog,
    /// Persistent automap fog-of-war memory and player map pins.
    pub(crate) automap: AutomapMemory,
    /// Campaign automap fog-of-war settings.
    pub(crate) automap_config: AutomapConfig,
    /// Display name of the currently loaded area.
    pub(crate) area_name: Option<String>,
    /// Whether the currently loaded area is an indoor dungeon.
    pub(crate) area_is_indoor: bool,
    /// Vertical floor height in meters for indoor dungeon floor classification.
    pub(crate) area_level_height_m: f32,
    /// Solid dungeon wall cells `(floor_level, gx, gz)` for line-of-sight occlusion.
    pub(crate) area_wall_cells: BTreeSet<(i32, i32, i32)>,
    /// Last `(floor_level, [x, z])` where each party member triggered a fog-of-war reveal.
    pub(crate) last_reveal_positions: BTreeMap<EntityUid, (i32, [f32; 2])>,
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
            key_overrides: None,
            bodies: BTreeMap::new(),
            search_bodies: false,
            party: None,
            interactables: BTreeMap::new(),
            doors: BTreeMap::new(),
            actors: Vec::new(),
            waypoints: BTreeMap::new(),
            triggers: Vec::new(),
            occupied_triggers: BTreeSet::new(),
            orders: BTreeMap::new(),
            velocities: BTreeMap::new(),
            follow_cooldowns: BTreeMap::new(),
            formation: FormationKind::default(),
            follow_mode: PartyFollowMode::default(),
            held: BTreeSet::new(),
            steer: [0.0; 2],
            steer_run: false,
            pending: None,
            clock_fraction: 0.0,
            rules: std::sync::Arc::default(),
            economy: crate::economy::EconomyState::default(),
            combat: crate::combat::CombatState::default(),
            scripts: crate::scripting::ScriptState::default(),
            dialogue: crate::dialogue::DialogueState::default(),
            stronghold: Default::default(),
            lodgers: Vec::new(),
            recruits: Vec::new(),
            siege_attackers: Vec::new(),
            memory: Default::default(),
            quest_events: Vec::new(),
            ordered_attack: None,
            journal: JournalLog::default(),
            automap: AutomapMemory::default(),
            automap_config: AutomapConfig::default(),
            area_name: None,
            area_is_indoor: false,
            area_level_height_m: 4.0,
            area_wall_cells: BTreeSet::new(),
            last_reveal_positions: BTreeMap::new(),
        }
    }

    /// Supplies the campaign rules content (classes, items, spells, monsters,
    /// and so on). Call before [`Simulation::spawn_party`] so members get RPG
    /// sheets.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::rules::RulesContent;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// sim.set_rules(RulesContent::default());
    /// assert!(sim.rules().items.is_empty());
    /// ```
    pub fn set_rules(&mut self, rules: acrux_domain::rules::RulesContent) {
        self.rules = std::sync::Arc::new(rules);
        self.found_stronghold();
    }

    /// The campaign rules content.
    #[must_use]
    pub fn rules(&self) -> &acrux_domain::rules::RulesContent {
        &self.rules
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

    /// The player's own key map, if they changed any key. It is saved with the
    /// game; `None` means the campaign's key map applies.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::config::{InputKey, KeyAction, KeyMap};
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// assert!(sim.key_overrides().is_none());
    /// let mut map = KeyMap::default();
    /// map.rebind(KeyAction::Rest, InputKey::J);
    /// sim.set_key_overrides(Some(map.clone()));
    /// let mut other = Simulation::new(2);
    /// other.restore(sim.snapshot()).expect("same version");
    /// assert_eq!(other.key_overrides(), Some(&map));
    /// ```
    #[must_use]
    pub const fn key_overrides(&self) -> Option<&KeyMap> {
        self.key_overrides.as_ref()
    }

    /// Sets or clears the player's own key map.
    pub fn set_key_overrides(&mut self, keys: Option<KeyMap>) {
        self.key_overrides = keys;
    }

    /// Chooses whether a won fight's coin, gems, and items stay on the bodies
    /// to be searched (`true`) or go straight to the party (`false`, the
    /// default).
    pub fn set_search_bodies(&mut self, search: bool) {
        self.search_bodies = search;
    }

    /// Whether `uid` is the body of a slain monster.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_sim::Simulation;
    ///
    /// assert!(!Simulation::new(1).is_body(EntityUid::new()));
    /// ```
    #[must_use]
    pub fn is_body(&self, uid: EntityUid) -> bool {
        self.bodies.contains_key(&uid)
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
            || self
                .actors
                .iter()
                .any(|a| a.uid == uid && a.route.is_some())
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

    /// Places the party around `spawn`.
    ///
    /// The first call builds the party from `definition`. Later calls, such as
    /// on an area change, keep the party as it is (members, sheets, inventory,
    /// gold) and only move it.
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
    /// # let mut def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero", starting_gold: 5),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut sim = Simulation::new(1);
    /// let party = sim
    ///     .spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
    ///     .expect("valid party");
    /// assert_eq!(party.lead().position, WorldPos::ZERO);
    /// assert_ne!(party.members()[1].position, WorldPos::ZERO);
    ///
    /// // Respawning moves the same party; the definition is not read again.
    /// def.members[0].starting_gold = 99;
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
        definition.validate()?;
        self.recruits.clone_from(&definition.recruits);
        // A party already on the road is only moved: everything it has earned
        // goes with it.
        let mut party = match &self.party {
            Some(travelling) => travelling.clone(),
            None => self.muster(definition, spawn, yaw_rad)?,
        };
        let lead = party.lead_member_uid();
        let mut slots = formation_targets(
            world,
            self.formation,
            spawn,
            yaw_rad,
            party.members().len().saturating_sub(1),
        )
        .into_iter();
        for member in party.members_mut() {
            let slot = (member.uid != lead).then(|| slots.next()).flatten();
            member.position = slot
                .and_then(|s| world.resolve_step(spawn, s.x(), s.z()))
                .unwrap_or(spawn);
            member.yaw_rad = yaw_rad;
        }
        self.reset_orders();
        self.party = Some(party);
        let mut ignored = Vec::new();
        self.reveal_around_party(&mut ignored);
        self.party.as_ref().ok_or(PartyError::EmptySlot(0))
    }

    /// Builds a new party from its definition, leaving quartered companions at
    /// the stronghold.
    fn muster(
        &mut self,
        definition: &PartyDefinition,
        spawn: WorldPos,
        yaw_rad: f32,
    ) -> Result<Party, PartyError> {
        let mut travelling = definition.clone();
        travelling
            .members
            .retain(|m| self.stronghold.benched(&m.id).is_none());
        if travelling.members.is_empty() {
            // Someone has to travel: the first member leaves the bench.
            travelling
                .members
                .extend(definition.members.first().cloned());
            if let Some(first) = definition.members.first() {
                self.stronghold.bench.retain(|c| c.id != first.id);
            }
        }
        let mut party = Party::spawn(&travelling, spawn, yaw_rad)?;
        party.attach_sheets(&travelling, &self.rules)?;
        Ok(party)
    }

    /// Removes all area state ahead of an area change: interactables, doors,
    /// actors, markers, orders, holds, and script bindings and tags for
    /// entities and triggers (area bindings registered with
    /// [`Simulation::register_area_scripts`] stay). The player's formation and follow
    /// mode carry over to the next area.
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
        self.leave_area_memory();
        self.interactables.clear();
        self.doors.clear();
        self.actors.clear();
        self.waypoints.clear();
        self.triggers.clear();
        self.scripts.clear_area();
        self.area_name = None;
        self.area_is_indoor = false;
        self.area_level_height_m = 4.0;
        self.area_wall_cells.clear();
        self.last_reveal_positions.clear();
        // An attack left behind with its area is fought afresh.
        if let Some(siege) = &mut self.stronghold.siege {
            siege.engaged = false;
        }
        self.siege_attackers.clear();
        self.clear_area_containers();
        for uid in std::mem::take(&mut self.bodies).into_keys() {
            self.economy.containers.remove(&uid);
        }
        self.reset_orders();
    }

    pub(crate) fn reset_orders(&mut self) {
        self.orders.clear();
        self.velocities.clear();
        self.follow_cooldowns.clear();
        self.held.clear();
        self.occupied_triggers.clear();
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
        let mut scan_from = 0;
        if self.combat_active()
            && matches!(
                command,
                GameCommand::MovePartyTo { .. }
                    | GameCommand::SteerLead { .. }
                    | GameCommand::Interact { .. }
            )
        {
            events.push(rejected("not while a fight is under way"));
            return events;
        }
        if self.dialogue_active()
            && matches!(
                command,
                GameCommand::MovePartyTo { .. }
                    | GameCommand::SteerLead { .. }
                    | GameCommand::Interact { .. }
                    | GameCommand::Combat(_)
            )
        {
            events.push(rejected("not during a conversation"));
            return events;
        }
        let advancing = matches!(command, GameCommand::Advance { .. });
        match command {
            GameCommand::LoadArea { area_id } => {
                // A conversation does not follow the party out of the area.
                self.end_session(&mut events);
                if let Some(previous) = self.economy.area_id.clone() {
                    let exit = self.area_exit_work(&previous);
                    self.dispatch_scripts(exit, events.len(), world, &mut events);
                    scan_from = events.len();
                }
                if self.economy.area_id.is_some() {
                    // Crossing between areas takes time; the first area of a
                    // game does not.
                    let travel = self.rules.levels.system.time.travel_minutes;
                    self.pass_seconds(travel.saturating_mul(60), &mut events);
                }
                self.economy.area_id = Some(area_id.clone());
                self.last_reveal_positions.clear();
                self.record_area_discovery(&area_id, &mut events);
                events.push(GameEvent::AreaLoaded { area_id });
            }
            GameCommand::MoveEntity { entity_uid, target } => {
                self.orders.remove(&entity_uid);
                if let Some(party) = &mut self.party
                    && let Some(member) =
                        party.members_mut().iter_mut().find(|m| m.uid == entity_uid)
                {
                    member.position = target;
                }
                if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == entity_uid) {
                    actor.position = target;
                    actor.route = None;
                    if let Some(interactable) = self.interactables.get_mut(&entity_uid) {
                        interactable.position = target;
                    }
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
            GameCommand::MovePartyTo { target } => self.order_party(target, world, &mut events),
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
            GameCommand::Interact { target_uid } => self.interact(target_uid, world, &mut events),
            GameCommand::SetFormation { formation } => {
                self.set_formation(formation, world, &mut events);
            }
            GameCommand::SetFollowMode { mode } => self.set_follow_mode(mode, world, &mut events),
            GameCommand::SetMemberHold { entity_uid, hold } => {
                self.set_member_hold(entity_uid, hold, &mut events);
            }
            GameCommand::CancelOrders => {
                self.orders.clear();
                self.steer = [0.0; 2];
                self.cancel_pending(&mut events);
            }
            GameCommand::Advance { delta_secs } => self.advance(delta_secs, world, &mut events),
            GameCommand::Economy(command) => self.handle_economy(command, &mut events),
            GameCommand::Save(command) => self.handle_save(command, &mut events),
            GameCommand::Combat(command) => self.handle_combat(command, world, &mut events),
            GameCommand::Dialogue(command) => self.handle_dialogue(command, &mut events),
            GameCommand::Build(command) => self.handle_build(command, &mut events),
            GameCommand::Stronghold(command) => {
                self.handle_stronghold(command, world, &mut events);
            }
            GameCommand::Journal(command) => self.handle_journal(command, &mut events),
            GameCommand::Automap(command) => self.handle_automap(command, &mut events),
        }
        self.start_ordered_attack(world, &mut events);
        self.settle_fought_siege(&mut events, 0);
        self.stronghold_tick(advancing, world, &mut events);
        self.start_dialogue_from_events(&mut events);
        self.dispatch_scripts(Vec::new(), scan_from, world, &mut events);
        self.process_npc_combat_switches(world, &mut events);
        self.update_quests(advancing, &mut events);
        self.record_journal_hooks(&mut events);
        self.reveal_around_party(&mut events);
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

    /// Spends `seconds` of game time. Conditions and party buffs count down
    /// on each whole minute the clock crosses.
    pub(crate) fn pass_seconds(&mut self, seconds: u32, events: &mut Vec<GameEvent>) {
        let minutes = self.time.advance_seconds(seconds);
        if minutes > 0 {
            self.minutes_passed(minutes, events);
        }
    }

    fn advance(&mut self, delta_secs: f32, world: &dyn MovementWorld, events: &mut Vec<GameEvent>) {
        if !delta_secs.is_finite() || delta_secs <= 0.0 {
            return;
        }
        if self.dialogue_active() {
            // The world holds still while the party talks.
            return;
        }
        let dt = delta_secs.min(MAX_ADVANCE_SECS);
        if self.combat_active() {
            self.advance_combat(dt, world, events);
            return;
        }
        self.scripts.tick(dt);
        let rate = self.rules.levels.system.time.minutes_per_second.max(0.0);
        self.clock_fraction += dt * rate * 60.0;
        if self.clock_fraction >= 1.0 {
            let whole = self.clock_fraction.floor();
            self.pass_seconds(whole as u32, events);
            self.clock_fraction -= whole;
        }
        self.advance_companions(dt, events);
        self.advance_party(dt, world, events);
        self.update_triggers(events);
        self.advance_actors(dt, world, events);
        self.detect_combat(world, dt, events);
    }
}

pub(crate) fn rejected(reason: &str) -> GameEvent {
    GameEvent::CommandRejected {
        reason: reason.to_string(),
    }
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;
