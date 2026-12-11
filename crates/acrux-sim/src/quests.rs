// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Advances active quests from what happens in the world.
//!
//! Kills are queued as they happen and conversations are read from the step's
//! events. Items, flags, and positions are states rather than occurrences, so
//! they are compared against the active objectives after every command.

use crate::Simulation;
use crate::simulation::rejected;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::quest::{
    QuestEngine, QuestError, QuestEvent, QuestObjective, QuestReward, QuestUpdate,
};
use acrux_domain::types::ContentId;
use acrux_protocol::GameEvent;
use acrux_protocol::quest::QuestNotice;

impl Simulation {
    /// Objectives of the current stage of every active quest, with the count
    /// reached so far.
    fn active_objectives(&self) -> Vec<(QuestObjective, u32)> {
        self.economy
            .quest_log
            .entries
            .iter()
            .filter(|(_, progress)| !progress.completed)
            .filter_map(|(id, progress)| {
                let stage = self.rules.quests.get(id)?.stages.get(progress.stage)?;
                Some(stage.objectives.iter().enumerate().map(|(index, o)| {
                    (o.clone(), progress.counts.get(index).copied().unwrap_or(0))
                }))
            })
            .flatten()
            .collect()
    }

    /// Copies of `item` in the party's backpacks.
    fn carried(&self, item: &ContentId) -> u32 {
        let count = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .filter_map(|m| m.sheet.as_ref())
            .flat_map(|s| s.inventory.items.iter())
            .filter(|slot| &slot.item_id == item)
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// Copies of `item` the party holds, carried or equipped.
    fn held(&self, item: &ContentId) -> u32 {
        let equipped = self
            .party
            .iter()
            .flat_map(|p| p.members())
            .filter_map(|m| m.sheet.as_ref())
            .flat_map(|s| s.equipment.iter())
            .filter(|(_, slot)| &slot.item_id == item)
            .count();
        self.carried(item)
            .saturating_add(u32::try_from(equipped).unwrap_or(u32::MAX))
    }

    /// Talking to an NPC, and handing over anything a quest owes them.
    fn conversation_events(&mut self, events: &mut Vec<GameEvent>) -> Vec<QuestEvent> {
        let spoken: Vec<ContentId> = events
            .iter()
            .filter_map(|e| match e {
                GameEvent::Interacted {
                    target_uid,
                    kind: InteractableKind::Npc,
                    ..
                } => self.npc_definition(*target_uid).cloned(),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        for npc in spoken {
            for (objective, count) in self.active_objectives() {
                let QuestObjective::DeliverItem {
                    item_id,
                    npc_id,
                    quantity,
                } = objective
                else {
                    continue;
                };
                // Equipped gear is never handed over.
                let give = quantity.saturating_sub(count).min(self.carried(&item_id));
                if npc_id != npc || give == 0 {
                    continue;
                }
                match self.take_items(&item_id, give, events) {
                    Ok(()) => out.push(QuestEvent::Delivered {
                        item_id,
                        npc_id,
                        quantity: give,
                    }),
                    Err(error) => events.push(rejected(&error)),
                }
            }
            out.push(QuestEvent::TalkedTo { npc_id: npc });
        }
        out
    }

    /// The current value of everything active objectives are watching.
    /// Positions only count while time is passing, when they are settled.
    fn state_events(&self, advancing: bool) -> Vec<QuestEvent> {
        let area = self.economy.area_id.as_ref().filter(|_| advancing);
        let mut out = Vec::new();
        for (objective, _) in self.active_objectives() {
            match objective {
                QuestObjective::CollectItems { item_id, .. } => out.push(QuestEvent::ItemCount {
                    held: self.held(&item_id),
                    item_id,
                }),
                QuestObjective::CustomFlag { flag, .. } => out.push(QuestEvent::FlagChanged {
                    value: self.economy.flags.get(&flag),
                    flag,
                }),
                QuestObjective::ReachLocation { .. } => {
                    let members = self.party.iter().flat_map(|p| p.members());
                    out.extend(area.into_iter().flat_map(|area_id| {
                        members
                            .clone()
                            .filter(|m| m.hp > 0)
                            .map(|m| QuestEvent::PartyAt {
                                area_id: area_id.clone(),
                                position: m.position,
                            })
                    }));
                }
                QuestObjective::EscortNpc { npc_id, .. } => {
                    out.extend(area.into_iter().flat_map(|area_id| {
                        self.actors
                            .iter()
                            .filter(|a| self.npc_definition(a.uid) == Some(&npc_id))
                            .map(|a| QuestEvent::NpcAt {
                                npc_id: npc_id.clone(),
                                area_id: area_id.clone(),
                                position: a.position,
                            })
                    }));
                }
                QuestObjective::KillMonsters { .. }
                | QuestObjective::TalkToNpc { .. }
                | QuestObjective::DeliverItem { .. } => {}
            }
        }
        out
    }

    /// Feeds this step's occurrences to the quest engine and applies what
    /// changed, including completion rewards.
    pub(crate) fn update_quests(&mut self, advancing: bool, events: &mut Vec<GameEvent>) {
        let mut occurred = std::mem::take(&mut self.quest_events);
        if self.economy.quest_log.entries.values().all(|p| p.completed) {
            return;
        }
        occurred.extend(self.conversation_events(events));
        occurred.extend(self.state_events(advancing));
        for event in occurred {
            let rules = self.rules.clone();
            let updates =
                QuestEngine::new(&rules.quests).record(&mut self.economy.quest_log, &event);
            for update in updates {
                if let Err(error) = self.apply_quest_update(update, events) {
                    events.push(rejected(&error));
                }
            }
        }
    }

    /// Reports a quest log change and grants the rewards of a completion.
    ///
    /// # Errors
    ///
    /// Returns the first reward that could not be granted.
    pub(crate) fn apply_quest_update(
        &mut self,
        update: QuestUpdate,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        match update {
            QuestUpdate::Progressed {
                quest,
                objective,
                count,
            } => {
                let required = self
                    .economy
                    .quest_log
                    .stage(&quest)
                    .and_then(|stage| self.rules.quests.get(&quest)?.stages.get(stage))
                    .and_then(|stage| stage.objectives.get(objective))
                    .map_or(count, QuestObjective::required);
                events.push(GameEvent::Quest(QuestNotice::Progressed {
                    quest_id: quest,
                    objective,
                    count,
                    required,
                }));
                Ok(())
            }
            QuestUpdate::Advanced { quest, stage } => {
                events.push(GameEvent::Quest(QuestNotice::Advanced {
                    quest_id: quest,
                    stage,
                }));
                Ok(())
            }
            QuestUpdate::Completed { quest, rewards } => {
                events.push(GameEvent::Quest(QuestNotice::Completed { quest_id: quest }));
                self.grant_quest_rewards(rewards, events)
            }
        }
    }

    /// Starts a quest offered as a reward. A quest already under way or done
    /// is left as it is.
    fn unlock_quest(
        &mut self,
        quest: &ContentId,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let level = self.lead_level();
        let rules = self.rules.clone();
        match QuestEngine::new(&rules.quests).start(&mut self.economy.quest_log, quest, level) {
            Ok(()) => {
                events.push(GameEvent::Quest(QuestNotice::Started {
                    quest_id: quest.clone(),
                }));
                Ok(())
            }
            Err(QuestError::AlreadyStarted(_)) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn grant_quest_rewards(
        &mut self,
        rewards: Vec<QuestReward>,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let mut first_error = None;
        for reward in rewards {
            let result = match reward {
                QuestReward::Gold(n) => self.give_gold(u64::from(n), events),
                QuestReward::Item { item_id, quantity } => {
                    self.give_items(&item_id, quantity, events)
                }
                QuestReward::SetFlag { flag, value } => {
                    self.economy.flags.set(&flag, value);
                    Ok(())
                }
                QuestReward::Reputation { faction, change } => {
                    self.economy.reputation.change(&faction, change);
                    Ok(())
                }
                QuestReward::Experience(amount) => self.give_experience(amount, events),
                QuestReward::LearnSpell(spell) => self.teach_spell(&spell, false, events),
                QuestReward::UnlockQuest(quest) => self.unlock_quest(&quest, events),
            };
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
#[path = "quests_tests.rs"]
mod tests;
