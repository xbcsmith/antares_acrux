// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Quest progress events.

use acrux_domain::types::ContentId;
use serde::{Deserialize, Serialize};

/// A change to the quest log worth telling the player about.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::ContentId;
/// use acrux_protocol::quest::QuestNotice;
///
/// let event = QuestNotice::Completed {
///     quest_id: ContentId::new("goblin_trouble").expect("slug"),
/// };
/// assert!(matches!(event, QuestNotice::Completed { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QuestNotice {
    /// A reward started another quest.
    Started {
        /// Quest.
        quest_id: ContentId,
    },
    /// An objective count changed.
    Progressed {
        /// Quest.
        quest_id: ContentId,
        /// Objective index in the current stage.
        objective: usize,
        /// New count.
        count: u32,
        /// Count the objective needs.
        required: u32,
    },
    /// The quest moved to a new zero-based stage.
    Advanced {
        /// Quest.
        quest_id: ContentId,
        /// New stage.
        stage: usize,
    },
    /// The quest finished.
    Completed {
        /// Quest.
        quest_id: ContentId,
    },
}
