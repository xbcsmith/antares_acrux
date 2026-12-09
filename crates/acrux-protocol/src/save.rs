// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Save, load, and slot management commands and events.

use acrux_domain::types::ContentId;
use serde::{Deserialize, Serialize};

/// Metadata of one save slot.
///
/// # Examples
///
/// ```
/// use acrux_protocol::save::SaveSlotInfo;
///
/// let info = SaveSlotInfo {
///     slot: "quick".into(),
///     saved_at: "2026-12-09T10:00:00.000000Z".into(),
///     area_id: None,
///     day: 3,
///     party_size: 6,
///     version: 1,
/// };
/// assert_eq!(info.slot, "quick");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSlotInfo {
    /// Slot name.
    pub slot: String,
    /// RFC-3339 UTC timestamp.
    pub saved_at: String,
    /// Area the party was in.
    pub area_id: Option<ContentId>,
    /// Game day.
    pub day: u32,
    /// Members in the party.
    pub party_size: usize,
    /// Save format version.
    pub version: u32,
}

/// Commands to persist or restore the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveCommand {
    /// Write the current game to a slot.
    Save {
        /// Slot name (`[a-z0-9_]+`).
        slot: String,
    },
    /// Replace the current game with a slot.
    Load {
        /// Slot name.
        slot: String,
    },
    /// List saved slots, newest first.
    ListSlots,
    /// Delete a slot.
    Delete {
        /// Slot name.
        slot: String,
    },
}

/// Results of save commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveEvent {
    /// A slot was written.
    Saved {
        /// Metadata of the new save.
        info: SaveSlotInfo,
    },
    /// A slot was loaded; the client should load `area_id` and re-sync.
    Loaded {
        /// Slot name.
        slot: String,
        /// Area to load.
        area_id: Option<ContentId>,
    },
    /// The slot list.
    Slots {
        /// Slots, newest first.
        slots: Vec<SaveSlotInfo>,
    },
    /// A slot was deleted.
    Deleted {
        /// Slot name.
        slot: String,
    },
    /// A save command failed.
    Failed {
        /// Slot name, when the command named one.
        slot: Option<String>,
        /// Human-readable reason.
        reason: String,
    },
}
