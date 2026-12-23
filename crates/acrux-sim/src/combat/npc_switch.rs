// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative NPC-to-combat switch and peaceful NPC suppression.

use crate::movement::MovementWorld;
use crate::{ActorSpawn, SimInteractable, Simulation};
use acrux_domain::ai::AiProfile;
use acrux_domain::interaction::ActorKind;
use acrux_domain::npc::MAX_SUPPORT_MONSTERS;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::{GameEvent, ScriptNotice};

/// Nominal flanking ring radius in meters around the primary combat-switch
/// monster when placing support monsters.
pub const SUPPORT_SPAWN_RADIUS_M: f32 = 2.2;

/// Computes navmesh-projected flanking positions around `center` for `count`
/// support monsters relative to `yaw_rad`.
#[must_use]
pub fn support_spawn_positions(
    center: WorldPos,
    yaw_rad: f32,
    count: usize,
    world: &dyn MovementWorld,
) -> Vec<WorldPos> {
    if count == 0 {
        return Vec::new();
    }
    let mut positions = Vec::with_capacity(count);
    let arc_span = std::f32::consts::PI;
    for i in 0..count {
        let offset = if count == 1 {
            std::f32::consts::FRAC_PI_2
        } else {
            let t = i as f32 / (count - 1) as f32;
            std::f32::consts::FRAC_PI_2 + t * arc_span
        };
        let angle = yaw_rad + offset;
        let (sin, cos) = angle.sin_cos();
        let candidate = WorldPos::from_xyz(
            center.x() + sin * SUPPORT_SPAWN_RADIUS_M,
            center.y(),
            center.z() + cos * SUPPORT_SPAWN_RADIUS_M,
        );
        positions.push(world.project_to_nav(candidate).unwrap_or(center));
    }
    positions
}

impl Simulation {
    /// Returns `true` when `definition_id` in `npcs.ron` should be suppressed
    /// on area entry or reload because its `suppress_flag`,
    /// `combat_switch.trigger_flag`, or `combat_switch.defeat_flag` is set.
    #[must_use]
    pub fn should_suppress_npc(&self, definition_id: &ContentId) -> bool {
        self.rules
            .npcs
            .get(definition_id)
            .is_some_and(|npc| npc.is_suppressed(|f| self.economy.flags.get(f)))
    }

    /// Despawns an NPC entity from simulation state and emits
    /// [`ScriptNotice::ActorDespawned`].
    pub(crate) fn despawn_npc_entity(&mut self, uid: EntityUid, events: &mut Vec<GameEvent>) {
        self.actors.retain(|a| a.uid != uid);
        self.interactables.remove(&uid);
        self.remove_npc_definition(uid);
        self.orders.remove(&uid);
        self.velocities.remove(&uid);
        self.scripts.forget(uid);
        events.push(GameEvent::Script(ScriptNotice::ActorDespawned { uid }));
    }

    /// Spawns a hostile combat monster at `(position, yaw_rad)`, binds its
    /// combat runtime, and emits [`ScriptNotice::ActorSpawned`].
    pub(crate) fn spawn_combat_monster(
        &mut self,
        monster_id: &ContentId,
        position: WorldPos,
        yaw_rad: f32,
        events: &mut Vec<GameEvent>,
    ) -> Result<EntityUid, String> {
        let Some(def) = self.rules.monsters.get(monster_id) else {
            return Err(format!("unknown monster '{monster_id}'"));
        };
        let name = def.name.clone();
        let uid = self.register_interactable(SimInteractable {
            name,
            kind: ActorKind::Monster.into(),
            position,
            radius_m: self.controls.interaction_radius_m,
        });
        self.register_actor(
            uid,
            ActorSpawn {
                kind: ActorKind::Monster,
                position,
                yaw_rad,
                profile: AiProfile::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        if !self.bind_monster(uid, monster_id.clone()) {
            return Err(format!("failed to bind monster '{monster_id}'"));
        }
        events.push(GameEvent::Script(ScriptNotice::ActorSpawned {
            uid,
            definition_id: monster_id.clone(),
            position,
        }));
        Ok(uid)
    }

    /// Processes peaceful NPC removal (`suppress_flag`) and flag-triggered
    /// NPC-to-combat switches after dialogue/script execution.
    pub(crate) fn process_npc_combat_switches(
        &mut self,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if self.dialogue_active() || self.combat_active() || self.party.is_none() {
            return;
        }
        let entries = self.npc_def_entries();
        let mut switched_uids = Vec::new();

        // Pass 1: peaceful removal via suppress_flag (when combat trigger is not firing).
        for (uid, def_id) in &entries {
            let Some(npc) = self.rules.npcs.get(def_id) else {
                continue;
            };
            let trigger_firing = npc
                .combat_switch
                .as_ref()
                .is_some_and(|sw| self.economy.flags.get(&sw.trigger_flag));
            if !trigger_firing
                && npc
                    .suppress_flag
                    .as_deref()
                    .is_some_and(|f| self.economy.flags.get(f))
            {
                self.despawn_npc_entity(*uid, events);
                switched_uids.push(*uid);
            }
        }

        // Pass 2: at most one combat switch per step.
        for (uid, def_id) in entries {
            if switched_uids.contains(&uid) {
                continue;
            }
            let Some(sw) = self
                .rules
                .npcs
                .get(&def_id)
                .and_then(|npc| npc.combat_switch.clone())
            else {
                continue;
            };
            if !self.economy.flags.get(&sw.trigger_flag)
                || sw
                    .defeat_flag
                    .as_deref()
                    .is_some_and(|f| self.economy.flags.get(f))
            {
                continue;
            }
            if self.rules.monsters.get(&sw.monster_id).is_none() {
                events.push(GameEvent::Script(ScriptNotice::Failed {
                    script: sw.monster_id.clone(),
                    hook: None,
                    message: format!(
                        "npc '{def_id}' combat_switch references unknown monster '{}'",
                        sw.monster_id
                    ),
                }));
                continue;
            }
            let Some(actor_state) = self.actor(uid) else {
                continue;
            };
            let position = actor_state.position;
            let yaw_rad = actor_state.yaw_rad;

            self.despawn_npc_entity(uid, events);

            let mut hostiles = Vec::new();
            match self.spawn_combat_monster(&sw.monster_id, position, yaw_rad, events) {
                Ok(primary_uid) => hostiles.push(primary_uid),
                Err(err) => {
                    events.push(GameEvent::Script(ScriptNotice::Failed {
                        script: sw.monster_id.clone(),
                        hook: None,
                        message: err,
                    }));
                    continue;
                }
            }

            let support_count = sw.support_monsters.len().min(MAX_SUPPORT_MONSTERS);
            let support_positions =
                support_spawn_positions(position, yaw_rad, support_count, world);
            for (support_id, support_pos) in sw
                .support_monsters
                .iter()
                .take(MAX_SUPPORT_MONSTERS)
                .zip(support_positions)
            {
                match self.spawn_combat_monster(support_id, support_pos, yaw_rad, events) {
                    Ok(support_uid) => hostiles.push(support_uid),
                    Err(err) => {
                        events.push(GameEvent::Script(ScriptNotice::Failed {
                            script: support_id.clone(),
                            hook: None,
                            message: err,
                        }));
                    }
                }
            }

            let mut out = Vec::new();
            if let Err(err) = self.cmd_start(world, &hostiles, &mut out) {
                events.push(GameEvent::Script(ScriptNotice::Failed {
                    script: sw.monster_id.clone(),
                    hook: None,
                    message: err,
                }));
                continue;
            }
            if let Some(encounter) = &mut self.combat.encounter {
                encounter.defeat_flag = sw.defeat_flag.clone();
                encounter.combat_type = sw.combat_type;
            }
            self.finish_combat_events(out, events);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FlatGround, Simulation};
    use acrux_domain::dialogue::{DialogueAction, DialogueChoice, DialogueNode, DialogueTree};
    use acrux_domain::npc::{CombatEventType, NpcCombatSwitch, NpcDefinition};
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::quest::{QuestDatabase, QuestEngine};
    use acrux_domain::rules::RulesContent;
    use acrux_protocol::GameCommand;
    use acrux_protocol::combat::CombatCommand;
    use acrux_protocol::dialogue::DialogueCommand;
    use std::collections::BTreeMap;
    use std::path::Path;

    fn data_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
    }

    fn id(slug: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
        Ok(ContentId::new(slug)?)
    }

    fn setup_npc_sim(
        combat_type: CombatEventType,
        support_monsters: Vec<&str>,
        with_dialogue: bool,
    ) -> Result<(Simulation, EntityUid, EntityUid), Box<dyn std::error::Error>> {
        let mut sim = Simulation::new(42);
        let mut rules = RulesContent::load_from_dir(&data_dir())?;

        let npc_id = id("test_ambusher")?;
        let dialogue_id = id("test_ambusher_dlg")?;

        if with_dialogue {
            let mut nodes = BTreeMap::new();
            nodes.insert(
                1,
                DialogueNode {
                    text: "State your business.".to_string(),
                    speaker: None,
                    conditions: Vec::new(),
                    actions: Vec::new(),
                    choices: vec![
                        DialogueChoice {
                            text: "Wait here.".to_string(),
                            target: Some(2),
                            conditions: Vec::new(),
                            actions: vec![DialogueAction::SetFlag {
                                flag: "test_combat_triggered".to_string(),
                                value: true,
                            }],
                            check: None,
                        },
                        DialogueChoice {
                            text: "Fight!".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: vec![DialogueAction::SetFlag {
                                flag: "test_combat_triggered".to_string(),
                                value: true,
                            }],
                            check: None,
                        },
                    ],
                },
            );
            nodes.insert(
                2,
                DialogueNode {
                    text: "So be it.".to_string(),
                    speaker: None,
                    conditions: Vec::new(),
                    actions: Vec::new(),
                    choices: vec![DialogueChoice {
                        text: "End".to_string(),
                        target: None,
                        conditions: Vec::new(),
                        actions: Vec::new(),
                        check: None,
                    }],
                },
            );
            let mut dlg_ron = vec![DialogueTree {
                id: dialogue_id.clone(),
                speaker: "Ambusher".to_string(),
                root: 1,
                nodes,
            }];
            dlg_ron.extend(rules.dialogues.iter().cloned());
            rules.dialogues =
                acrux_domain::dialogue::DialogueDatabase::from_ron_str(&ron::to_string(&dlg_ron)?)?;
        }

        let mut npcs_list: Vec<NpcDefinition> = rules.npcs.iter().cloned().collect();
        npcs_list.push(NpcDefinition {
            id: npc_id.clone(),
            name: "Test Ambusher".to_string(),
            description: String::new(),
            model_id: None,
            dialogue_id: with_dialogue.then_some(dialogue_id),
            quest_ids: Vec::new(),
            faction: None,
            features: Default::default(),
            stock_template: None,
            service_catalog: Default::default(),
            economy: Default::default(),
            training_fee_base: 0,
            scripts: Default::default(),
            combat_switch: Some(NpcCombatSwitch {
                trigger_flag: "test_combat_triggered".to_string(),
                monster_id: id("goblin")?,
                support_monsters: support_monsters
                    .into_iter()
                    .map(id)
                    .collect::<Result<Vec<_>, _>>()?,
                defeat_flag: Some("test_combat_defeated".to_string()),
                combat_type,
            }),
            suppress_flag: Some("test_npc_pacified".to_string()),
        });
        rules.npcs = acrux_domain::npc::NpcDatabase::from_ron(&ron::to_string(&npcs_list)?)?;

        rules.quests = QuestDatabase::from_ron_str(
            r#"[(
                id: "test_defeat_quest",
                name: "Defeat Ambusher",
                stages: [(
                    name: "Defeat",
                    objectives: [CustomFlag(flag: "test_combat_defeated", value: true)]
                )]
            )]"#,
        )?;

        sim.set_rules(rules);
        let def = PartyDefinition::load_from_file(&data_dir().join("characters.ron"))?;
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)?;
        let leader_uid = sim.party().ok_or("no party")?.lead_member_uid();

        let npc_pos = WorldPos::from_xyz(0.0, 0.0, 2.0);
        let npc_uid = sim.register_interactable(SimInteractable {
            name: "Test Ambusher".to_string(),
            kind: ActorKind::Npc.into(),
            position: npc_pos,
            radius_m: 3.0,
        });
        sim.register_actor(
            npc_uid,
            ActorSpawn {
                kind: ActorKind::Npc,
                position: npc_pos,
                yaw_rad: std::f32::consts::PI,
                profile: Default::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        sim.note_npc_definition(npc_uid, &npc_id);
        Ok((sim, leader_uid, npc_uid))
    }

    #[test]
    fn test_npc_combat_switch_spawns_primary_and_support_monsters_into_one_encounter()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut sim, _, npc_uid) =
            setup_npc_sim(CombatEventType::Normal, vec!["goblin", "goblin"], false)?;
        sim.economy.flags.set("test_combat_triggered", true);
        let events = sim.step(GameCommand::Advance { delta_secs: 0.0 });

        let despawned = events.iter().any(|e| {
            matches!(
                e,
                GameEvent::Script(ScriptNotice::ActorDespawned { uid }) if *uid == npc_uid
            )
        });
        assert!(despawned, "expected NPC despawn event");

        let spawned_positions: Vec<WorldPos> = events
            .iter()
            .filter_map(|e| match e {
                GameEvent::Script(ScriptNotice::ActorSpawned { position, .. }) => Some(*position),
                _ => None,
            })
            .collect();
        assert_eq!(
            spawned_positions.len(),
            3,
            "expected primary + 2 support monsters"
        );
        assert_ne!(spawned_positions[0], spawned_positions[1]);
        assert_ne!(spawned_positions[1], spawned_positions[2]);

        let encounter = sim
            .combat
            .encounter
            .as_ref()
            .ok_or("combat should be active")?;
        let monster_count = encounter
            .participants
            .values()
            .filter(|p| !p.is_party)
            .count();
        assert_eq!(monster_count, 3);
        Ok(())
    }

    #[test]
    fn test_boss_combat_switch_rejects_flee_without_spending_action()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut boss_sim, _, _) = setup_npc_sim(CombatEventType::Boss, vec![], false)?;
        boss_sim.economy.flags.set("test_combat_triggered", true);
        boss_sim.step(GameCommand::Advance { delta_secs: 0.0 });
        assert!(boss_sim.combat_active());
        assert!(!boss_sim.can_flee());

        let actor = boss_sim
            .current_combatant()
            .ok_or("expected active combatant")?;
        let events = boss_sim.step(GameCommand::Combat(CombatCommand::Flee));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, GameEvent::CommandRejected { .. })),
            "boss flee should be rejected"
        );
        assert!(boss_sim.combat_active());
        if let Some(enc) = &boss_sim.combat.encounter
            && let Some(part) = enc.participants.get(&actor)
            && part.is_party
        {
            assert!(part.turn.action, "Action should remain unspent");
        }

        let (mut normal_sim, _, _) = setup_npc_sim(CombatEventType::Normal, vec![], false)?;
        normal_sim.economy.flags.set("test_combat_triggered", true);
        normal_sim.step(GameCommand::Advance { delta_secs: 0.0 });
        assert!(normal_sim.can_flee());
        Ok(())
    }

    #[test]
    fn test_npc_combat_switch_waits_until_dialogue_ends_before_starting_combat()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut sim, _, npc_uid) = setup_npc_sim(CombatEventType::Normal, vec![], true)?;
        sim.step(GameCommand::Interact {
            target_uid: npc_uid,
        });
        assert!(sim.dialogue_active());

        // Choice 0 sets trigger_flag = true but transitions to node 2 (dialogue remains open).
        sim.step(GameCommand::Dialogue(DialogueCommand::Choose { index: 0 }));
        assert!(sim.dialogue_active());
        assert!(!sim.combat_active());

        // Choice 0 on node 2 ends dialogue -> combat starts on the same step.
        sim.step(GameCommand::Dialogue(DialogueCommand::Choose { index: 0 }));
        assert!(!sim.dialogue_active());
        assert!(sim.combat_active());
        Ok(())
    }

    #[test]
    fn test_npc_combat_switch_victory_sets_defeat_flag_and_advances_quest()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut sim, _, _) = setup_npc_sim(CombatEventType::Boss, vec!["goblin"], false)?;
        QuestEngine::new(&sim.rules.quests).start(
            &mut sim.economy.quest_log,
            &id("test_defeat_quest")?,
            1,
        )?;
        sim.economy.flags.set("test_combat_triggered", true);
        sim.step(GameCommand::Advance { delta_secs: 0.0 });
        assert!(sim.combat_active());

        // Mark all hostiles dead and finish with Victory.
        for monster in sim.combat.monsters.values_mut() {
            monster.hp = 0;
            monster.dead = true;
        }
        let mut out = Vec::new();
        sim.finish(acrux_protocol::combat::CombatOutcome::Victory, &mut out);
        sim.step(GameCommand::Advance { delta_secs: 0.0 });

        assert!(sim.economy.flags.get("test_combat_defeated"));
        assert!(
            sim.economy
                .quest_log
                .is_completed(&id("test_defeat_quest")?),
            "defeat_flag should advance CustomFlag quest stage"
        );
        assert!(sim.should_suppress_npc(&id("test_ambusher")?));
        Ok(())
    }

    #[test]
    fn test_npc_suppress_flag_despawns_npc_without_starting_combat()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut sim, _, npc_uid) = setup_npc_sim(CombatEventType::Boss, vec![], false)?;
        sim.economy.flags.set("test_npc_pacified", true);
        let events = sim.step(GameCommand::Advance { delta_secs: 0.0 });

        assert!(!sim.combat_active());
        assert!(sim.actor(npc_uid).is_none());
        assert!(events.iter().any(|e| {
            matches!(
                e,
                GameEvent::Script(ScriptNotice::ActorDespawned { uid }) if *uid == npc_uid
            )
        }));
        assert!(sim.should_suppress_npc(&id("test_ambusher")?));
        Ok(())
    }
}
