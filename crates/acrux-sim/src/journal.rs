// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative auto-journal recording, player notes, and quest tracking.

use crate::Simulation;
use crate::simulation::rejected;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::journal::{
    JOURNAL_BODY_MAX_CHARS, JOURNAL_TITLE_MAX_CHARS, JournalCategory, JournalLog,
    sanitize_journal_text,
};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::dialogue::DialogueEvent;
use acrux_protocol::journal::{JournalCommand, JournalEvent};
use acrux_protocol::quest::QuestNotice;

impl Simulation {
    /// Returns the persistent journal log and tracked quest state.
    #[must_use]
    pub const fn journal(&self) -> &JournalLog {
        &self.journal
    }

    /// Returns the currently loaded area identifier, if any.
    #[must_use]
    pub const fn area_id(&self) -> Option<&ContentId> {
        self.economy.area_id.as_ref()
    }

    /// Registers display metadata and indoor/outdoor flags for the current area.
    ///
    /// If the area matches the currently loaded `area_id` and its discovery
    /// entry was recorded with a fallback slug, this updates its title/body or
    /// records it if not yet present.
    pub fn set_area_metadata(
        &mut self,
        area_id: ContentId,
        area_name: String,
        is_indoor: bool,
        level_height_m: f32,
    ) {
        self.area_name = Some(area_name.clone());
        self.area_is_indoor = is_indoor;
        self.area_level_height_m = if level_height_m.is_finite() && level_height_m > 0.1 {
            level_height_m
        } else {
            4.0
        };
        if self.economy.area_id.as_ref() == Some(&area_id) {
            let key = format!("area:{area_id}");
            if let Some(existing) = self
                .journal
                .entries
                .iter_mut()
                .find(|e| e.dedup_key.as_deref() == Some(key.as_str()))
            {
                let clean_title = sanitize_journal_text(&area_name, JOURNAL_TITLE_MAX_CHARS);
                let clean_body = sanitize_journal_text(
                    &format!("Explored {clean_title}."),
                    JOURNAL_BODY_MAX_CHARS,
                );
                if !clean_title.is_empty() {
                    existing.title = clean_title;
                    existing.body = clean_body;
                }
            } else {
                self.journal.record_auto(
                    JournalCategory::Exploration,
                    &area_name,
                    &format!("Explored {area_name}."),
                    Some(area_id),
                    None,
                    self.time,
                    Some(key),
                );
            }
        }
    }

    pub(crate) fn handle_journal(&mut self, command: JournalCommand, events: &mut Vec<GameEvent>) {
        match command {
            JournalCommand::AddNote {
                title,
                body,
                area_id,
            } => {
                match self
                    .journal
                    .add_player_note(&title, &body, area_id, self.time)
                {
                    Ok(entry) => {
                        events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
                    }
                    Err(err) => events.push(rejected(&err.to_string())),
                }
            }
            JournalCommand::EditNote { id, title, body } => {
                match self.journal.edit_player_note(id, &title, &body) {
                    Ok(entry) => {
                        events.push(GameEvent::Journal(JournalEvent::NoteUpdated { entry }));
                    }
                    Err(err) => events.push(rejected(&err.to_string())),
                }
            }
            JournalCommand::DeleteNote { id } => match self.journal.delete_player_note(id) {
                Ok(()) => events.push(GameEvent::Journal(JournalEvent::NoteDeleted { id })),
                Err(err) => events.push(rejected(&err.to_string())),
            },
            JournalCommand::TrackQuest { quest_id } => {
                if let Some(ref qid) = quest_id
                    && self
                        .economy
                        .quest_log
                        .entries
                        .get(qid)
                        .is_none_or(|p| p.completed)
                {
                    events.push(rejected("quest is not active"));
                    return;
                }
                self.journal.set_tracked_quest(quest_id.clone());
                events.push(GameEvent::Journal(JournalEvent::TrackedQuestChanged {
                    quest_id,
                }));
            }
        }
    }

    pub(crate) fn record_area_discovery(
        &mut self,
        area_id: &ContentId,
        events: &mut Vec<GameEvent>,
    ) {
        let display = self
            .area_name
            .clone()
            .unwrap_or_else(|| area_id.as_str().to_string());
        let key = format!("area:{area_id}");
        if let Some(entry) = self.journal.record_auto(
            JournalCategory::Exploration,
            &display,
            &format!("Explored {display}."),
            Some(area_id.clone()),
            None,
            self.time,
            Some(key),
        ) {
            events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
        }
    }

    pub(crate) fn record_quest_started(
        &mut self,
        quest_id: &ContentId,
        events: &mut Vec<GameEvent>,
    ) {
        let Some(quest) = self.rules.quests.get(quest_id) else {
            return;
        };
        let stage_text = quest
            .stages
            .first()
            .map(|s| s.description.as_str())
            .filter(|d| !d.is_empty());
        let body = match (quest.description.is_empty(), stage_text) {
            (false, Some(st)) => format!("{}\n\n{st}", quest.description),
            (false, None) => quest.description.clone(),
            (true, Some(st)) => st.to_string(),
            (true, None) => format!("Started quest: {}.", quest.name),
        };
        let key = format!("quest:{quest_id}:started");
        if let Some(entry) = self.journal.record_auto(
            JournalCategory::Quest,
            &quest.name,
            &body,
            self.economy.area_id.clone(),
            Some(quest_id.clone()),
            self.time,
            Some(key),
        ) {
            events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
        }
    }

    pub(crate) fn record_lore_entry(
        &mut self,
        dedup_key: &str,
        category: JournalCategory,
        title: &str,
        body: &str,
        events: &mut Vec<GameEvent>,
    ) {
        let key = if dedup_key.trim().is_empty() {
            None
        } else {
            Some(dedup_key.trim().to_string())
        };
        if let Some(entry) = self.journal.record_auto(
            category,
            title,
            body,
            self.economy.area_id.clone(),
            None,
            self.time,
            key,
        ) {
            events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
        }
    }

    pub(crate) fn record_journal_hooks(&mut self, events: &mut Vec<GameEvent>) {
        let snapshot = events.clone();
        for event in &snapshot {
            match event {
                GameEvent::Quest(QuestNotice::Started { quest_id }) => {
                    self.record_quest_started(quest_id, events);
                }
                GameEvent::Quest(QuestNotice::Advanced { quest_id, stage }) => {
                    if let Some(quest) = self.rules.quests.get(quest_id)
                        && let Some(stage_def) = quest.stages.get(*stage)
                    {
                        let title = format!("{}: {}", quest.name, stage_def.name);
                        let body = if stage_def.description.is_empty() {
                            stage_def.name.clone()
                        } else {
                            stage_def.description.clone()
                        };
                        let key = format!("quest:{quest_id}:stage:{stage}");
                        if let Some(entry) = self.journal.record_auto(
                            JournalCategory::Quest,
                            &title,
                            &body,
                            self.economy.area_id.clone(),
                            Some(quest_id.clone()),
                            self.time,
                            Some(key),
                        ) {
                            events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
                        }
                    }
                }
                GameEvent::Quest(QuestNotice::Completed { quest_id }) => {
                    if let Some(quest) = self.rules.quests.get(quest_id) {
                        let title = format!("Completed: {}", quest.name);
                        let body = if quest.description.is_empty() {
                            format!("Completed {}.", quest.name)
                        } else {
                            quest.description.clone()
                        };
                        let key = format!("quest:{quest_id}:completed");
                        if let Some(entry) = self.journal.record_auto(
                            JournalCategory::Quest,
                            &title,
                            &body,
                            self.economy.area_id.clone(),
                            Some(quest_id.clone()),
                            self.time,
                            Some(key),
                        ) {
                            events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
                        }
                    }
                    if self.journal.tracked_quest.as_ref() == Some(quest_id) {
                        self.journal.set_tracked_quest(None);
                        events.push(GameEvent::Journal(JournalEvent::TrackedQuestChanged {
                            quest_id: None,
                        }));
                    }
                }
                GameEvent::Interacted {
                    kind: InteractableKind::Npc,
                    target_uid,
                    ..
                } => {
                    self.record_npc_meeting(*target_uid, events);
                }
                GameEvent::Dialogue(DialogueEvent::Started {
                    npc_uid: Some(target_uid),
                    ..
                }) => {
                    self.record_npc_meeting(*target_uid, events);
                }
                _ => {}
            }
        }
    }

    fn record_npc_meeting(&mut self, target_uid: EntityUid, events: &mut Vec<GameEvent>) {
        if let Some(npc_id) = self.npc_definition(target_uid).cloned()
            && let Some(npc) = self.rules.npcs.get(&npc_id)
        {
            let mut roles = Vec::new();
            if npc.features.is_merchant {
                roles.push("merchant");
            }
            if npc.features.is_innkeeper {
                roles.push("innkeeper");
            }
            if npc.features.is_priest {
                roles.push("priest");
            }
            if npc.features.is_trainer {
                roles.push("trainer");
            }
            let role_summary = if roles.is_empty() {
                "resident".to_string()
            } else {
                roles.join(", ")
            };
            let area_label = self
                .area_name
                .clone()
                .or_else(|| {
                    self.economy
                        .area_id
                        .as_ref()
                        .map(|a| a.as_str().to_string())
                })
                .unwrap_or_else(|| "unknown area".to_string());
            let body = if npc.description.is_empty() {
                format!("Met {} ({role_summary}) in {area_label}.", npc.name)
            } else {
                format!(
                    "Met {} ({role_summary}) in {area_label}.\n\n{}",
                    npc.name, npc.description
                )
            };
            let key = format!("npc:{npc_id}");
            if let Some(entry) = self.journal.record_auto(
                JournalCategory::People,
                &npc.name,
                &body,
                self.economy.area_id.clone(),
                None,
                self.time,
                Some(key),
            ) {
                events.push(GameEvent::Journal(JournalEvent::EntryRecorded { entry }));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::actors::ActorSpawn;
    use crate::{FlatGround, SimInteractable};
    use acrux_domain::ai::AiProfile;
    use acrux_domain::dialogue::DialogueAction;
    use acrux_domain::interaction::ActorKind;
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::rules::RulesContent;
    use acrux_domain::types::WorldPos;
    use acrux_protocol::GameCommand;
    use acrux_script::ScriptLibrary;
    use std::path::Path;

    fn test_sim() -> Simulation {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let rules = RulesContent::load_from_dir(&data).expect("rules");
        let def = PartyDefinition::load_from_file(&data.join("characters.ron")).expect("party");
        let mut sim = Simulation::new(11);
        sim.set_rules(rules);
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
            .expect("spawn");
        sim
    }

    #[test]
    fn test_simulation_auto_records_area_quest_and_npc_journal_entries_without_duplicates() {
        let mut sim = test_sim();
        let meadow = ContentId::new("outdoor_meadow").expect("id");
        sim.step(GameCommand::LoadArea {
            area_id: meadow.clone(),
        });
        sim.set_area_metadata(meadow.clone(), "Sunlit Meadow".to_string(), false, 4.0);
        // Reloading the same area should not duplicate the exploration entry.
        sim.step(GameCommand::LoadArea { area_id: meadow });

        let npc_id = sim
            .rules()
            .npcs
            .iter()
            .next()
            .map(|n| n.id.clone())
            .expect("at least one npc");
        let npc_name = sim.rules().npcs.get(&npc_id).expect("npc").name.clone();
        let uid = sim.register_interactable(SimInteractable {
            name: npc_name,
            kind: InteractableKind::Npc,
            position: WorldPos::from_xyz(1.0, 0.0, 0.0),
            radius_m: 3.0,
        });
        sim.register_actor(
            uid,
            ActorSpawn {
                kind: ActorKind::Npc,
                position: WorldPos::from_xyz(1.0, 0.0, 0.0),
                yaw_rad: 0.0,
                profile: AiProfile::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        sim.bind_actor_definition(uid, ActorKind::Npc, &npc_id);
        sim.step(GameCommand::Interact { target_uid: uid });
        sim.step(GameCommand::Interact { target_uid: uid });

        let quest_id = ContentId::new("goblin_trouble").expect("id");
        let mut events = Vec::new();
        sim.apply_dialogue_action(&DialogueAction::StartQuest(quest_id.clone()), &mut events)
            .expect("start quest");
        sim.record_journal_hooks(&mut events);
        sim.step(GameCommand::Journal(JournalCommand::TrackQuest {
            quest_id: Some(quest_id.clone()),
        }));
        assert_eq!(sim.journal().tracked_quest, Some(quest_id.clone()));

        // Advance stage 0 -> stage 1, then complete stage 1; tracked_quest must auto-clear.
        events.clear();
        sim.apply_dialogue_action(
            &DialogueAction::CompleteQuestStage {
                quest_id: quest_id.clone(),
                stage: 0,
            },
            &mut events,
        )
        .expect("advance quest");
        sim.record_journal_hooks(&mut events);

        events.clear();
        sim.apply_dialogue_action(
            &DialogueAction::CompleteQuestStage {
                quest_id: quest_id.clone(),
                stage: 1,
            },
            &mut events,
        )
        .expect("complete quest");
        sim.record_journal_hooks(&mut events);
        assert_eq!(sim.journal().tracked_quest, None);

        // DialogueEvent::Started for a second NPC also records a People entry.
        let second_npc = sim.rules().npcs.iter().nth(1).map(|n| n.id.clone());
        if let Some(second_npc) = second_npc {
            let uid2 = sim.register_interactable(SimInteractable {
                name: second_npc.as_str().to_string(),
                kind: InteractableKind::Npc,
                position: WorldPos::from_xyz(2.0, 0.0, 0.0),
                radius_m: 3.0,
            });
            sim.bind_actor_definition(uid2, ActorKind::Npc, &second_npc);
            let mut dlg_events = vec![GameEvent::Dialogue(DialogueEvent::Started {
                tree_id: ContentId::new("elder_greeting").expect("id"),
                speaker_name: "NPC".to_string(),
                npc_uid: Some(uid2),
            })];
            sim.record_journal_hooks(&mut dlg_events);
            assert!(
                sim.journal()
                    .entries
                    .iter()
                    .any(|e| e.dedup_key.as_deref() == Some(&format!("npc:{second_npc}")))
            );
        }

        let categories: Vec<JournalCategory> =
            sim.journal().entries.iter().map(|e| e.category).collect();
        assert_eq!(
            categories
                .iter()
                .filter(|c| **c == JournalCategory::Exploration)
                .count(),
            1
        );
        assert!(
            categories
                .iter()
                .filter(|c| **c == JournalCategory::People)
                .count()
                >= 1
        );
        assert_eq!(
            categories
                .iter()
                .filter(|c| **c == JournalCategory::Quest)
                .count(),
            3
        );
    }

    #[test]
    fn test_simulation_dialogue_and_script_hooks_add_journal_entry_and_reveal_map() {
        let mut sim = test_sim();
        let meadow = ContentId::new("outdoor_meadow").expect("id");
        let mut lib = ScriptLibrary::new();
        let lore_script = ContentId::new("lore_hook").expect("id");
        lib.compile(
            lore_script.clone(),
            r#"
            fn on_area_enter(ctx, ev) {
                ctx.add_journal_entry("script_clue", "lore", "Ancient Rune", "Carved in stone.");
                ctx.reveal_map("outdoor_meadow", 40.0, 40.0, 0, 6.0);
            }
            "#,
        )
        .expect("compile script");
        sim.set_script_library(lib);
        let bindings = acrux_domain::scripting::ScriptBindings::new([(
            acrux_domain::scripting::ScriptHook::OnAreaEnter,
            lore_script,
        )]);
        sim.bind_scripts(crate::ScriptSubject::Area(meadow.clone()), bindings);

        // Execute the Rhai script end-to-end via OnAreaEnter.
        sim.step(GameCommand::LoadArea {
            area_id: meadow.clone(),
        });

        let mut events = Vec::new();
        sim.apply_dialogue_action(
            &DialogueAction::AddJournalEntry {
                id: "dlg_clue".to_string(),
                category: JournalCategory::Lore,
                title: "Elder's Secret".to_string(),
                body: "Look beneath the old oak.".to_string(),
            },
            &mut events,
        )
        .expect("dialogue lore");
        sim.apply_dialogue_action(
            &DialogueAction::RevealAreaMap {
                area_id: meadow.clone(),
                center: [20.0, 20.0],
                floor_level: 0,
                radius_m: 6.0,
            },
            &mut events,
        )
        .expect("dialogue reveal");

        assert!(
            sim.journal()
                .entries
                .iter()
                .any(|e| e.title == "Elder's Secret")
        );
        assert!(
            sim.journal()
                .entries
                .iter()
                .any(|e| e.title == "Ancient Rune")
        );
        assert!(sim.automap().is_explored(&meadow, 0, 20.0, 20.0));
        assert!(sim.automap().is_explored(&meadow, 0, 40.0, 40.0));
    }
}
