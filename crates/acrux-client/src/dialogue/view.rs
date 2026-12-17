// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The dialogue view-model: what the conversation panel shows, built from
//! [`DialogueEvent`]s without any drawing.

use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::dialogue::{CheckPreview, ChoiceView, DialogueEvent};
use bevy::prelude::*;

/// A check preview formatted for display.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::view::PreviewRow;
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::dialogue::CheckPreview;
///
/// let preview = CheckPreview {
///     dc: 14,
///     bonus: 5,
///     breakdown: vec![("trained".to_string(), 5)],
///     success_chance_percent: 60,
///     member: EntityUid::new(),
/// };
/// let row = PreviewRow::from_preview(&preview, "Sera");
/// assert_eq!(row.summary, "DC 14  +5  60%  (Sera)");
/// assert_eq!(row.tooltip, "+5 trained");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRow {
    /// One line: DC, bonus, success chance, and who rolls.
    pub summary: String,
    /// Tooltip listing the named parts of the bonus.
    pub tooltip: String,
}

/// `+3` or `-1`.
fn signed(value: i32) -> String {
    format!("{value:+}")
}

impl PreviewRow {
    /// Formats `preview` for the member named `roller`.
    #[must_use]
    pub fn from_preview(preview: &CheckPreview, roller: &str) -> Self {
        let tooltip = if preview.breakdown.is_empty() {
            "no bonus".to_string()
        } else {
            preview
                .breakdown
                .iter()
                .map(|(label, value)| format!("{} {label}", signed(*value)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        Self {
            summary: format!(
                "DC {}  {}  {}%  ({roller})",
                preview.dc,
                signed(preview.bonus),
                preview.success_chance_percent
            ),
            tooltip,
        }
    }
}

/// One numbered reply in the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceRow {
    /// Index to send in `DialogueCommand::Choose`.
    pub index: usize,
    /// Number shown to the player and pressed on the keyboard, from `1`.
    pub number: usize,
    /// Reply text.
    pub text: String,
    /// Tag labels such as `[Persuasion DC 14]`.
    pub tags: Vec<String>,
    /// Roll preview for checked replies.
    pub preview: Option<PreviewRow>,
}

/// The state of the open conversation.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::DialogueView;
///
/// let view = DialogueView::default();
/// assert!(!view.active);
/// ```
#[derive(Resource, Debug, Clone, Default)]
pub struct DialogueView {
    /// Whether a conversation is open.
    pub active: bool,
    /// Tree being played.
    pub tree_id: Option<ContentId>,
    /// NPC being spoken to.
    pub npc_uid: Option<EntityUid>,
    /// Name of the node's speaker.
    pub speaker: String,
    /// Spoken text of the node.
    pub text: String,
    /// Party member answering.
    pub active_member: Option<EntityUid>,
    /// Offered replies, numbered from one.
    pub choices: Vec<ChoiceRow>,
}

impl DialogueView {
    /// Folds one event into the view. `name` resolves party member names.
    pub fn apply(&mut self, event: &DialogueEvent, name: &dyn Fn(EntityUid) -> String) {
        match event {
            DialogueEvent::Started {
                tree_id,
                speaker_name,
                npc_uid,
            } => {
                *self = Self {
                    active: true,
                    tree_id: Some(tree_id.clone()),
                    npc_uid: *npc_uid,
                    speaker: speaker_name.clone(),
                    ..Self::default()
                };
            }
            DialogueEvent::NodeShown {
                speaker,
                text,
                active_member,
                choices,
                ..
            } => {
                self.active = true;
                self.speaker.clone_from(speaker);
                self.text.clone_from(text);
                self.active_member = Some(*active_member);
                self.choices = choice_rows(choices, name);
            }
            DialogueEvent::SpeakerChanged { member } => self.active_member = Some(*member),
            DialogueEvent::Ended { .. } => *self = Self::default(),
            DialogueEvent::CheckRolled { .. } => {}
        }
    }

    /// The choice `index` of the reply bound to keyboard `number`, if any.
    #[must_use]
    pub fn choice_for_number(&self, number: usize) -> Option<usize> {
        self.choices
            .iter()
            .find(|c| c.number == number)
            .map(|c| c.index)
    }
}

/// Numbers `choices` from one and formats their tags and previews.
#[must_use]
pub fn choice_rows(choices: &[ChoiceView], name: &dyn Fn(EntityUid) -> String) -> Vec<ChoiceRow> {
    choices
        .iter()
        .enumerate()
        .map(|(i, c)| ChoiceRow {
            index: c.index,
            number: i + 1,
            text: c.text.clone(),
            tags: c.tags.iter().map(|t| t.label()).collect(),
            preview: c
                .preview
                .as_ref()
                .map(|p| PreviewRow::from_preview(p, &name(p.member))),
        })
        .collect()
}

/// A party member as the speaker strip sees them.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberInfo {
    /// Runtime identifier.
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Feet position, meters.
    pub position: Vec3,
    /// Whether the member can speak.
    pub alive: bool,
}

/// One button of the speaker-switch strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerButton {
    /// Member the button hands the conversation to.
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Whether this member speaks now.
    pub active: bool,
    /// Whether the member is alive and within range of `anchor`.
    pub enabled: bool,
}

/// Builds the speaker strip. Range is horizontal, like the simulation's.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::view::{MemberInfo, speaker_strip};
/// use acrux_domain::types::EntityUid;
/// use bevy::prelude::Vec3;
///
/// let near = MemberInfo { uid: EntityUid::new(), name: "A".into(), position: Vec3::X, alive: true };
/// let far = MemberInfo { uid: EntityUid::new(), name: "B".into(), position: Vec3::X * 20.0, alive: true };
/// let strip = speaker_strip(&[near.clone(), far], Some(near.uid), Vec3::ZERO, 8.0);
/// assert!(strip[0].active && strip[0].enabled);
/// assert!(!strip[1].enabled);
/// ```
#[must_use]
pub fn speaker_strip(
    members: &[MemberInfo],
    active: Option<EntityUid>,
    anchor: Vec3,
    range_m: f32,
) -> Vec<SpeakerButton> {
    members
        .iter()
        .map(|m| {
            let dx = m.position.x - anchor.x;
            let dz = m.position.z - anchor.z;
            SpeakerButton {
                uid: m.uid,
                name: m.name.clone(),
                active: Some(m.uid) == active,
                enabled: m.alive && (dx * dx + dz * dz).sqrt() <= range_m,
            }
        })
        .collect()
}

/// Number key bound to a reply: `Digit1`..`Digit9` (and the numpad) give
/// `1`..`9`.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::view::number_for_key;
/// use bevy::prelude::KeyCode;
///
/// assert_eq!(number_for_key(KeyCode::Digit3), Some(3));
/// assert_eq!(number_for_key(KeyCode::KeyA), None);
/// ```
#[must_use]
pub const fn number_for_key(key: KeyCode) -> Option<usize> {
    Some(match key {
        KeyCode::Digit1 | KeyCode::Numpad1 => 1,
        KeyCode::Digit2 | KeyCode::Numpad2 => 2,
        KeyCode::Digit3 | KeyCode::Numpad3 => 3,
        KeyCode::Digit4 | KeyCode::Numpad4 => 4,
        KeyCode::Digit5 | KeyCode::Numpad5 => 5,
        KeyCode::Digit6 | KeyCode::Numpad6 => 6,
        KeyCode::Digit7 | KeyCode::Numpad7 => 7,
        KeyCode::Digit8 | KeyCode::Numpad8 => 8,
        KeyCode::Digit9 | KeyCode::Numpad9 => 9,
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Test fixtures: invalid literals should fail loudly.
mod tests {
    use super::*;
    use acrux_domain::dialogue::ChoiceTag;

    fn member(name: &str, x: f32, alive: bool) -> MemberInfo {
        MemberInfo {
            uid: EntityUid::new(),
            name: name.to_string(),
            position: Vec3::new(x, 0.0, 0.0),
            alive,
        }
    }

    #[test]
    fn test_speaker_strip_with_range_and_life_marks_enabled_and_active() {
        let (a, b, c, d) = (
            member("A", 1.0, true),
            member("B", 8.0, true),
            member("C", 8.5, true),
            member("D", 1.0, false),
        );
        let strip = speaker_strip(&[a.clone(), b, c, d], Some(a.uid), Vec3::ZERO, 8.0);
        let flags: Vec<_> = strip.iter().map(|s| (s.active, s.enabled)).collect();
        assert_eq!(
            flags,
            [(true, true), (false, true), (false, false), (false, false)]
        );
    }

    #[test]
    fn test_apply_with_node_and_end_builds_rows_then_clears() {
        let roller = EntityUid::new();
        let tags = vec![ChoiceTag::Skill {
            skill_id: ContentId::new("persuasion").expect("slug"),
            dc: 14,
        }];
        let checked = ChoiceView {
            index: 2,
            text: "Persuade".into(),
            tags: tags.clone(),
            preview: Some(CheckPreview {
                dc: 14,
                bonus: -1,
                breakdown: vec![],
                success_chance_percent: 35,
                member: roller,
            }),
        };
        let plain = ChoiceView {
            index: 0,
            text: "Leave".into(),
            tags: vec![],
            preview: None,
        };
        let mut view = DialogueView::default();
        let tree_id = ContentId::new("elder").expect("slug");
        view.apply(
            &DialogueEvent::Started {
                tree_id: tree_id.clone(),
                speaker_name: "Elder".into(),
                npc_uid: None,
            },
            &|_| "Sera".into(),
        );
        view.apply(
            &DialogueEvent::NodeShown {
                node: Default::default(),
                speaker: "Elder".into(),
                text: "Hi".into(),
                active_member: roller,
                choices: vec![checked, plain],
            },
            &|_| "Sera".into(),
        );
        assert!(view.active);
        assert_eq!(view.choices[0].tags, ["[Persuasion DC 14]"]);
        assert_eq!(
            view.choices[0].preview.as_ref().map(|p| p.summary.as_str()),
            Some("DC 14  -1  35%  (Sera)")
        );
        assert_eq!(
            view.choices[0].preview.as_ref().map(|p| p.tooltip.as_str()),
            Some("no bonus")
        );
        // Number keys map to the displayed order, not the authored index.
        assert_eq!(view.choice_for_number(1), Some(2));
        assert_eq!(view.choice_for_number(2), Some(0));
        assert_eq!(view.choice_for_number(3), None);
        view.apply(&DialogueEvent::Ended { tree_id }, &|_| String::new());
        assert!(!view.active && view.choices.is_empty());
    }
}
