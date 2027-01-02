// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Turns simulation events into game log lines.

use crate::session::{GameLog, GameSession};
use acrux_domain::ai::AlertState;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameEvent;
use acrux_protocol::companion::CompanionEvent;
use acrux_protocol::dialogue::DialogueEvent;
use acrux_protocol::quest::QuestNotice;
use acrux_protocol::script::ScriptNotice;

/// Describes quest progress using the quest's authored titles.
fn quest_line(session: &GameSession, notice: &QuestNotice) -> String {
    let quest_id = match notice {
        QuestNotice::Started { quest_id }
        | QuestNotice::Progressed { quest_id, .. }
        | QuestNotice::Advanced { quest_id, .. }
        | QuestNotice::Completed { quest_id } => quest_id,
    };
    let quest = session.0.rules().quests.get(quest_id);
    let name = quest.map_or(quest_id.as_str(), |q| q.name.as_str());
    match notice {
        QuestNotice::Started { .. } => format!("New quest: {name}."),
        QuestNotice::Progressed {
            count, required, ..
        } => format!("{name}: {count} of {required}."),
        QuestNotice::Advanced { stage, .. } => {
            let step = quest
                .and_then(|q| q.stages.get(*stage))
                .map_or("next step", |s| s.name.as_str());
            format!("{name}: {step}.")
        }
        QuestNotice::Completed { .. } => format!("Quest completed: {name}."),
    }
}

/// Appends the line describing `event`, if it is worth telling the player.
pub(crate) fn log_event(log: &mut GameLog, session: &GameSession, event: &GameEvent) {
    let name = |uid: EntityUid| {
        session
            .0
            .party()
            .and_then(|p| p.member(uid))
            .map(|m| m.name.clone())
            .or_else(|| session.0.interactable(uid).map(|i| i.name.clone()))
            .unwrap_or_else(|| "Someone".to_string())
    };
    let line = match event {
        GameEvent::LeadChanged { entity_uid } => {
            format!("{} takes the lead.", name(*entity_uid))
        }
        GameEvent::Interacted {
            actor_uid,
            target_uid,
            kind,
            name: target,
        } => {
            // Doors report what happened through `DoorStateChanged`.
            if session.0.door_state(*target_uid).is_some() {
                return;
            }
            format!("{}: {} {target}.", name(*actor_uid), kind.verb())
        }
        GameEvent::InteractionQueued {
            actor_uid,
            target_uid,
        } => format!("{} approaches {}.", name(*actor_uid), name(*target_uid)),
        GameEvent::MovementBlocked { entity_uid } => {
            format!("{} cannot get there.", name(*entity_uid))
        }
        GameEvent::CommandRejected { reason } => format!("Cannot do that: {reason}."),
        GameEvent::FormationChanged { formation } => {
            format!("Formation: {}.", formation.label())
        }
        GameEvent::FollowModeChanged { mode } => format!("Party: {}.", mode.label()),
        GameEvent::MemberHoldChanged { entity_uid, hold } => {
            let what = if *hold {
                "holds position"
            } else {
                "will follow"
            };
            format!("{} {what}.", name(*entity_uid))
        }
        GameEvent::DoorStateChanged { target_uid, open } => {
            let what = if *open { "opens" } else { "closes" };
            format!("{} {what}.", name(*target_uid))
        }
        GameEvent::DoorLocked {
            actor_uid,
            name: door,
            ..
        } => format!("{}: {door} is locked.", name(*actor_uid)),
        GameEvent::AlertChanged {
            entity_uid,
            alert,
            target_uid,
        } => match alert {
            AlertState::Unaware => format!("{} loses interest.", name(*entity_uid)),
            AlertState::Suspicious => format!("{} grows suspicious.", name(*entity_uid)),
            AlertState::Hostile => format!(
                "{} spots {}!",
                name(*entity_uid),
                target_uid.map_or_else(|| "the party".to_string(), name)
            ),
        },
        GameEvent::CompanionCaughtUp { entity_uid, .. } => {
            format!("{} catches up.", name(*entity_uid))
        }
        GameEvent::Script(notice) => match notice {
            ScriptNotice::Bark { speaker, text } => format!("{speaker}: \"{text}\""),
            ScriptNotice::Failed {
                script, message, ..
            } => format!("Script '{script}' failed: {message}"),
            ScriptNotice::CompanionApprovalChanged { companion, delta } => {
                let verb = if *delta >= 0 {
                    "approves"
                } else {
                    "disapproves"
                };
                format!("{companion} {verb}.")
            }
            ScriptNotice::ActorSpawned { .. }
            | ScriptNotice::ActorDespawned { .. }
            | ScriptNotice::ServiceRequested { .. }
            | ScriptNotice::AreaTransitionRequested { .. } => return,
        },
        GameEvent::Dialogue(event) => match event {
            DialogueEvent::NodeShown { speaker, text, .. } => format!("{speaker}: \"{text}\""),
            DialogueEvent::CheckRolled {
                member,
                label,
                natural,
                total,
                dc,
                success,
                ..
            } => format!(
                "{} {label}: rolled {natural} (total {total} vs DC {dc}) - {}.",
                name(*member),
                if *success { "success" } else { "failure" }
            ),
            DialogueEvent::Started { .. }
            | DialogueEvent::SpeakerChanged { .. }
            | DialogueEvent::Ended { .. } => return,
        },
        // Banter is logged by the banter queue as each bubble appears.
        GameEvent::Companion(CompanionEvent::CampScene { lines, .. }) => {
            for (speaker, text) in lines {
                log.push(format!("{speaker}: \"{text}\""));
            }
            return;
        }
        GameEvent::Companion(_) => return,
        GameEvent::Quest(notice) => quest_line(session, notice),
        GameEvent::Journal(acrux_protocol::journal::JournalEvent::EntryRecorded { entry })
            if entry.category == acrux_domain::journal::JournalCategory::Lore =>
        {
            format!("Journal updated: {}.", entry.title)
        }
        GameEvent::AreaLoaded { .. }
        | GameEvent::EntityMoved { .. }
        | GameEvent::MoveOrdered { .. }
        | GameEvent::InteractionCancelled { .. }
        | GameEvent::TriggerEntered { .. }
        | GameEvent::Combat(_)
        | GameEvent::Economy(_)
        | GameEvent::Build(_)
        | GameEvent::Stronghold(_)
        | GameEvent::Journal(_)
        | GameEvent::Automap(_)
        | GameEvent::Save(_) => return,
    };
    log.push(line);
}
