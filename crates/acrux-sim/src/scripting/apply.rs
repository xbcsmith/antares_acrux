// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Applying the commands scripts queue, and the dialogue actions the
//! simulation can carry out.

use super::dispatch::HookRequest;
use crate::Simulation;
use crate::actors::ActorSpawn;
use crate::economy::{conditions_event, inventory_event};
use crate::interact::SimInteractable;
use crate::movement::MovementWorld;
use acrux_domain::ai::AiProfile;
use acrux_domain::dialogue::DialogueAction;
use acrux_domain::interaction::ActorKind;
use acrux_domain::quest::QuestEngine;
use acrux_domain::scripting::ScriptHook;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::combat::CombatEvent;
use acrux_protocol::economy::EconomyEvent;
use acrux_protocol::script::ServiceKind;
use acrux_protocol::{GameEvent, ScriptNotice};
use acrux_script::ScriptCommand;
use uuid::Uuid;

fn notice(notice: ScriptNotice) -> GameEvent {
    GameEvent::Script(notice)
}

/// Asks the host to open `npc`'s service screen.
fn request(
    events: &mut Vec<GameEvent>,
    npc: &ContentId,
    service: ServiceKind,
) -> Result<(), String> {
    events.push(notice(ScriptNotice::ServiceRequested {
        npc_id: npc.clone(),
        service,
    }));
    Ok(())
}

impl Simulation {
    /// Resolves a script's entity reference: an authored tag, a party member's
    /// authored id, or a runtime uid string.
    pub(crate) fn resolve_entity(&self, reference: &str) -> Option<EntityUid> {
        if let Ok(tag) = ContentId::new(reference) {
            if let Some(uid) = self.scripts.tags.get(&tag) {
                return Some(*uid);
            }
            let member = self
                .party
                .iter()
                .flat_map(|p| p.members())
                .find(|m| m.id == tag);
            if let Some(member) = member {
                return Some(member.uid);
            }
        }
        Uuid::parse_str(reference).ok().map(EntityUid::from_uuid)
    }

    fn display_name(&self, reference: &str) -> String {
        let Some(uid) = self.resolve_entity(reference) else {
            return reference.to_string();
        };
        self.interactables
            .get(&uid)
            .map(|i| i.name.clone())
            .or_else(|| {
                self.party
                    .as_ref()
                    .and_then(|p| p.member(uid))
                    .map(|m| m.name.clone())
            })
            .unwrap_or_else(|| reference.to_string())
    }

    fn require_entity(&self, reference: &str) -> Result<EntityUid, String> {
        self.resolve_entity(reference)
            .ok_or_else(|| format!("unknown entity '{reference}'"))
    }

    fn waypoint(&self, name: &str) -> Result<crate::actors::SimWaypoint, String> {
        ContentId::new(name)
            .ok()
            .and_then(|id| self.waypoints.get(&id).copied())
            .ok_or_else(|| format!("unknown waypoint '{name}'"))
    }

    pub(crate) fn lead_level(&self) -> u32 {
        self.party
            .as_ref()
            .and_then(|p| p.lead().sheet.as_ref())
            .map_or(1, |s| s.level)
    }

    fn start_quest(
        &mut self,
        quest: &ContentId,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let level = self.lead_level();
        QuestEngine::new(&self.rules.quests)
            .start(&mut self.economy.quest_log, quest, level)
            .map_err(|e| e.to_string())?;
        events.push(GameEvent::Quest(
            acrux_protocol::quest::QuestNotice::Started {
                quest_id: quest.clone(),
            },
        ));
        Ok(())
    }

    fn complete_quest_stage(
        &mut self,
        quest: &ContentId,
        stage: usize,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let update = QuestEngine::new(&self.rules.quests)
            .complete_stage(&mut self.economy.quest_log, quest, stage)
            .map_err(|e| e.to_string())?;
        self.apply_quest_update(update, events)
    }

    pub(crate) fn give_gold(
        &mut self,
        amount: u64,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let party = self.party.as_mut().ok_or("there is no party")?;
        party.gold = party.gold.saturating_add(amount);
        events.push(GameEvent::Economy(EconomyEvent::GoldChanged {
            gold: party.gold,
        }));
        Ok(())
    }

    fn take_gold(&mut self, amount: u64, events: &mut Vec<GameEvent>) -> Result<(), String> {
        let party = self.party.as_mut().ok_or("there is no party")?;
        if party.gold < amount {
            return Err("the party cannot afford that".to_string());
        }
        party.gold -= amount;
        events.push(GameEvent::Economy(EconomyEvent::GoldChanged {
            gold: party.gold,
        }));
        Ok(())
    }

    pub(crate) fn give_items(
        &mut self,
        item: &ContentId,
        quantity: u32,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        if self.rules.items.get(item).is_none() {
            return Err(format!("unknown item '{item}'"));
        }
        let party = self.party.as_mut().ok_or("there is no party")?;
        let mut changed = Vec::new();
        let mut result = Ok(());
        for _ in 0..quantity {
            let slot = party.members_mut().iter_mut().find_map(|m| {
                let sheet = m.sheet.as_mut()?;
                sheet.inventory.add(item.clone(), 0).ok().map(|()| m.uid)
            });
            match slot {
                Some(uid) => {
                    if !changed.contains(&uid) {
                        changed.push(uid);
                    }
                }
                None => {
                    result = Err(format!("no room to carry '{item}'"));
                    break;
                }
            }
        }
        for member in party.members().iter().filter(|m| changed.contains(&m.uid)) {
            events.extend(inventory_event(member).map(GameEvent::Economy));
        }
        result
    }

    pub(crate) fn take_items(
        &mut self,
        item: &ContentId,
        quantity: u32,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let party = self.party.as_mut().ok_or("there is no party")?;
        let held: usize = party
            .members()
            .iter()
            .filter_map(|m| m.sheet.as_ref())
            .map(|s| {
                s.inventory
                    .items
                    .iter()
                    .filter(|i| &i.item_id == item)
                    .count()
            })
            .sum();
        if held < quantity as usize {
            return Err(format!("the party holds too few '{item}'"));
        }
        let mut left = quantity;
        for member in party.members_mut() {
            let Some(sheet) = member.sheet.as_mut() else {
                continue;
            };
            let mut touched = false;
            while left > 0
                && let Some(index) = sheet.inventory.position(item)
                && sheet.inventory.remove(index).is_ok()
            {
                left -= 1;
                touched = true;
            }
            if touched {
                events.extend(inventory_event(member).map(GameEvent::Economy));
            }
        }
        Ok(())
    }

    fn spawn_actor(
        &mut self,
        definition: &ContentId,
        waypoint: &str,
        tag: Option<&str>,
        events: &mut Vec<GameEvent>,
        spawned: &mut Vec<HookRequest>,
    ) -> Result<(), String> {
        let point = self.waypoint(waypoint)?;
        let tag = tag
            .map(|t| ContentId::new(t).map_err(|e| format!("bad tag '{t}': {e}")))
            .transpose()?;
        let (kind, name, bindings) = if let Some(def) = self.rules.monsters.get(definition) {
            (ActorKind::Monster, def.name.clone(), def.scripts.clone())
        } else if let Some(def) = self.rules.npcs.get(definition) {
            (ActorKind::Npc, def.name.clone(), def.scripts.clone())
        } else {
            return Err(format!("unknown actor definition '{definition}'"));
        };
        let uid = self.register_interactable(SimInteractable {
            name,
            kind: kind.into(),
            position: point.position,
            radius_m: self.controls.interaction_radius_m,
        });
        self.register_actor(
            uid,
            ActorSpawn {
                kind,
                position: point.position,
                yaw_rad: point.yaw_rad,
                profile: AiProfile::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        if kind == ActorKind::Monster {
            self.bind_monster(uid, definition.clone());
        }
        if let Some(tag) = tag {
            self.set_tag(uid, tag);
        }
        events.push(notice(ScriptNotice::ActorSpawned {
            uid,
            definition_id: definition.clone(),
            position: point.position,
        }));
        if !bindings.is_empty() {
            self.scripts.entity.entry(uid).or_default().merge(&bindings);
            spawned.extend(self.entity_request(uid, ScriptHook::OnSpawn, self.entity_event(uid)));
        }
        Ok(())
    }

    fn despawn_actor(&mut self, target: &str, events: &mut Vec<GameEvent>) -> Result<(), String> {
        let uid = self.require_entity(target)?;
        if self.combat.is_participant(uid) {
            return Err("cannot despawn a combatant mid-encounter".to_string());
        }
        let existed =
            self.actors.iter().any(|a| a.uid == uid) || self.interactables.contains_key(&uid);
        if !existed {
            return Err(format!("nothing to despawn at '{target}'"));
        }
        self.actors.retain(|a| a.uid != uid);
        self.interactables.remove(&uid);
        self.doors.remove(&uid);
        self.combat.monsters.remove(&uid);
        self.orders.remove(&uid);
        self.velocities.remove(&uid);
        self.scripts.forget(uid);
        events.push(notice(ScriptNotice::ActorDespawned { uid }));
        Ok(())
    }

    /// Teleports an entity. Scripted moves do not walk: the move is instant.
    fn move_to_waypoint(
        &mut self,
        target: &str,
        waypoint: &str,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let uid = self.require_entity(target)?;
        let point = self.waypoint(waypoint)?;
        let position: WorldPos = point.position;
        let mut found = false;
        if let Some(member) = self
            .party
            .as_mut()
            .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == uid))
        {
            member.position = position;
            member.yaw_rad = point.yaw_rad;
            found = true;
        }
        if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == uid) {
            actor.position = position;
            actor.yaw_rad = point.yaw_rad;
            actor.route = None;
            found = true;
        }
        if let Some(interactable) = self.interactables.get_mut(&uid) {
            interactable.position = position;
            found = true;
        }
        if !found {
            return Err(format!("cannot move '{target}'"));
        }
        self.orders.remove(&uid);
        events.push(GameEvent::EntityMoved {
            entity_uid: uid,
            position,
        });
        Ok(())
    }

    fn apply_condition_to(
        &mut self,
        target: &str,
        condition: &ContentId,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let uid = self.require_entity(target)?;
        let duration = self
            .rules
            .conditions
            .get(condition)
            .map(|d| d.default_duration)
            .ok_or_else(|| format!("unknown condition '{condition}'"))?;
        if self
            .combatant(uid)
            .is_some_and(|c| c.immune.contains(condition))
        {
            return Ok(());
        }
        let list = self
            .conditions_mut(uid)
            .ok_or_else(|| format!("'{target}' cannot carry conditions"))?;
        acrux_domain::conditions::apply_condition(
            list,
            acrux_domain::conditions::ActiveCondition {
                condition_id: condition.clone(),
                duration,
            },
        );
        if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
            events.push(GameEvent::Economy(conditions_event(member)));
        } else {
            events.push(GameEvent::Combat(CombatEvent::ConditionChanged {
                uid,
                condition_id: condition.clone(),
                applied: true,
            }));
        }
        Ok(())
    }

    fn start_combat(
        &mut self,
        hostiles: &[String],
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let uids = hostiles
            .iter()
            .map(|h| self.require_entity(h))
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::new();
        let result = self.cmd_start(world, &uids, &mut out);
        self.finish_combat_events(out, events);
        result
    }

    /// Applies one command a script queued. `spawned` collects `OnSpawn`
    /// requests for actors the command created.
    pub(crate) fn apply_script_command(
        &mut self,
        command: ScriptCommand,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
        spawned: &mut Vec<HookRequest>,
    ) -> Result<(), String> {
        match command {
            ScriptCommand::SetFlag { flag, value } => {
                self.economy.flags.set(&flag, value);
                Ok(())
            }
            ScriptCommand::StartQuest { quest_id } => self.start_quest(&quest_id, events),
            ScriptCommand::AdvanceQuest { quest_id } => {
                let stage = self
                    .economy
                    .quest_log
                    .stage(&quest_id)
                    .ok_or_else(|| format!("quest '{quest_id}' is not active"))?;
                self.complete_quest_stage(&quest_id, stage, events)
            }
            ScriptCommand::GiveItem { item_id, quantity } => {
                self.give_items(&item_id, quantity, events)
            }
            ScriptCommand::TakeItem { item_id, quantity } => {
                self.take_items(&item_id, quantity, events)
            }
            ScriptCommand::GiveGold { amount } => self.give_gold(amount, events),
            ScriptCommand::SpawnActor {
                definition_id,
                waypoint,
                tag,
            } => self.spawn_actor(&definition_id, &waypoint, tag.as_deref(), events, spawned),
            ScriptCommand::DespawnActor { target } => self.despawn_actor(&target, events),
            ScriptCommand::MoveToWaypoint { target, waypoint } => {
                self.move_to_waypoint(&target, &waypoint, events)
            }
            ScriptCommand::Bark { speaker, text } => {
                events.push(notice(ScriptNotice::Bark {
                    speaker: self.display_name(&speaker),
                    text,
                }));
                Ok(())
            }
            ScriptCommand::SetDoorLocked { door, locked } => {
                let uid = self.require_entity(&door)?;
                let state = self
                    .doors
                    .get_mut(&uid)
                    .ok_or_else(|| format!("'{door}' is not a door"))?;
                state.locked = locked;
                Ok(())
            }
            ScriptCommand::ApplyCondition {
                target,
                condition_id,
            } => self.apply_condition_to(&target, &condition_id, events),
            ScriptCommand::ModifyCompanionApproval { companion, delta } => {
                let id = self
                    .resolve_companion(&companion)
                    .ok_or_else(|| format!("unknown companion '{companion}'"))?;
                events.push(notice(ScriptNotice::CompanionApprovalChanged {
                    companion,
                    delta,
                }));
                let delta = i16::try_from(delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)))
                    .unwrap_or_default();
                let changes = self.modify_companion_approval(&id, delta);
                events.extend(changes);
                Ok(())
            }
            ScriptCommand::StartCombat { hostiles } => self.start_combat(&hostiles, world, events),
            ScriptCommand::TransitionArea { area_id, waypoint } => {
                events.push(notice(ScriptNotice::AreaTransitionRequested {
                    area_id,
                    waypoint,
                }));
                Ok(())
            }
            ScriptCommand::TriggerSiege { siege_id } => {
                self.trigger_siege(siege_id.as_ref(), events)
            }
            ScriptCommand::AddJournalEntry {
                dedup_key,
                category,
                title,
                body,
            } => {
                self.record_lore_entry(&dedup_key, category, &title, &body, events);
                Ok(())
            }
            ScriptCommand::RevealMap {
                area_id,
                center,
                floor_level,
                radius_m,
            } => {
                self.reveal_area_map(&area_id, floor_level, center, radius_m, events);
                Ok(())
            }
        }
    }

    /// Applies one dialogue action. `Script` and `TriggerEvent` actions are run
    /// by the caller.
    pub(crate) fn apply_dialogue_action(
        &mut self,
        action: &DialogueAction,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        match action {
            DialogueAction::StartQuest(quest) => self.start_quest(quest, events),
            DialogueAction::CompleteQuestStage { quest_id, stage } => {
                self.complete_quest_stage(quest_id, *stage, events)
            }
            DialogueAction::GiveItem { item_id, quantity } => {
                self.give_items(item_id, *quantity, events)
            }
            DialogueAction::TakeItem { item_id, quantity } => {
                self.take_items(item_id, *quantity, events)
            }
            DialogueAction::GiveGold(amount) => self.give_gold(*amount, events),
            DialogueAction::TakeGold(amount) => self.take_gold(*amount, events),
            DialogueAction::SetFlag { flag, value } => {
                self.economy.flags.set(flag, *value);
                Ok(())
            }
            DialogueAction::ChangeReputation { faction, change } => {
                self.economy.reputation.change(faction, *change);
                Ok(())
            }
            DialogueAction::ModifyApproval {
                companion_id,
                delta,
            } => {
                events.extend(self.modify_companion_approval(companion_id, *delta));
                Ok(())
            }
            DialogueAction::Script { .. } | DialogueAction::TriggerEvent(_) => Ok(()),
            DialogueAction::RecruitToParty(id) => self.recruit(id, events),
            DialogueAction::RecruitToInn {
                character_id,
                innkeeper_id,
            } => self.send_to_inn(character_id, innkeeper_id),
            DialogueAction::OpenInn(npc) => request(events, npc, ServiceKind::Inn),
            DialogueAction::OpenMerchant(npc) => request(events, npc, ServiceKind::Merchant),
            DialogueAction::OpenTemple(npc) => request(events, npc, ServiceKind::Temple),
            DialogueAction::OpenTraining(npc) | DialogueAction::OpenSkillTraining(npc) => {
                request(events, npc, ServiceKind::Training)
            }
            DialogueAction::GrantExperience(amount) => self.give_experience(*amount, events),
            DialogueAction::LearnSpell(spell) => self.teach_spell(spell, true, events),
            DialogueAction::AddJournalEntry {
                id,
                category,
                title,
                body,
            } => {
                self.record_lore_entry(id, *category, title, body, events);
                Ok(())
            }
            DialogueAction::RevealAreaMap {
                area_id,
                center,
                floor_level,
                radius_m,
            } => {
                self.reveal_area_map(area_id, *floor_level, *center, *radius_m, events);
                Ok(())
            }
        }
    }
}
