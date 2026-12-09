// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Validation of `companions.ron` and `banter.ron`: party members, quests,
//! dialogues, areas, and line speakers.

use crate::database::ContentDatabase;
use crate::validation_builds::unknown_ref;
use crate::validation_error::CampaignValidationError;
use acrux_domain::banter::BanterLine;
use acrux_domain::types::ContentId;
use std::collections::BTreeMap;

type Findings = Vec<CampaignValidationError>;

/// Whether `id` names a party member or a companion.
fn is_speaker(db: &ContentDatabase, id: &ContentId) -> bool {
    db.rules.companions.get(id).is_some()
        || db
            .party
            .as_ref()
            .is_some_and(|p| p.members.iter().any(|m| &m.id == id))
}

fn is_member(db: &ContentDatabase, id: &ContentId) -> bool {
    is_speaker(db, id)
}

fn check_lines(
    db: &ContentDatabase,
    out: &mut Findings,
    kind: &'static str,
    owner: &ContentId,
    lines: &[BanterLine],
) {
    for line in lines {
        if !is_speaker(db, &line.speaker) {
            unknown_ref(out, kind, owner, "lines", "speaker", &line.speaker);
        }
    }
}

/// Validates companion arcs and banter against the rest of the campaign.
pub(crate) fn validate_companions(db: &ContentDatabase, out: &mut Findings) {
    let rules = &db.rules;
    let mut by_character: BTreeMap<&ContentId, Vec<&ContentId>> = BTreeMap::new();
    for companion in rules.companions.iter() {
        let id = &companion.id;
        by_character
            .entry(&companion.character_id)
            .or_default()
            .push(id);
        let is_party_member = db
            .party
            .as_ref()
            .is_some_and(|p| p.members.iter().any(|m| m.id == companion.character_id));
        if !is_party_member {
            unknown_ref(
                out,
                "companion",
                id,
                "character_id",
                "party member",
                &companion.character_id,
            );
        }
        for hook in &companion.personal_quests {
            if rules.quests.get(&hook.quest_id).is_none() {
                unknown_ref(
                    out,
                    "companion",
                    id,
                    "personal_quests",
                    "quest",
                    &hook.quest_id,
                );
            }
        }
        for scene in &companion.camp_scenes {
            if let Some(dialogue) = &scene.dialogue_id
                && rules.dialogues.get(dialogue).is_none()
            {
                unknown_ref(out, "companion", id, "camp_scenes", "dialogue", dialogue);
            }
            check_lines(db, out, "companion", id, &scene.lines);
        }
    }
    for (character, owners) in by_character {
        if owners.len() > 1 {
            out.push(CampaignValidationError::DuplicateCompanionCharacter {
                character_id: character.clone(),
                companion_ids: owners
                    .iter()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            });
        }
    }
    for banter in rules.banter.iter() {
        let id = &banter.id;
        let trigger = &banter.trigger;
        for area in &trigger.areas {
            if !db.areas.contains_key(area) {
                unknown_ref(out, "banter", id, "trigger.areas", "area", area);
            }
        }
        for member in &trigger.requires_members {
            if !is_member(db, member) {
                unknown_ref(out, "banter", id, "requires_members", "member", member);
            }
        }
        for member in &trigger.excludes_members {
            if !is_member(db, member) {
                unknown_ref(out, "banter", id, "excludes_members", "member", member);
            }
        }
        if let Some((companion, _)) = &trigger.min_tier
            && rules.companions.get(companion).is_none()
        {
            unknown_ref(out, "banter", id, "min_tier", "companion", companion);
        }
        check_lines(db, out, "banter", id, &banter.lines);
    }
}
