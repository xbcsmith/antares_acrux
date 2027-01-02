// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure view-model builders for the Auto Journal screen.

use acrux_domain::journal::{JournalCategory, JournalLog};
use acrux_domain::quest::{QuestLog, QuestObjective, QuestReward};
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{Calendar, ContentId, EntityUid, GameTime};

/// Top-level tab on the Journal screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JournalTab {
    /// Active and completed quests.
    #[default]
    Quests,
    /// Auto-recorded exploration, people, quest, and lore chronicle.
    Chronicle,
    /// Player-authored personal notes.
    Notes,
}

/// Filter for the Quests tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuestFilter {
    /// Currently active quests.
    #[default]
    Active,
    /// Completed quests.
    Completed,
}

/// Category filter for the Chronicle tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChronicleFilter {
    /// All non-note chronicle entries.
    #[default]
    All,
    /// Area discovery entries.
    Exploration,
    /// First-meeting NPC entries.
    People,
    /// Script- or dialogue-granted lore clues.
    Lore,
}

/// One objective checklist row in a quest detail view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalObjectiveRow {
    /// Human-readable objective description and progress count.
    pub label: String,
    /// Whether the objective has reached its required count.
    pub completed: bool,
}

/// Summary row for a quest in the left-hand quest list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalQuestRow {
    /// Quest content identifier.
    pub quest_id: ContentId,
    /// Quest display name.
    pub name: String,
    /// Current or final stage name.
    pub stage_name: String,
    /// Whether this is a main-story quest.
    pub main_quest: bool,
    /// Whether the quest has been completed.
    pub completed: bool,
    /// Whether this quest is currently tracked.
    pub tracked: bool,
}

/// Full detail view for the selected quest.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalQuestDetail {
    /// Quest content identifier.
    pub quest_id: ContentId,
    /// Quest display name.
    pub name: String,
    /// Whether this is a main-story quest.
    pub main_quest: bool,
    /// Whether the quest has been completed.
    pub completed: bool,
    /// Whether this quest is currently tracked.
    pub tracked: bool,
    /// Authored quest summary.
    pub summary: String,
    /// `(stage_name, stage_description)` for stages reached so far.
    pub stage_descriptions: Vec<(String, String)>,
    /// Objectives of the current stage.
    pub objectives: Vec<JournalObjectiveRow>,
    /// Formatted completion rewards.
    pub rewards: Vec<String>,
    /// Optional map target `(area_id, [x, z])` for the `"Show on Map"` button.
    pub objective_map_target: Option<(ContentId, [f32; 2])>,
}

/// Display row for a chronicle entry or player note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntryRow {
    /// Unique entry identifier.
    pub id: EntityUid,
    /// Entry category.
    pub category: JournalCategory,
    /// Display title.
    pub title: String,
    /// Entry body text.
    pub body: String,
    /// Optional area identifier.
    pub area_id: Option<ContentId>,
    /// Formatted in-game date/time stamp.
    pub date_stamp: String,
}

/// Formats an in-game timestamp using the campaign calendar.
#[must_use]
pub fn format_game_date(time: GameTime, calendar: &Calendar) -> String {
    let date = time.date(calendar);
    let month = calendar.month_name(date.month);
    format!(
        "Y{} {month} D{} {:02}:{:02}",
        date.year, date.day, time.hour, time.minute
    )
}

/// Formats a [`QuestObjective`] with its current progress count.
#[must_use]
pub fn format_objective(
    objective: &QuestObjective,
    count: u32,
    rules: &RulesContent,
    area_names: &std::collections::BTreeMap<ContentId, String>,
) -> String {
    let req = objective.required();
    match objective {
        QuestObjective::KillMonsters { monster_id, .. } => {
            let name = rules
                .monsters
                .get(monster_id)
                .map_or(monster_id.as_str(), |m| m.name.as_str());
            format!("Slay {name} ({count} / {req})")
        }
        QuestObjective::CollectItems { item_id, .. } => {
            let name = rules
                .items
                .get(item_id)
                .map_or(item_id.as_str(), |i| i.name.as_str());
            format!("Collect {name} ({count} / {req})")
        }
        QuestObjective::ReachLocation { area_id, .. } => {
            let area = area_names
                .get(area_id)
                .map_or(area_id.as_str(), String::as_str);
            format!("Reach location in {area}")
        }
        QuestObjective::TalkToNpc { npc_id } => {
            let name = rules
                .npcs
                .get(npc_id)
                .map_or(npc_id.as_str(), |n| n.name.as_str());
            format!("Speak with {name}")
        }
        QuestObjective::DeliverItem {
            item_id, npc_id, ..
        } => {
            let item = rules
                .items
                .get(item_id)
                .map_or(item_id.as_str(), |i| i.name.as_str());
            let npc = rules
                .npcs
                .get(npc_id)
                .map_or(npc_id.as_str(), |n| n.name.as_str());
            format!("Deliver {item} to {npc} ({count} / {req})")
        }
        QuestObjective::EscortNpc {
            npc_id, area_id, ..
        } => {
            let npc = rules
                .npcs
                .get(npc_id)
                .map_or(npc_id.as_str(), |n| n.name.as_str());
            let area = area_names
                .get(area_id)
                .map_or(area_id.as_str(), String::as_str);
            format!("Escort {npc} to {area}")
        }
        QuestObjective::CustomFlag { flag, .. } => format!("Complete objective: {flag}"),
    }
}

fn format_reward(reward: &QuestReward, rules: &RulesContent) -> String {
    match reward {
        QuestReward::Experience(xp) => format!("{xp} XP"),
        QuestReward::Gold(g) => format!("{g} Gold"),
        QuestReward::Item { item_id, quantity } => {
            let name = rules
                .items
                .get(item_id)
                .map_or(item_id.as_str(), |i| i.name.as_str());
            if *quantity > 1 {
                format!("{quantity}x {name}")
            } else {
                name.to_string()
            }
        }
        QuestReward::UnlockQuest(q) => {
            let name = rules.quests.get(q).map_or(q.as_str(), |d| d.name.as_str());
            format!("Unlocks quest: {name}")
        }
        QuestReward::SetFlag { flag, .. } => format!("Story event: {flag}"),
        QuestReward::Reputation { faction, change } => {
            format!("Reputation ({faction}): {change:+}")
        }
        QuestReward::LearnSpell(s) => {
            let name = rules.spells.get(s).map_or(s.as_str(), |d| d.name.as_str());
            format!("Learn spell: {name}")
        }
    }
}

fn matches_search(needle_lower: &str, haystack: &str) -> bool {
    needle_lower.is_empty() || haystack.to_ascii_lowercase().contains(needle_lower)
}

/// Builds the filtered list of quest rows for the Quests tab.
#[must_use]
pub fn quest_rows(
    quest_log: &QuestLog,
    journal: &JournalLog,
    rules: &RulesContent,
    filter: QuestFilter,
    search: &str,
) -> Vec<JournalQuestRow> {
    let needle = search.trim().to_ascii_lowercase();
    let mut rows: Vec<JournalQuestRow> = quest_log
        .entries
        .iter()
        .filter(|(_, progress)| match filter {
            QuestFilter::Active => !progress.completed,
            QuestFilter::Completed => progress.completed,
        })
        .filter_map(|(id, progress)| {
            let quest = rules.quests.get(id)?;
            if !matches_search(&needle, &quest.name) && !matches_search(&needle, &quest.description)
            {
                return None;
            }
            let stage_name = if progress.completed {
                "Completed".to_string()
            } else {
                quest
                    .stages
                    .get(progress.stage)
                    .map_or_else(|| "Active".to_string(), |s| s.name.clone())
            };
            Some(JournalQuestRow {
                quest_id: id.clone(),
                name: quest.name.clone(),
                stage_name,
                main_quest: quest.main_quest,
                completed: progress.completed,
                tracked: journal.tracked_quest.as_ref() == Some(id),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.tracked
            .cmp(&a.tracked)
            .then_with(|| b.main_quest.cmp(&a.main_quest))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

/// Builds the detail view for a selected quest.
#[must_use]
pub fn quest_detail(
    quest_id: &ContentId,
    quest_log: &QuestLog,
    journal: &JournalLog,
    rules: &RulesContent,
    area_names: &std::collections::BTreeMap<ContentId, String>,
) -> Option<JournalQuestDetail> {
    let progress = quest_log.entries.get(quest_id)?;
    let quest = rules.quests.get(quest_id)?;
    let max_stage = if progress.completed {
        quest.stages.len()
    } else {
        (progress.stage + 1).min(quest.stages.len())
    };
    let stage_descriptions = quest
        .stages
        .iter()
        .take(max_stage)
        .map(|s| (s.name.clone(), s.description.clone()))
        .collect();

    let mut objectives = Vec::new();
    let mut objective_map_target = None;
    if !progress.completed
        && let Some(stage) = quest.stages.get(progress.stage)
    {
        for (idx, obj) in stage.objectives.iter().enumerate() {
            let count = progress.counts.get(idx).copied().unwrap_or(0);
            let completed = count >= obj.required();
            if objective_map_target.is_none() && !completed {
                match obj {
                    QuestObjective::ReachLocation {
                        area_id, position, ..
                    }
                    | QuestObjective::EscortNpc {
                        area_id, position, ..
                    } => {
                        objective_map_target =
                            Some((area_id.clone(), [position.x(), position.z()]));
                    }
                    _ => {}
                }
            }
            objectives.push(JournalObjectiveRow {
                label: format_objective(obj, count, rules, area_names),
                completed,
            });
        }
    }

    let rewards = quest
        .rewards
        .iter()
        .map(|r| format_reward(r, rules))
        .collect();

    Some(JournalQuestDetail {
        quest_id: quest_id.clone(),
        name: quest.name.clone(),
        main_quest: quest.main_quest,
        completed: progress.completed,
        tracked: journal.tracked_quest.as_ref() == Some(quest_id),
        summary: quest.description.clone(),
        stage_descriptions,
        objectives,
        rewards,
        objective_map_target,
    })
}

/// Builds the filtered list of chronicle entries (excluding player notes).
#[must_use]
pub fn chronicle_rows(
    journal: &JournalLog,
    rules: &RulesContent,
    filter: ChronicleFilter,
    search: &str,
) -> Vec<JournalEntryRow> {
    let needle = search.trim().to_ascii_lowercase();
    let calendar = &rules.levels.system.time.calendar;
    journal
        .entries
        .iter()
        .rev()
        .filter(|e| e.category != JournalCategory::PlayerNote)
        .filter(|e| match filter {
            ChronicleFilter::All => true,
            ChronicleFilter::Exploration => e.category == JournalCategory::Exploration,
            ChronicleFilter::People => e.category == JournalCategory::People,
            ChronicleFilter::Lore => e.category == JournalCategory::Lore,
        })
        .filter(|e| matches_search(&needle, &e.title) || matches_search(&needle, &e.body))
        .map(|e| JournalEntryRow {
            id: e.id,
            category: e.category,
            title: e.title.clone(),
            body: e.body.clone(),
            area_id: e.area_id.clone(),
            date_stamp: format_game_date(e.recorded_at, calendar),
        })
        .collect()
}

/// Builds the filtered list of player-authored notes.
#[must_use]
pub fn note_rows(journal: &JournalLog, rules: &RulesContent, search: &str) -> Vec<JournalEntryRow> {
    let needle = search.trim().to_ascii_lowercase();
    let calendar = &rules.levels.system.time.calendar;
    journal
        .entries
        .iter()
        .rev()
        .filter(|e| e.category == JournalCategory::PlayerNote)
        .filter(|e| matches_search(&needle, &e.title) || matches_search(&needle, &e.body))
        .map(|e| JournalEntryRow {
            id: e.id,
            category: e.category,
            title: e.title.clone(),
            body: e.body.clone(),
            area_id: e.area_id.clone(),
            date_stamp: format_game_date(e.recorded_at, calendar),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use acrux_domain::quest::{QuestDatabase, QuestProgress};

    #[test]
    fn test_journal_view_formats_active_completed_quests_and_filters_search() {
        let mut rules = RulesContent::default();
        let q1 = ContentId::new("goblin_trouble").expect("id");
        let q2 = ContentId::new("crypt_secrets").expect("id");
        let meadow = ContentId::new("outdoor_meadow").expect("id");

        rules.quests = QuestDatabase::from_ron_str(
            r#"[
                (
                    id: "goblin_trouble",
                    name: "Goblin Trouble",
                    description: "Clear the goblins.",
                    main_quest: true,
                    rewards: [Gold(25)],
                    stages: [(
                        name: "Hunt",
                        description: "Defeat two raiders.",
                        objectives: [
                            KillMonsters(monster_id: "goblin", quantity: 2),
                            ReachLocation(area_id: "outdoor_meadow", position: ((12.0, 0.0, -8.0)), radius_m: 4.0),
                        ],
                    )],
                ),
                (
                    id: "crypt_secrets",
                    name: "Crypt Secrets",
                    description: "Explore the crypt.",
                    stages: [(
                        name: "Enter",
                        description: "Go inside.",
                        objectives: [CustomFlag(flag: "entered", value: true)],
                    )],
                ),
            ]"#,
        )
        .expect("quests");

        let mut quest_log = QuestLog::default();
        quest_log.entries.insert(
            q1.clone(),
            QuestProgress {
                stage: 0,
                counts: vec![1, 0],
                completed: false,
            },
        );
        quest_log.entries.insert(
            q2.clone(),
            QuestProgress {
                stage: 0,
                counts: vec![1],
                completed: true,
            },
        );

        let mut journal = JournalLog::default();
        journal.set_tracked_quest(Some(q1.clone()));
        journal.record_auto(
            JournalCategory::Lore,
            "Rune Tablet",
            "Mentions a hidden door.",
            Some(meadow.clone()),
            None,
            GameTime {
                day: 1,
                hour: 10,
                minute: 32,
                second: 0,
            },
            Some("lore:1".to_string()),
        );

        let active = quest_rows(&quest_log, &journal, &rules, QuestFilter::Active, "");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].quest_id, q1);
        assert!(active[0].tracked);

        let completed = quest_rows(
            &quest_log,
            &journal,
            &rules,
            QuestFilter::Completed,
            "crypt",
        );
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].quest_id, q2);

        let mut area_names = std::collections::BTreeMap::new();
        area_names.insert(meadow.clone(), "Sunlit Meadow".to_string());
        let detail = quest_detail(&q1, &quest_log, &journal, &rules, &area_names).expect("detail");
        assert_eq!(detail.objectives[0].label, "Slay goblin (1 / 2)");
        assert_eq!(
            detail.objectives[1].label,
            "Reach location in Sunlit Meadow"
        );
        assert_eq!(detail.objective_map_target, Some((meadow, [12.0, -8.0])));

        let lore = chronicle_rows(&journal, &rules, ChronicleFilter::Lore, "hidden");
        assert_eq!(lore.len(), 1);
        assert_eq!(lore[0].title, "Rune Tablet");
        assert!(chronicle_rows(&journal, &rules, ChronicleFilter::People, "").is_empty());
    }
}
