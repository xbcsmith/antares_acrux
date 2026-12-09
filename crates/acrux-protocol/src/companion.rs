// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Companion approval, personal quest, banter, and camp scene events.

use acrux_domain::companion::ApprovalTier;
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// Something that happened in a companion arc.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::ApprovalTier;
/// use acrux_domain::types::ContentId;
/// use acrux_protocol::companion::CompanionEvent;
///
/// let event = CompanionEvent::TierChanged {
///     companion_id: ContentId::new("sera").expect("slug"),
///     from: ApprovalTier::Neutral,
///     to: ApprovalTier::Warm,
/// };
/// assert!(matches!(event, CompanionEvent::TierChanged { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CompanionEvent {
    /// Approval changed.
    ApprovalChanged {
        /// Companion definition.
        companion_id: ContentId,
        /// The change actually applied, after clamping.
        delta: i16,
        /// New approval.
        approval: i16,
        /// Tier after the change.
        tier: ApprovalTier,
    },
    /// The companion moved to another tier.
    TierChanged {
        /// Companion definition.
        companion_id: ContentId,
        /// Previous tier.
        from: ApprovalTier,
        /// New tier.
        to: ApprovalTier,
    },
    /// A personal quest was started for the companion.
    PersonalQuestUnlocked {
        /// Companion definition.
        companion_id: ContentId,
        /// Quest that started.
        quest_id: ContentId,
    },
    /// Party banter played during exploration.
    Banter {
        /// Banter definition.
        banter_id: ContentId,
        /// `(speaker display name, text)` pairs in order.
        lines: Vec<(String, String)>,
        /// Speaker entities, parallel to `lines`; `None` when not in the party.
        speaker_uids: Vec<Option<EntityUid>>,
    },
    /// A camp scene played after a rest.
    CampScene {
        /// Companion definition.
        companion_id: ContentId,
        /// Scene id.
        scene_id: ContentId,
        /// Dialogue to open, for an interactive scene.
        dialogue_id: Option<ContentId>,
        /// `(speaker display name, text)` pairs in order.
        lines: Vec<(String, String)>,
    },
}
