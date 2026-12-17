// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Quest definitions (`data/quests.ron`), the serializable quest log, and the
//! engine that advances it from world events.

use crate::types::{ContentId, WorldPos};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors from loading quests or changing quest state.
#[derive(Error, Debug)]
pub enum QuestError {
    /// No quest with this identifier.
    #[error("Unknown quest '{0}'")]
    Unknown(ContentId),
    /// Two definitions share an identifier.
    #[error("Duplicate quest '{0}'")]
    Duplicate(ContentId),
    /// A definition has no stage, an empty stage, or an invalid objective.
    #[error("Invalid quest '{id}': {reason}")]
    Invalid {
        /// Offending quest.
        id: ContentId,
        /// What is wrong.
        reason: String,
    },
    /// The quest is active, or completed and not repeatable.
    #[error("Quest '{0}' cannot be started again")]
    AlreadyStarted(ContentId),
    /// A prerequisite quest is not completed.
    #[error("Quest '{quest}' requires '{requires}'")]
    MissingPrerequisite {
        /// Quest being started.
        quest: ContentId,
        /// Unfinished prerequisite.
        requires: ContentId,
    },
    /// The party level is outside the quest's range.
    #[error("Quest '{0}' is not available at level {1}")]
    Level(ContentId, u32),
    /// The quest is not currently active at the expected stage.
    #[error("Quest '{0}' is not active at that stage")]
    NotAtStage(ContentId),
    /// The RON text did not parse.
    #[error("Failed to parse quests: {0}")]
    Parse(#[from] ron::error::SpannedError),
}

/// Something a stage asks the party to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QuestObjective {
    /// Kill monsters of one kind.
    KillMonsters {
        /// Monster definition.
        monster_id: ContentId,
        /// Number required.
        quantity: u32,
    },
    /// Hold a number of an item.
    CollectItems {
        /// Item definition.
        item_id: ContentId,
        /// Number required.
        quantity: u32,
    },
    /// Walk within a radius of a point (horizontal distance).
    ReachLocation {
        /// Area containing the point.
        area_id: ContentId,
        /// Target point in meters.
        position: WorldPos,
        /// Acceptance radius in meters.
        radius_m: f32,
    },
    /// Speak with an NPC.
    TalkToNpc {
        /// NPC definition.
        npc_id: ContentId,
    },
    /// Hand items to an NPC.
    DeliverItem {
        /// Item definition.
        item_id: ContentId,
        /// Recipient.
        npc_id: ContentId,
        /// Number required.
        quantity: u32,
    },
    /// Bring an NPC within a radius of a point.
    EscortNpc {
        /// Escorted NPC.
        npc_id: ContentId,
        /// Destination area.
        area_id: ContentId,
        /// Destination in meters.
        position: WorldPos,
        /// Acceptance radius in meters.
        radius_m: f32,
    },
    /// A story flag has a value.
    CustomFlag {
        /// Flag name.
        flag: String,
        /// Required value.
        value: bool,
    },
}

/// A world occurrence that may progress objectives.
#[derive(Debug, Clone, PartialEq)]
pub enum QuestEvent {
    /// A monster died.
    MonsterKilled {
        /// Monster definition.
        monster_id: ContentId,
    },
    /// The party now holds `held` of an item.
    ItemCount {
        /// Item definition.
        item_id: ContentId,
        /// Total currently held.
        held: u32,
    },
    /// A party member stands at a point.
    PartyAt {
        /// Current area.
        area_id: ContentId,
        /// Member position.
        position: WorldPos,
    },
    /// The party spoke with an NPC.
    TalkedTo {
        /// NPC definition.
        npc_id: ContentId,
    },
    /// Items were handed to an NPC.
    Delivered {
        /// Item definition.
        item_id: ContentId,
        /// Recipient.
        npc_id: ContentId,
        /// Number handed over.
        quantity: u32,
    },
    /// An escorted NPC stands at a point.
    NpcAt {
        /// NPC definition.
        npc_id: ContentId,
        /// Current area.
        area_id: ContentId,
        /// NPC position.
        position: WorldPos,
    },
    /// A story flag changed.
    FlagChanged {
        /// Flag name.
        flag: String,
        /// New value.
        value: bool,
    },
}

impl QuestObjective {
    /// Count needed for the objective to be met.
    #[must_use]
    pub const fn required(&self) -> u32 {
        match self {
            Self::KillMonsters { quantity, .. }
            | Self::CollectItems { quantity, .. }
            | Self::DeliverItem { quantity, .. } => *quantity,
            _ => 1,
        }
    }

    /// The new progress count after `event`, starting from `current`.
    #[must_use]
    pub fn progress_after(&self, current: u32, event: &QuestEvent) -> u32 {
        use {QuestEvent as E, QuestObjective as O};
        let next = match (self, event) {
            (O::KillMonsters { monster_id, .. }, E::MonsterKilled { monster_id: got })
                if monster_id == got =>
            {
                current.saturating_add(1)
            }
            (O::CollectItems { item_id, .. }, E::ItemCount { item_id: got, held })
                if item_id == got =>
            {
                *held
            }
            (
                O::ReachLocation {
                    area_id,
                    position,
                    radius_m,
                },
                E::PartyAt {
                    area_id: area,
                    position: at,
                },
            ) if area_id == area && position.distance_xz(*at) <= *radius_m => 1,
            (O::TalkToNpc { npc_id }, E::TalkedTo { npc_id: got }) if npc_id == got => 1,
            (
                O::DeliverItem {
                    item_id, npc_id, ..
                },
                E::Delivered {
                    item_id: item,
                    npc_id: npc,
                    quantity,
                },
            ) if item_id == item && npc_id == npc => current.saturating_add(*quantity),
            (
                O::EscortNpc {
                    npc_id,
                    area_id,
                    position,
                    radius_m,
                },
                E::NpcAt {
                    npc_id: npc,
                    area_id: area,
                    position: at,
                },
            ) if npc_id == npc && area_id == area && position.distance_xz(*at) <= *radius_m => 1,
            (
                O::CustomFlag { flag, value },
                E::FlagChanged {
                    flag: got,
                    value: v,
                },
            ) if flag == got => u32::from(value == v),
            _ => current,
        };
        next.min(self.required())
    }
}

/// Granted when a quest completes; the caller applies each one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestReward {
    /// Party experience.
    Experience(u32),
    /// Shared gold.
    Gold(u32),
    /// Items.
    Item {
        /// Item definition.
        item_id: ContentId,
        /// Count.
        quantity: u32,
    },
    /// Starts another quest.
    UnlockQuest(ContentId),
    /// Sets a story flag.
    SetFlag {
        /// Flag name.
        flag: String,
        /// New value.
        value: bool,
    },
    /// Changes faction standing.
    Reputation {
        /// Faction.
        faction: ContentId,
        /// Signed change.
        change: i16,
    },
    /// Teaches a spell.
    LearnSpell(ContentId),
}

fn default_true() -> bool {
    true
}

/// One step of a quest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestStage {
    /// Short title.
    pub name: String,
    /// Journal text.
    #[serde(default)]
    pub description: String,
    /// Objectives of this stage.
    pub objectives: Vec<QuestObjective>,
    /// All objectives are needed, otherwise any one.
    #[serde(default = "default_true")]
    pub require_all: bool,
}

/// An authored quest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quest {
    /// Identifier.
    pub id: ContentId,
    /// Title.
    pub name: String,
    /// Journal summary.
    #[serde(default)]
    pub description: String,
    /// Stages in order.
    pub stages: Vec<QuestStage>,
    /// Completion rewards.
    #[serde(default)]
    pub rewards: Vec<QuestReward>,
    /// Lowest party level.
    #[serde(default)]
    pub min_level: u32,
    /// Highest party level.
    #[serde(default)]
    pub max_level: Option<u32>,
    /// Quests that must be completed first.
    #[serde(default)]
    pub required_quests: Vec<ContentId>,
    /// May be started again after completion.
    #[serde(default)]
    pub repeatable: bool,
    /// Part of the main story.
    #[serde(default)]
    pub main_quest: bool,
}

impl Quest {
    fn validate(&self) -> Result<(), QuestError> {
        let invalid = |reason: &str| QuestError::Invalid {
            id: self.id.clone(),
            reason: reason.to_owned(),
        };
        if self.stages.is_empty() {
            return Err(invalid("no stages"));
        }
        for stage in &self.stages {
            if stage.objectives.is_empty() {
                return Err(invalid("a stage has no objectives"));
            }
            for objective in &stage.objectives {
                if objective.required() == 0 {
                    return Err(invalid("an objective requires zero"));
                }
                if let QuestObjective::ReachLocation { radius_m, .. }
                | QuestObjective::EscortNpc { radius_m, .. } = objective
                    && !(radius_m.is_finite() && *radius_m > 0.0)
                {
                    return Err(invalid("radius_m must be positive"));
                }
            }
        }
        Ok(())
    }
}

/// All quest definitions of a campaign.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuestDatabase {
    quests: BTreeMap<ContentId, Quest>,
}

impl QuestDatabase {
    /// Parses a RON list of quests and checks stages and prerequisites.
    ///
    /// # Errors
    ///
    /// Returns [`QuestError`] on parse, duplicate, or validation failure.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::quest::QuestDatabase;
    ///
    /// let db = QuestDatabase::from_ron_str("[]")?;
    /// assert_eq!(db.iter().count(), 0);
    /// # Ok::<(), acrux_domain::quest::QuestError>(())
    /// ```
    pub fn from_ron_str(text: &str) -> Result<Self, QuestError> {
        let list: Vec<Quest> = ron::from_str(text)?;
        let mut quests = BTreeMap::new();
        for quest in list {
            quest.validate()?;
            let id = quest.id.clone();
            if quests.insert(id.clone(), quest).is_some() {
                return Err(QuestError::Duplicate(id));
            }
        }
        for quest in quests.values() {
            if let Some(missing) = quest
                .required_quests
                .iter()
                .find(|required| !quests.contains_key(*required))
            {
                return Err(QuestError::Unknown(missing.clone()));
            }
        }
        Ok(Self { quests })
    }

    /// Looks up a quest.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&Quest> {
        self.quests.get(id)
    }

    /// Quests in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &Quest> {
        self.quests.values()
    }
}

/// Saved progress of one started quest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestProgress {
    /// Zero-based current stage.
    pub stage: usize,
    /// Counts per objective of the current stage.
    pub counts: Vec<u32>,
    /// All stages are done.
    pub completed: bool,
}

/// Every quest the party has started.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestLog {
    /// Progress keyed by quest identifier.
    pub entries: BTreeMap<ContentId, QuestProgress>,
}

impl QuestLog {
    /// Whether the quest is started and unfinished.
    #[must_use]
    pub fn is_active(&self, id: &ContentId) -> bool {
        self.entries.get(id).is_some_and(|p| !p.completed)
    }

    /// Whether the quest has been completed.
    #[must_use]
    pub fn is_completed(&self, id: &ContentId) -> bool {
        self.entries.get(id).is_some_and(|p| p.completed)
    }

    /// Zero-based stage of an active quest.
    #[must_use]
    pub fn stage(&self, id: &ContentId) -> Option<usize> {
        self.entries
            .get(id)
            .filter(|p| !p.completed)
            .map(|p| p.stage)
    }
}

/// A change the engine made to the log.
#[derive(Debug, Clone, PartialEq)]
pub enum QuestUpdate {
    /// An objective count changed.
    Progressed {
        /// Quest.
        quest: ContentId,
        /// Objective index in the stage.
        objective: usize,
        /// New count.
        count: u32,
    },
    /// The quest moved to a new zero-based stage.
    Advanced {
        /// Quest.
        quest: ContentId,
        /// New stage.
        stage: usize,
    },
    /// The quest finished; apply the rewards.
    Completed {
        /// Quest.
        quest: ContentId,
        /// Rewards to grant.
        rewards: Vec<QuestReward>,
    },
}

/// Applies quest rules to a [`QuestLog`].
#[derive(Debug, Clone, Copy)]
pub struct QuestEngine<'a> {
    database: &'a QuestDatabase,
}

impl<'a> QuestEngine<'a> {
    /// Creates an engine over `database`.
    #[must_use]
    pub const fn new(database: &'a QuestDatabase) -> Self {
        Self { database }
    }

    fn quest(&self, id: &ContentId) -> Result<&'a Quest, QuestError> {
        self.database
            .get(id)
            .ok_or_else(|| QuestError::Unknown(id.clone()))
    }

    /// Starts a quest for a party of the given level.
    ///
    /// # Errors
    ///
    /// Returns [`QuestError`] if the quest is unknown, already started, locked
    /// by a prerequisite, or outside the level range.
    pub fn start(&self, log: &mut QuestLog, id: &ContentId, level: u32) -> Result<(), QuestError> {
        let quest = self.quest(id)?;
        if log.is_active(id) || (log.is_completed(id) && !quest.repeatable) {
            return Err(QuestError::AlreadyStarted(id.clone()));
        }
        if let Some(requires) = quest.required_quests.iter().find(|r| !log.is_completed(r)) {
            return Err(QuestError::MissingPrerequisite {
                quest: id.clone(),
                requires: requires.clone(),
            });
        }
        if level < quest.min_level || quest.max_level.is_some_and(|max| level > max) {
            return Err(QuestError::Level(id.clone(), level));
        }
        let objectives = quest.stages.first().map_or(0, |s| s.objectives.len());
        log.entries.insert(
            id.clone(),
            QuestProgress {
                stage: 0,
                counts: vec![0; objectives],
                completed: false,
            },
        );
        Ok(())
    }

    /// Finishes `stage` regardless of its objectives (dialogue and scripts).
    ///
    /// # Errors
    ///
    /// Returns [`QuestError::NotAtStage`] if the quest is not active there.
    pub fn complete_stage(
        &self,
        log: &mut QuestLog,
        id: &ContentId,
        stage: usize,
    ) -> Result<QuestUpdate, QuestError> {
        let quest = self.quest(id)?;
        let progress = log
            .entries
            .get_mut(id)
            .filter(|p| !p.completed && p.stage == stage)
            .ok_or_else(|| QuestError::NotAtStage(id.clone()))?;
        Ok(advance(quest, progress))
    }

    /// Feeds one world event to every active quest. An event progresses at most
    /// the stage that was current when it arrived.
    pub fn record(&self, log: &mut QuestLog, event: &QuestEvent) -> Vec<QuestUpdate> {
        let mut updates = Vec::new();
        for (id, progress) in log.entries.iter_mut().filter(|(_, p)| !p.completed) {
            let Some(quest) = self.database.get(id) else {
                continue;
            };
            let Some(stage) = quest.stages.get(progress.stage) else {
                continue;
            };
            progress.counts.resize(stage.objectives.len(), 0);
            let mut met = 0;
            for (index, (objective, count)) in stage
                .objectives
                .iter()
                .zip(progress.counts.iter_mut())
                .enumerate()
            {
                let next = objective.progress_after(*count, event);
                if next != *count {
                    *count = next;
                    updates.push(QuestUpdate::Progressed {
                        quest: id.clone(),
                        objective: index,
                        count: next,
                    });
                }
                met += usize::from(*count >= objective.required());
            }
            let needed = if stage.require_all {
                stage.objectives.len()
            } else {
                1
            };
            if met >= needed {
                updates.push(advance(quest, progress));
            }
        }
        updates
    }
}

fn advance(quest: &Quest, progress: &mut QuestProgress) -> QuestUpdate {
    let next = progress.stage + 1;
    match quest.stages.get(next) {
        Some(stage) => {
            progress.stage = next;
            progress.counts = vec![0; stage.objectives.len()];
            QuestUpdate::Advanced {
                quest: quest.id.clone(),
                stage: next,
            }
        }
        None => {
            progress.completed = true;
            QuestUpdate::Completed {
                quest: quest.id.clone(),
                rewards: quest.rewards.clone(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quest_engine_fixture_quest_progresses_to_completion()
    -> Result<(), Box<dyn std::error::Error>> {
        let db = QuestDatabase::from_ron_str(include_str!(
            "../../../data/test_campaign/data/quests.ron"
        ))?;
        let engine = QuestEngine::new(&db);
        let mut log = QuestLog::default();
        let id = ContentId::new;
        let (first, second) = (id("goblin_trouble")?, id("crypt_secrets")?);
        let (goblin, meadow) = (id("goblin")?, id("outdoor_meadow")?);

        assert!(matches!(
            engine.start(&mut log, &second, 1),
            Err(QuestError::MissingPrerequisite { .. })
        ));
        engine.start(&mut log, &first, 1)?;
        let kill = QuestEvent::MonsterKilled { monster_id: goblin };
        engine.record(&mut log, &kill);
        assert_eq!(log.stage(&first), Some(0), "one of two goblins");
        engine.record(&mut log, &kill);
        assert_eq!(log.stage(&first), Some(1));

        let far = QuestEvent::PartyAt {
            area_id: meadow.clone(),
            position: WorldPos::from_xyz(50.0, 0.0, 0.0),
        };
        assert!(engine.record(&mut log, &far).is_empty());
        let near = QuestEvent::PartyAt {
            area_id: meadow,
            position: WorldPos::from_xyz(11.0, 3.0, 4.0),
        };
        let updates = engine.record(&mut log, &near);
        assert!(matches!(
            updates.last(),
            Some(QuestUpdate::Completed { rewards, .. }) if !rewards.is_empty()
        ));
        engine.start(&mut log, &second, 1)?;
        Ok(())
    }
}
