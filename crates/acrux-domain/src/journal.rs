// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Auto-recorded chronicle entries, quest tracking, and player-authored notes.

use crate::timestamp::utc_now_rfc3339;
use crate::types::{ContentId, EntityUid, GameTime};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum number of characters allowed in a journal entry title.
pub const JOURNAL_TITLE_MAX_CHARS: usize = 80;

/// Maximum number of characters allowed in a journal entry body.
pub const JOURNAL_BODY_MAX_CHARS: usize = 2_000;

/// Maximum number of entries stored in a [`JournalLog`].
pub const JOURNAL_MAX_ENTRIES: usize = 500;

/// Category of an entry in the player's journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum JournalCategory {
    /// Automatic quest start, stage advance, or completion record.
    Quest,
    /// Automatic first-visit area discovery record.
    Exploration,
    /// Automatic first-meeting NPC record.
    People,
    /// Script- or dialogue-granted lore clue.
    Lore,
    /// Player-authored personal note.
    PlayerNote,
}

impl JournalCategory {
    /// Human-readable category label for UI badges and filters.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::journal::JournalCategory;
    ///
    /// assert_eq!(JournalCategory::Exploration.label(), "Exploration");
    /// assert_eq!(JournalCategory::PlayerNote.label(), "Player Note");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quest => "Quest",
            Self::Exploration => "Exploration",
            Self::People => "People",
            Self::Lore => "Lore",
            Self::PlayerNote => "Player Note",
        }
    }
}

/// A single entry in the player's chronicle or personal notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Unique runtime identifier for this entry.
    pub id: EntityUid,
    /// Entry category.
    pub category: JournalCategory,
    /// Short display title.
    pub title: String,
    /// Full entry body text.
    pub body: String,
    /// Optional area associated with this entry.
    pub area_id: Option<ContentId>,
    /// Optional quest associated with this entry.
    pub quest_id: Option<ContentId>,
    /// In-game clock timestamp when the entry was recorded.
    pub recorded_at: GameTime,
    /// Wall-clock RFC-3339 UTC timestamp when the entry was created.
    pub created_utc: String,
    /// Optional deduplication key for idempotent auto-recording.
    #[serde(default)]
    pub dedup_key: Option<String>,
}

/// Errors produced when mutating [`JournalLog`] player notes.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum JournalError {
    /// The supplied note title was empty after sanitization.
    #[error("Journal entry title cannot be empty")]
    EmptyTitle,
    /// No journal entry with the given ID exists.
    #[error("Journal entry '{0}' was not found")]
    EntryNotFound(EntityUid),
    /// Only player-authored notes can be edited or deleted.
    #[error("Journal entry '{0}' is auto-recorded and cannot be edited")]
    NotEditable(EntityUid),
    /// The journal has reached its maximum entry capacity with no auto-entries to evict.
    #[error("Journal capacity of {0} entries exceeded")]
    CapacityExceeded(usize),
}

/// Strips ASCII control characters other than `\n`, trims outer whitespace,
/// and truncates to `max_chars` Unicode scalar values.
///
/// # Examples
///
/// ```
/// use acrux_domain::journal::sanitize_journal_text;
///
/// assert_eq!(sanitize_journal_text("  Hello\x07\nWorld  ", 20), "Hello\nWorld");
/// assert_eq!(sanitize_journal_text("abcdef", 4), "abcd");
/// ```
#[must_use]
pub fn sanitize_journal_text(input: &str, max_chars: usize) -> String {
    let filtered: String = input
        .chars()
        .filter(|&c| !c.is_ascii_control() || c == '\n')
        .collect();
    let trimmed = filtered.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        trimmed.chars().take(max_chars).collect()
    }
}

/// Persistent journal log and active quest tracker stored in save snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct JournalLog {
    /// Chronological list of recorded journal entries.
    #[serde(default)]
    pub entries: Vec<JournalEntry>,
    /// Currently tracked quest on the HUD and Automap.
    #[serde(default)]
    pub tracked_quest: Option<ContentId>,
}

impl JournalLog {
    /// Records an automatic journal entry if `dedup_key` has not already been seen.
    ///
    /// Returns `Some(entry)` when a new entry is inserted, or `None` when
    /// deduplicated, the sanitized title is empty, or capacity cannot be freed.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::journal::{JournalCategory, JournalLog};
    /// use acrux_domain::types::GameTime;
    ///
    /// let mut log = JournalLog::default();
    /// let first = log.record_auto(
    ///     JournalCategory::Exploration,
    ///     "Sunlit Meadow",
    ///     "Arrived at the meadow.",
    ///     None,
    ///     None,
    ///     GameTime::default(),
    ///     Some("area:meadow".to_string()),
    /// );
    /// assert!(first.is_some());
    /// let dup = log.record_auto(
    ///     JournalCategory::Exploration,
    ///     "Sunlit Meadow",
    ///     "Arrived again.",
    ///     None,
    ///     None,
    ///     GameTime::default(),
    ///     Some("area:meadow".to_string()),
    /// );
    /// assert!(dup.is_none());
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn record_auto(
        &mut self,
        category: JournalCategory,
        title: &str,
        body: &str,
        area_id: Option<ContentId>,
        quest_id: Option<ContentId>,
        recorded_at: GameTime,
        dedup_key: Option<String>,
    ) -> Option<JournalEntry> {
        if let Some(ref key) = dedup_key
            && self
                .entries
                .iter()
                .any(|e| e.dedup_key.as_deref() == Some(key.as_str()))
        {
            return None;
        }
        let clean_title = sanitize_journal_text(title, JOURNAL_TITLE_MAX_CHARS);
        if clean_title.is_empty() {
            return None;
        }
        let clean_body = sanitize_journal_text(body, JOURNAL_BODY_MAX_CHARS);
        if self.entries.len() >= JOURNAL_MAX_ENTRIES && !self.evict_oldest_auto_entry() {
            return None;
        }
        let entry = JournalEntry {
            id: EntityUid::new(),
            category,
            title: clean_title,
            body: clean_body,
            area_id,
            quest_id,
            recorded_at,
            created_utc: utc_now_rfc3339(),
            dedup_key,
        };
        self.entries.push(entry.clone());
        Some(entry)
    }

    /// Adds a new player-authored note to the journal.
    ///
    /// # Errors
    ///
    /// Returns [`JournalError::EmptyTitle`] if `title` is empty after sanitization,
    /// or [`JournalError::CapacityExceeded`] if the journal is full of player notes.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::journal::JournalLog;
    /// use acrux_domain::types::GameTime;
    ///
    /// let mut log = JournalLog::default();
    /// let note = log
    ///     .add_player_note("Crypt Lever", "Pull left lever first.", None, GameTime::default())
    ///     .expect("valid note");
    /// assert_eq!(note.title, "Crypt Lever");
    /// ```
    pub fn add_player_note(
        &mut self,
        title: &str,
        body: &str,
        area_id: Option<ContentId>,
        recorded_at: GameTime,
    ) -> Result<JournalEntry, JournalError> {
        let clean_title = sanitize_journal_text(title, JOURNAL_TITLE_MAX_CHARS);
        if clean_title.is_empty() {
            return Err(JournalError::EmptyTitle);
        }
        let clean_body = sanitize_journal_text(body, JOURNAL_BODY_MAX_CHARS);
        if self.entries.len() >= JOURNAL_MAX_ENTRIES && !self.evict_oldest_auto_entry() {
            return Err(JournalError::CapacityExceeded(JOURNAL_MAX_ENTRIES));
        }
        let entry = JournalEntry {
            id: EntityUid::new(),
            category: JournalCategory::PlayerNote,
            title: clean_title,
            body: clean_body,
            area_id,
            quest_id: None,
            recorded_at,
            created_utc: utc_now_rfc3339(),
            dedup_key: None,
        };
        self.entries.push(entry.clone());
        Ok(entry)
    }

    /// Updates the title and body of an existing player note.
    ///
    /// # Errors
    ///
    /// Returns [`JournalError::EntryNotFound`] if `id` does not exist,
    /// [`JournalError::NotEditable`] if the entry is not a [`JournalCategory::PlayerNote`],
    /// or [`JournalError::EmptyTitle`] if `title` is empty after sanitization.
    pub fn edit_player_note(
        &mut self,
        id: EntityUid,
        title: &str,
        body: &str,
    ) -> Result<JournalEntry, JournalError> {
        let clean_title = sanitize_journal_text(title, JOURNAL_TITLE_MAX_CHARS);
        if clean_title.is_empty() {
            return Err(JournalError::EmptyTitle);
        }
        let clean_body = sanitize_journal_text(body, JOURNAL_BODY_MAX_CHARS);
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(JournalError::EntryNotFound(id))?;
        if entry.category != JournalCategory::PlayerNote {
            return Err(JournalError::NotEditable(id));
        }
        entry.title = clean_title;
        entry.body = clean_body;
        Ok(entry.clone())
    }

    /// Deletes a player-authored note from the journal.
    ///
    /// # Errors
    ///
    /// Returns [`JournalError::EntryNotFound`] if `id` does not exist, or
    /// [`JournalError::NotEditable`] if the entry is not a [`JournalCategory::PlayerNote`].
    pub fn delete_player_note(&mut self, id: EntityUid) -> Result<(), JournalError> {
        let idx = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or(JournalError::EntryNotFound(id))?;
        if self.entries[idx].category != JournalCategory::PlayerNote {
            return Err(JournalError::NotEditable(id));
        }
        self.entries.remove(idx);
        Ok(())
    }

    /// Sets or clears the currently tracked quest identifier.
    pub fn set_tracked_quest(&mut self, quest_id: Option<ContentId>) {
        self.tracked_quest = quest_id;
    }

    fn evict_oldest_auto_entry(&mut self) -> bool {
        if let Some(idx) = self
            .entries
            .iter()
            .position(|e| e.category != JournalCategory::PlayerNote)
        {
            self.entries.remove(idx);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_journal_record_auto_deduplicates_and_sanitizes() {
        let mut log = JournalLog::default();
        let long_title = format!("  {}  ", "A".repeat(JOURNAL_TITLE_MAX_CHARS + 10));
        let entry = log
            .record_auto(
                JournalCategory::Lore,
                &long_title,
                "Line 1\x07\nLine 2\x1b",
                None,
                None,
                GameTime::default(),
                Some("lore:tablet_1".to_string()),
            )
            .expect("entry recorded");
        assert_eq!(entry.title.chars().count(), JOURNAL_TITLE_MAX_CHARS);
        assert_eq!(entry.body, "Line 1\nLine 2");

        let duplicate = log.record_auto(
            JournalCategory::Lore,
            "Different Title",
            "Different Body",
            None,
            None,
            GameTime::default(),
            Some("lore:tablet_1".to_string()),
        );
        assert!(duplicate.is_none());
        assert_eq!(log.entries.len(), 1);
    }

    #[test]
    fn test_journal_player_notes_add_edit_delete_and_reject_auto_edits() {
        let mut log = JournalLog::default();
        let auto = log
            .record_auto(
                JournalCategory::People,
                "Elder Maren",
                "Met at the crossroads.",
                None,
                None,
                GameTime::default(),
                Some("npc:maren".to_string()),
            )
            .expect("auto entry");

        assert_eq!(
            log.edit_player_note(auto.id, "Hack", "Body"),
            Err(JournalError::NotEditable(auto.id))
        );
        assert_eq!(
            log.delete_player_note(auto.id),
            Err(JournalError::NotEditable(auto.id))
        );
        assert_eq!(
            log.add_player_note("  \x07 ", "Body", None, GameTime::default()),
            Err(JournalError::EmptyTitle)
        );

        let note = log
            .add_player_note("My Note", "Check the crypt.", None, GameTime::default())
            .expect("note added");
        let edited = log
            .edit_player_note(note.id, "Updated Note", "Check the north crypt.")
            .expect("note edited");
        assert_eq!(edited.title, "Updated Note");
        assert_eq!(edited.body, "Check the north crypt.");

        log.delete_player_note(note.id).expect("note deleted");
        assert_eq!(log.entries.len(), 1);
    }
}
