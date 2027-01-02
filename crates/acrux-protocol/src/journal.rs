// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Journal command and event protocol types.

use acrux_domain::journal::JournalEntry;
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// Commands mutating player journal notes or quest tracking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalCommand {
    /// Adds a new player-authored note.
    AddNote {
        /// Short note title.
        title: String,
        /// Note body text.
        body: String,
        /// Optional area associated with the note.
        area_id: Option<ContentId>,
    },
    /// Edits an existing player-authored note.
    EditNote {
        /// Identifier of the note to edit.
        id: EntityUid,
        /// Updated title.
        title: String,
        /// Updated body text.
        body: String,
    },
    /// Deletes an existing player-authored note.
    DeleteNote {
        /// Identifier of the note to delete.
        id: EntityUid,
    },
    /// Sets or clears the tracked quest on the HUD and Automap.
    TrackQuest {
        /// Quest to track, or `None` to clear tracking.
        quest_id: Option<ContentId>,
    },
}

/// Events emitted when the journal log or tracked quest changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalEvent {
    /// A new auto or player-authored entry was recorded.
    EntryRecorded {
        /// Newly recorded entry.
        entry: JournalEntry,
    },
    /// An existing player-authored note was updated.
    NoteUpdated {
        /// Updated entry.
        entry: JournalEntry,
    },
    /// A player-authored note was deleted.
    NoteDeleted {
        /// Deleted entry identifier.
        id: EntityUid,
    },
    /// The tracked quest changed.
    TrackedQuestChanged {
        /// New tracked quest, if any.
        quest_id: Option<ContentId>,
    },
}
