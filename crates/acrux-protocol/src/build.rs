// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Character build commands and events (Phase 6): point-buy creation, feats,
//! and multiclass level-ups. Refusals arrive as `GameEvent::CommandRejected`.

use acrux_domain::character::Sex;
use acrux_domain::items::types::Alignment;
use acrux_domain::stats::Stats;
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// A request to build or advance a character.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::{ContentId, EntityUid};
/// use acrux_protocol::build::BuildCommand;
///
/// let cmd = BuildCommand::TakeFeat {
///     member: EntityUid::new(),
///     feat_id: ContentId::new("toughness").expect("valid slug"),
/// };
/// assert!(matches!(cmd, BuildCommand::TakeFeat { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BuildCommand {
    /// Create a level 1 character by point buy.
    CreateCharacter {
        /// Authored identifier for the new character.
        id: ContentId,
        /// Display name.
        name: String,
        /// Starting class.
        class_id: ContentId,
        /// Race.
        race_id: ContentId,
        /// Point-buy scores; each attribute's `base` is its bought score.
        allocation: Stats,
        /// Moral alignment.
        alignment: Alignment,
        /// Character sex.
        #[serde(default)]
        sex: Sex,
        /// Optional one-line character description.
        #[serde(default)]
        description: String,
        /// Optional campaign-relative HUD portrait path.
        #[serde(default)]
        portrait_path: Option<String>,
        /// Optional model override in `models.ron`.
        #[serde(default)]
        model_id: Option<ContentId>,
        /// Join the active party (otherwise the request is refused, since
        /// there is no reserve roster in the simulation yet).
        join_party: bool,
    },
    /// Spend a feat slot on a feat.
    TakeFeat {
        /// Party member.
        member: EntityUid,
        /// Feat in `feats.ron`.
        feat_id: ContentId,
    },
    /// Gain one level in a held class or a new one.
    LevelUpInClass {
        /// Party member.
        member: EntityUid,
        /// Class to advance.
        class_id: ContentId,
    },
}

/// Something that happened to a character's build.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::build::BuildEvent;
///
/// let member = EntityUid::new();
/// let event = BuildEvent::CharacterCreated { member, name: "Ada".to_string() };
/// assert!(matches!(event, BuildEvent::CharacterCreated { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BuildEvent {
    /// A new character joined the party.
    CharacterCreated {
        /// New member.
        member: EntityUid,
        /// Display name.
        name: String,
    },
    /// A feat was taken.
    FeatTaken {
        /// Member.
        member: EntityUid,
        /// Feat.
        feat_id: ContentId,
    },
    /// A level was gained in some class.
    LeveledUp {
        /// Member.
        member: EntityUid,
        /// Class that gained the level.
        class_id: ContentId,
        /// Character level reached.
        level: u32,
        /// Hit points gained.
        hp_gained: u16,
        /// Spell points gained.
        sp_gained: u16,
        /// Levels per class, primary first.
        class_levels: Vec<(ContentId, u32)>,
    },
}
