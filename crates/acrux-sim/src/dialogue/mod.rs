// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! NWN/BG3 style dialogue sessions (Phase 6).
//!
//! A session starts when the party interacts with an NPC whose definition has
//! a `dialogue_id`, or with [`DialogueCommand::Begin`]. While it runs, the
//! party cannot move, interact, or fight, the game clock is frozen, and saving
//! is refused.
//!
//! # Speaker
//!
//! One party member is the active speaker (the lead at the start). Class,
//! race, alignment, and stat conditions, and the tags derived from them, read
//! the speaker. [`DialogueCommand::SwitchSpeaker`] hands the conversation to
//! another living member within [`SPEAKER_SWITCH_RANGE_M`] of the NPC (or of
//! the lead when the session has no NPC).
//!
//! # Checks
//!
//! A checked reply rolls `d20 + bonus` against its DC with
//! `Simulation.rng`, so a seed replays identically. The bonus is the member's
//! effective skill (scaling, class, race, trained ranks) or attribute
//! modifier. Scope `ActiveLeader` makes the speaker roll alone. Any other
//! scope uses [`check_party`](acrux_domain::skill_checks::check_party) over
//! all living members, with the speaker as the "leader", so `BestInParty`
//! lets the best member roll regardless of who speaks. The preview shows the
//! member who would roll; for `AnyPartyMember` and `AllPartyMembers` the
//! chance is that member's alone and is therefore approximate.
//!
//! A node with no available replies ends the session right after it is shown.

mod context;
#[cfg(test)]
mod tests;

use crate::Simulation;
use acrux_domain::dialogue::{
    CheckKind, ChoiceCheck, DialogueAction, DialogueChoice, DialogueTree, NodeId, SkillCheckScope,
};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::Character;
use acrux_domain::skill_checks::{PartySkillScope, SkillCheckDifficulty, check_party};
use acrux_domain::skill_resolver::{SkillBreakdown, effective_skill_multi};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::dialogue::{CheckPreview, ChoiceView, DialogueCommand, DialogueEvent};
use context::SpeakerContext;
use rand::RngExt;
use std::collections::BTreeMap;

/// How near the NPC (or the lead, with no NPC) a member must be to take over
/// the conversation, in meters.
pub const SPEAKER_SWITCH_RANGE_M: f32 = 8.0;

#[derive(Debug, Clone)]
struct Session {
    tree_id: ContentId,
    node: NodeId,
    speaker: EntityUid,
    npc: Option<EntityUid>,
}

/// Dialogue state owned by the [`Simulation`].
#[derive(Debug, Default)]
pub(crate) struct DialogueState {
    session: Option<Session>,
    npc_defs: BTreeMap<EntityUid, ContentId>,
}

impl Simulation {
    /// The `npcs.ron` entry an area actor was bound to.
    pub(crate) fn npc_definition(&self, uid: EntityUid) -> Option<&ContentId> {
        self.dialogue.npc_defs.get(&uid)
    }

    /// Snapshot of all bound `(EntityUid, ContentId)` NPC entries in `EntityUid` order.
    pub(crate) fn npc_def_entries(&self) -> Vec<(EntityUid, ContentId)> {
        self.dialogue
            .npc_defs
            .iter()
            .map(|(uid, id)| (*uid, id.clone()))
            .collect()
    }

    /// Removes the NPC definition binding for `uid`.
    pub(crate) fn remove_npc_definition(&mut self, uid: EntityUid) {
        self.dialogue.npc_defs.remove(&uid);
    }
}

fn dialogue_event(event: DialogueEvent) -> GameEvent {
    GameEvent::Dialogue(event)
}

/// Chance in whole percent that a d20 plus `bonus` meets `dc`.
pub(crate) fn success_chance_percent(bonus: i32, dc: i32) -> u8 {
    let needed = dc.saturating_sub(bonus).max(1);
    let hits = (21 - needed).clamp(0, 20);
    u8::try_from(hits * 5).unwrap_or(100)
}

fn alive(member: &Character) -> bool {
    member
        .sheet
        .as_ref()
        .map_or(member.hp > 0, |s| s.is_alive())
}

fn party_scope(scope: SkillCheckScope) -> PartySkillScope {
    match scope {
        SkillCheckScope::ActiveLeader => PartySkillScope::ActiveLeader,
        SkillCheckScope::BestInParty => PartySkillScope::BestInParty,
        SkillCheckScope::AnyPartyMember => PartySkillScope::AnyPartyMember,
        SkillCheckScope::AllPartyMembers => PartySkillScope::AllPartyMembers,
    }
}

/// Everyone who may roll a check, with their bonuses.
struct CheckSetup {
    uids: Vec<EntityUid>,
    bonuses: Vec<i32>,
    breakdowns: Vec<Vec<(String, i32)>>,
    leader: usize,
    scope: PartySkillScope,
}

/// A rolled check.
struct Rolled {
    member: EntityUid,
    natural: u8,
    bonus: i32,
    breakdown: Vec<(String, i32)>,
    success: bool,
}

impl Simulation {
    /// Whether a dialogue session is under way.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(!Simulation::new(1).dialogue_active());
    /// ```
    #[must_use]
    pub fn dialogue_active(&self) -> bool {
        self.dialogue.session.is_some()
    }

    /// The party member currently speaking, while a session is under way.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).dialogue_speaker().is_none());
    /// ```
    #[must_use]
    pub fn dialogue_speaker(&self) -> Option<EntityUid> {
        self.dialogue.session.as_ref().map(|s| s.speaker)
    }

    /// Remembers which definition an NPC actor came from, so interacting with
    /// it can open its dialogue.
    pub(crate) fn note_npc_definition(&mut self, uid: EntityUid, definition: &ContentId) {
        self.dialogue.npc_defs.insert(uid, definition.clone());
    }

    pub(crate) fn skill_breakdown(
        &self,
        member: &Character,
        skill: &ContentId,
    ) -> Option<SkillBreakdown> {
        let rules = &self.rules;
        let sheet = member.sheet.as_ref()?;
        let def = rules.skills.get(skill)?;
        let race = rules.races.get(&sheet.race_id)?;
        Some(effective_skill_multi(def, sheet, &rules.classes, race))
    }

    /// A member's bonus for a check, with its named parts.
    fn member_bonus(&self, member: &Character, kind: &CheckKind) -> (i32, Vec<(String, i32)>) {
        match kind {
            CheckKind::Skill { skill_id } => {
                let Some(b) = self.skill_breakdown(member, skill_id) else {
                    return (0, Vec::new());
                };
                let mut parts = vec![
                    ("scaling".to_string(), b.scaling),
                    ("class".to_string(), b.class),
                    ("race".to_string(), b.race),
                    ("trained".to_string(), b.trained),
                ];
                if b.feat != 0 {
                    parts.push(("feat".to_string(), b.feat));
                }
                let sum = b.scaling + b.class + b.race + b.trained + b.feat;
                if sum != b.total {
                    parts.push(("clamp".to_string(), b.total - sum));
                }
                (b.total, parts)
            }
            CheckKind::Stat { attribute } => {
                let modifier = member.sheet.as_ref().map_or(0, |s| {
                    self.rules.levels.system.bonus(s.stats.get(*attribute))
                });
                (modifier, vec![("stat".to_string(), modifier)])
            }
        }
    }

    fn check_setup(&self, check: &ChoiceCheck, speaker: EntityUid) -> Option<CheckSetup> {
        let party = self.party.as_ref()?;
        let solo = check.scope == SkillCheckScope::ActiveLeader;
        let members: Vec<&Character> = party
            .members()
            .iter()
            .filter(|m| alive(m) && (!solo || m.uid == speaker))
            .collect();
        let leader = members.iter().position(|m| m.uid == speaker);
        let leader = match (leader, solo) {
            (Some(i), _) => i,
            (None, true) => return None,
            (None, false) => 0,
        };
        let (bonuses, breakdowns) = members
            .iter()
            .map(|m| self.member_bonus(m, &check.kind))
            .unzip();
        Some(CheckSetup {
            uids: members.iter().map(|m| m.uid).collect(),
            bonuses,
            breakdowns,
            leader,
            scope: party_scope(check.scope),
        })
    }

    fn preview(&self, check: &ChoiceCheck, speaker: EntityUid) -> Option<CheckPreview> {
        let setup = self.check_setup(check, speaker)?;
        let result = check_party(
            &setup.bonuses,
            setup.leader,
            setup.scope,
            SkillCheckDifficulty::D20(check.dc),
            &mut |_| 10,
        )?;
        let bonus = *setup.bonuses.get(result.member)?;
        Some(CheckPreview {
            dc: check.dc,
            bonus,
            breakdown: setup.breakdowns.get(result.member)?.clone(),
            success_chance_percent: success_chance_percent(bonus, check.dc),
            member: *setup.uids.get(result.member)?,
        })
    }

    fn roll_check(&mut self, check: &ChoiceCheck, speaker: EntityUid) -> Option<Rolled> {
        let setup = self.check_setup(check, speaker)?;
        let rng = &mut self.rng;
        let result = check_party(
            &setup.bonuses,
            setup.leader,
            setup.scope,
            SkillCheckDifficulty::D20(check.dc),
            &mut |sides| rng.random_range(1..=sides),
        )?;
        Some(Rolled {
            member: *setup.uids.get(result.member)?,
            natural: result.roll.unwrap_or(0),
            bonus: *setup.bonuses.get(result.member)?,
            breakdown: setup.breakdowns.get(result.member)?.clone(),
            success: result.success,
        })
    }

    fn speaker_context(&self, speaker: EntityUid) -> SpeakerContext<'_> {
        let member = self.party.as_ref().and_then(|p| p.member(speaker));
        SpeakerContext::new(self, member)
    }

    pub(crate) fn end_session(&mut self, events: &mut Vec<GameEvent>) {
        if let Some(session) = self.dialogue.session.take() {
            events.push(dialogue_event(DialogueEvent::Ended {
                tree_id: session.tree_id,
            }));
        }
    }

    /// Emits `NodeShown` for the session's current node, or ends the session
    /// when nothing can be answered.
    fn show_node(&mut self, tree: &DialogueTree, events: &mut Vec<GameEvent>) {
        let Some(session) = self.dialogue.session.clone() else {
            return;
        };
        let Some(node) = tree.nodes.get(&session.node) else {
            self.end_session(events);
            return;
        };
        let ctx = self.speaker_context(session.speaker);
        let choices: Vec<ChoiceView> = tree
            .available_choices(session.node, &ctx)
            .into_iter()
            .map(|(index, choice)| ChoiceView {
                index,
                text: choice.text.clone(),
                tags: choice.tags(),
                preview: choice
                    .check
                    .as_ref()
                    .and_then(|c| self.preview(c, session.speaker)),
            })
            .collect();
        let empty = choices.is_empty();
        events.push(dialogue_event(DialogueEvent::NodeShown {
            node: session.node,
            speaker: node.speaker.clone().unwrap_or_else(|| tree.speaker.clone()),
            text: node.text.clone(),
            active_member: session.speaker,
            choices,
        }));
        if empty {
            self.end_session(events);
        }
    }

    fn begin_dialogue(
        &mut self,
        tree_id: ContentId,
        npc: Option<EntityUid>,
        events: &mut Vec<GameEvent>,
    ) {
        if self.dialogue_active() {
            events.push(crate::simulation::rejected("already in a conversation"));
            return;
        }
        if self.combat_active() {
            events.push(crate::simulation::rejected(
                "not while a fight is under way",
            ));
            return;
        }
        let Some(party) = &self.party else {
            events.push(crate::simulation::rejected("there is no party"));
            return;
        };
        let speaker = party.lead_member_uid();
        let rules = self.rules.clone();
        let Some(tree) = rules.dialogues.get(&tree_id) else {
            events.push(crate::simulation::rejected(&format!(
                "unknown dialogue '{tree_id}'"
            )));
            return;
        };
        let step = tree.start(&self.speaker_context(speaker));
        let step = match step {
            Ok(step) => step,
            Err(error) => {
                events.push(crate::simulation::rejected(&error.to_string()));
                return;
            }
        };
        self.orders.clear();
        self.steer = [0.0; 2];
        self.velocities.clear();
        for actor in &mut self.actors {
            actor.speed_mps = 0.0;
        }
        self.dialogue.session = Some(Session {
            tree_id: tree_id.clone(),
            node: tree.root,
            speaker,
            npc,
        });
        events.push(dialogue_event(DialogueEvent::Started {
            tree_id,
            speaker_name: tree.speaker.clone(),
            npc_uid: npc,
        }));
        events.extend(self.apply_dialogue_actions(&step.actions));
        self.show_node(tree, events);
    }

    fn choose_reply(&mut self, index: usize, events: &mut Vec<GameEvent>) {
        let Some(session) = self.dialogue.session.clone() else {
            events.push(crate::simulation::rejected("no conversation is under way"));
            return;
        };
        let rules = self.rules.clone();
        let Some(tree) = rules.dialogues.get(&session.tree_id) else {
            self.end_session(events);
            return;
        };
        let choice: Option<DialogueChoice> = tree
            .available_choices(session.node, &self.speaker_context(session.speaker))
            .into_iter()
            .find(|(i, _)| *i == index)
            .map(|(_, c)| c.clone());
        let Some(choice) = choice else {
            events.push(crate::simulation::rejected("that reply is not available"));
            return;
        };
        let (next, actions) = if let Some(check) = &choice.check {
            let Some(rolled) = self.roll_check(check, session.speaker) else {
                events.push(crate::simulation::rejected("nobody can attempt that"));
                return;
            };
            let label = choice
                .tags()
                .first()
                .map(acrux_domain::dialogue::ChoiceTag::label)
                .unwrap_or_default();
            events.push(dialogue_event(DialogueEvent::CheckRolled {
                member: rolled.member,
                label,
                natural: rolled.natural,
                bonus: rolled.bonus,
                breakdown: rolled.breakdown.clone(),
                total: i32::from(rolled.natural) + rolled.bonus,
                dc: check.dc,
                success: rolled.success,
            }));
            let (next, outcome) = if rolled.success {
                (check.on_success, &check.success_actions)
            } else {
                (check.on_failure, &check.failure_actions)
            };
            let mut actions: Vec<DialogueAction> = choice.actions.clone();
            actions.extend(outcome.iter().cloned());
            actions.extend(tree.entry_actions(next));
            (next, actions)
        } else {
            match tree.choose(session.node, index, &self.speaker_context(session.speaker)) {
                Ok(step) => (step.node, step.actions),
                Err(error) => {
                    events.push(crate::simulation::rejected(&error.to_string()));
                    return;
                }
            }
        };
        events.extend(self.apply_dialogue_actions(&actions));
        match next {
            Some(node) => {
                if let Some(s) = self.dialogue.session.as_mut() {
                    s.node = node;
                }
                self.show_node(tree, events);
            }
            None => self.end_session(events),
        }
    }

    fn switch_speaker(&mut self, member: EntityUid, events: &mut Vec<GameEvent>) {
        let Some(session) = self.dialogue.session.clone() else {
            events.push(crate::simulation::rejected("no conversation is under way"));
            return;
        };
        let Some(party) = &self.party else {
            return;
        };
        let Some(candidate) = party.member(member) else {
            events.push(crate::simulation::rejected("that is not a party member"));
            return;
        };
        if !alive(candidate) {
            events.push(crate::simulation::rejected("that member cannot speak"));
            return;
        }
        let anchor = session
            .npc
            .and_then(|n| self.interactables.get(&n))
            .map_or(party.lead().position, |i| i.position);
        if candidate.position.distance_xz(anchor) > SPEAKER_SWITCH_RANGE_M {
            events.push(crate::simulation::rejected("that member is too far away"));
            return;
        }
        if let Some(s) = self.dialogue.session.as_mut() {
            s.speaker = member;
        }
        events.push(dialogue_event(DialogueEvent::SpeakerChanged { member }));
        let rules = self.rules.clone();
        if let Some(tree) = rules.dialogues.get(&session.tree_id) {
            self.show_node(tree, events);
        }
    }

    /// Handles a [`GameCommand::Dialogue`](acrux_protocol::GameCommand::Dialogue).
    pub(crate) fn handle_dialogue(
        &mut self,
        command: DialogueCommand,
        events: &mut Vec<GameEvent>,
    ) {
        match command {
            DialogueCommand::Begin { tree_id, npc_uid } => {
                self.begin_dialogue(tree_id, npc_uid, events);
            }
            DialogueCommand::Choose { index } => self.choose_reply(index, events),
            DialogueCommand::SwitchSpeaker { member } => self.switch_speaker(member, events),
            DialogueCommand::End => {
                if self.dialogue_active() {
                    self.end_session(events);
                } else {
                    events.push(crate::simulation::rejected("no conversation is under way"));
                }
            }
        }
    }

    /// Opens the NPC's dialogue when this step's events show the party
    /// interacting with an NPC whose definition has a `dialogue_id`.
    pub(crate) fn start_dialogue_from_events(&mut self, events: &mut Vec<GameEvent>) {
        if self.dialogue_active() {
            return;
        }
        let target = events.iter().find_map(|e| match e {
            GameEvent::Interacted {
                target_uid,
                kind: InteractableKind::Npc,
                ..
            } => Some(*target_uid),
            _ => None,
        });
        let tree = target.and_then(|uid| {
            let definition = self.dialogue.npc_defs.get(&uid)?;
            self.rules.npcs.get(definition)?.dialogue_id.clone()
        });
        if let (Some(uid), Some(tree_id)) = (target, tree) {
            self.begin_dialogue(tree_id, Some(uid), events);
        }
    }
}
