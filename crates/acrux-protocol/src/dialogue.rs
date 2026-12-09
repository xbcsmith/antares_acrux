// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dialogue session commands and events (Phase 6).
//!
//! A conversation is a session: [`DialogueCommand::Begin`] opens it, each
//! [`DialogueCommand::Choose`] advances it, and [`DialogueEvent::Ended`]
//! closes it. Checked replies carry a [`CheckPreview`] before they are taken
//! and produce a [`DialogueEvent::CheckRolled`] breakdown when they are.

use acrux_domain::dialogue::{ChoiceTag, NodeId};
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// Commands that drive a dialogue session.
///
/// # Examples
///
/// ```
/// use acrux_protocol::dialogue::DialogueCommand;
///
/// let command: DialogueCommand = ron::from_str("Choose(index: 1)").expect("valid RON");
/// assert_eq!(command, DialogueCommand::Choose { index: 1 });
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogueCommand {
    /// Start a conversation.
    Begin {
        /// Tree in `dialogues.ron`.
        tree_id: ContentId,
        /// Who the party is talking to; used for speaker-switch range.
        npc_uid: Option<EntityUid>,
    },
    /// Take the reply at `index` in the node last shown.
    Choose {
        /// Index into the node's authored replies.
        index: usize,
    },
    /// Let another party member speak for the party.
    SwitchSpeaker {
        /// Living party member within range of the NPC.
        member: EntityUid,
    },
    /// Leave the conversation.
    End,
}

/// What a checked reply would roll, for display before it is taken.
///
/// # Examples
///
/// ```
/// use acrux_protocol::dialogue::CheckPreview;
/// use acrux_domain::types::EntityUid;
///
/// let preview = CheckPreview {
///     dc: 14,
///     bonus: 5,
///     breakdown: vec![("trained".to_string(), 5)],
///     success_chance_percent: 60,
///     member: EntityUid::new(),
/// };
/// assert_eq!(preview.bonus, 5);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckPreview {
    /// Difficulty class.
    pub dc: i32,
    /// Total bonus added to the d20.
    pub bonus: i32,
    /// Named parts of the bonus.
    pub breakdown: Vec<(String, i32)>,
    /// Chance that d20 + bonus meets the DC, in whole percent.
    pub success_chance_percent: u8,
    /// Member who would roll.
    pub member: EntityUid,
}

/// One reply as offered to the player.
///
/// # Examples
///
/// ```
/// use acrux_protocol::dialogue::ChoiceView;
///
/// let view = ChoiceView { index: 0, text: "Hello".to_string(), tags: vec![], preview: None };
/// assert!(view.preview.is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChoiceView {
    /// Authored index; pass it to [`DialogueCommand::Choose`].
    pub index: usize,
    /// Reply text.
    pub text: String,
    /// Visible tags, such as `[Persuasion DC 14]`.
    pub tags: Vec<ChoiceTag>,
    /// Roll preview when the reply has a check.
    pub preview: Option<CheckPreview>,
}

/// Events a dialogue session emits.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::ContentId;
/// use acrux_protocol::dialogue::DialogueEvent;
///
/// let tree_id = ContentId::new("elder").expect("valid slug");
/// assert!(matches!(DialogueEvent::Ended { tree_id }, DialogueEvent::Ended { .. }));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogueEvent {
    /// A session opened.
    Started {
        /// Tree.
        tree_id: ContentId,
        /// Default speaker name of the tree.
        speaker_name: String,
        /// NPC being spoken to.
        npc_uid: Option<EntityUid>,
    },
    /// A node is on screen.
    NodeShown {
        /// Node.
        node: NodeId,
        /// Who speaks the text.
        speaker: String,
        /// Spoken text.
        text: String,
        /// Party member answering.
        active_member: EntityUid,
        /// Offered replies.
        choices: Vec<ChoiceView>,
    },
    /// A check was rolled: the interactive d20 + bonus breakdown.
    CheckRolled {
        /// Member who rolled.
        member: EntityUid,
        /// Tag label, such as `[Persuasion DC 14]`.
        label: String,
        /// The d20 result.
        natural: u8,
        /// Bonus added.
        bonus: i32,
        /// Named parts of the bonus.
        breakdown: Vec<(String, i32)>,
        /// `natural + bonus`.
        total: i32,
        /// Difficulty class.
        dc: i32,
        /// Whether the check passed.
        success: bool,
    },
    /// A different member now speaks for the party.
    SpeakerChanged {
        /// New speaker.
        member: EntityUid,
    },
    /// The session closed.
    Ended {
        /// Tree.
        tree_id: ContentId,
    },
}
