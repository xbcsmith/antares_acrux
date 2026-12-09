// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Companion approval, personal quest chains, exploration banter, and camp
//! scenes.

use crate::Simulation;
use acrux_domain::banter::{BanterContext, BanterLine, next_banter};
use acrux_domain::companion::{ApprovalTier, CompanionApproval, CompanionDefinition};
use acrux_domain::quest::{QuestEngine, QuestError};
use acrux_domain::types::{ContentId, EntityUid, TimeOfDay};
use acrux_protocol::GameEvent;
use acrux_protocol::companion::CompanionEvent;
use std::sync::Arc;

/// Seconds of simulated exploration time between banter checks.
pub const BANTER_CHECK_INTERVAL_SECS: f32 = 30.0;

/// The simulation as the banter scheduler sees it.
struct SimBanterContext<'a> {
    sim: &'a Simulation,
}

impl BanterContext for SimBanterContext<'_> {
    fn area(&self) -> Option<&ContentId> {
        self.sim.current_area()
    }

    fn time_of_day(&self) -> TimeOfDay {
        self.sim.time.time_of_day()
    }

    fn has_member(&self, id: &ContentId) -> bool {
        let character = self
            .sim
            .rules
            .companions
            .get(id)
            .map_or(id, |d| &d.character_id);
        self.sim.in_party(character)
    }

    fn tier(&self, id: &ContentId) -> Option<ApprovalTier> {
        let companion = self.sim.resolve_companion(id.as_str())?;
        Some(self.sim.companion_tier(&companion))
    }

    fn flag(&self, flag: &str) -> bool {
        self.sim.flags().get(flag)
    }
}

impl Simulation {
    /// Whether the party member with authored id `character_id` is in the party.
    fn in_party(&self, character_id: &ContentId) -> bool {
        self.party
            .iter()
            .flat_map(|p| p.members())
            .any(|m| &m.id == character_id)
    }

    /// Resolves a companion definition id, or a party member id mapped
    /// through `character_id`, to the definition id.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// assert!(sim.resolve_companion("sera").is_none());
    /// ```
    #[must_use]
    pub fn resolve_companion(&self, reference: &str) -> Option<ContentId> {
        let id = ContentId::new(reference).ok()?;
        let companions = &self.rules.companions;
        companions
            .get(&id)
            .or_else(|| companions.by_character(&id))
            .map(|d| d.id.clone())
    }

    /// Current approval of a companion: the stored value, else the
    /// definition's starting approval, else zero for an unknown companion.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// assert_eq!(sim.companion_approval(&ContentId::new("sera").expect("slug")), 0);
    /// ```
    #[must_use]
    pub fn companion_approval(&self, id: &ContentId) -> i16 {
        self.economy
            .companions
            .approvals
            .get(id)
            .copied()
            .unwrap_or_else(|| {
                self.rules
                    .companions
                    .get(id)
                    .map_or(0, |d| d.starting_approval)
            })
    }

    /// Disposition tier of a companion, honouring its threshold override.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::companion::ApprovalTier;
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(1);
    /// let tier = sim.companion_tier(&ContentId::new("sera").expect("slug"));
    /// assert_eq!(tier, ApprovalTier::Neutral);
    /// ```
    #[must_use]
    pub fn companion_tier(&self, id: &ContentId) -> ApprovalTier {
        let approval = self.companion_approval(id);
        self.rules.companions.get(id).map_or_else(
            || ApprovalTier::from_approval(approval),
            |d| d.tier_of(approval),
        )
    }

    /// Changes a companion's approval, clamped to `-100..=100`. Emits
    /// `ApprovalChanged` (when the value moved), `TierChanged` on a tier
    /// transition, and starts any personal quest that became available.
    /// An unknown companion yields no events.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(1);
    /// assert!(sim.modify_companion_approval(&ContentId::new("sera").expect("slug"), 5).is_empty());
    /// ```
    pub fn modify_companion_approval(&mut self, id: &ContentId, delta: i16) -> Vec<GameEvent> {
        let mut events = Vec::new();
        let Some(def) = self.rules.companions.get(id) else {
            return events;
        };
        let thresholds = def.tier_thresholds.unwrap_or_default();
        let mut approval = CompanionApproval {
            value: self.companion_approval(id),
        };
        let change = approval.modify_with(delta, &thresholds);
        self.economy
            .companions
            .approvals
            .insert(id.clone(), approval.value);
        if change.to_value != change.from_value {
            events.push(GameEvent::Companion(CompanionEvent::ApprovalChanged {
                companion_id: id.clone(),
                delta: change.to_value - change.from_value,
                approval: change.to_value,
                tier: change.to_tier,
            }));
        }
        if change.tier_changed() {
            events.push(GameEvent::Companion(CompanionEvent::TierChanged {
                companion_id: id.clone(),
                from: change.from_tier,
                to: change.to_tier,
            }));
        }
        self.unlock_personal_quests(id, &mut events);
        events
    }

    /// Starts every personal quest of `id` whose tier is reached and whose
    /// predecessor in the chain is completed.
    fn unlock_personal_quests(&mut self, id: &ContentId, events: &mut Vec<GameEvent>) {
        let rules = Arc::clone(&self.rules);
        let Some(def) = rules.companions.get(id) else {
            return;
        };
        let tier = self.companion_tier(id);
        let level = self.lead_level();
        for (index, hook) in def.personal_quests.iter().enumerate() {
            if self
                .economy
                .companions
                .unlocked_quests
                .contains(&hook.quest_id)
            {
                continue;
            }
            let predecessor_done = index
                .checked_sub(1)
                .and_then(|i| def.personal_quests.get(i))
                .is_none_or(|prev| self.economy.quest_log.is_completed(&prev.quest_id));
            if tier < hook.min_tier || !predecessor_done {
                break;
            }
            let started = QuestEngine::new(&rules.quests).start(
                &mut self.economy.quest_log,
                &hook.quest_id,
                level,
            );
            match started {
                Ok(()) => {
                    events.push(GameEvent::Companion(
                        CompanionEvent::PersonalQuestUnlocked {
                            companion_id: id.clone(),
                            quest_id: hook.quest_id.clone(),
                        },
                    ));
                }
                // Started by other means already: the chain moves on.
                Err(QuestError::AlreadyStarted(_)) => {}
                // Not startable yet (level, prerequisite) or unknown: retry later.
                Err(_) => break,
            }
            self.economy
                .companions
                .unlocked_quests
                .insert(hook.quest_id.clone());
        }
    }

    fn unlock_all_personal_quests(&mut self, events: &mut Vec<GameEvent>) {
        let rules = Arc::clone(&self.rules);
        for def in rules.companions.iter() {
            self.unlock_personal_quests(&def.id, events);
        }
    }

    /// Speaker display name and entity for a banter line.
    fn speaker_of(&self, speaker: &ContentId) -> (String, Option<EntityUid>) {
        let character = self
            .rules
            .companions
            .get(speaker)
            .map_or(speaker, |d| &d.character_id);
        self.party
            .iter()
            .flat_map(|p| p.members())
            .find(|m| &m.id == character)
            .map_or_else(
                || (speaker.as_str().to_string(), None),
                |m| (m.name.clone(), Some(m.uid)),
            )
    }

    fn spoken(&self, lines: &[BanterLine]) -> Vec<(String, String)> {
        lines
            .iter()
            .map(|l| (self.speaker_of(&l.speaker).0, l.text.clone()))
            .collect()
    }

    /// Runs the periodic companion checks during exploration: personal quest
    /// chains and party banter, every [`BANTER_CHECK_INTERVAL_SECS`].
    pub(crate) fn advance_companions(&mut self, dt: f32, events: &mut Vec<GameEvent>) {
        if self.party.is_none() || self.combat_active() || self.dialogue_active() {
            return;
        }
        self.economy.banter_clock += dt;
        if self.economy.banter_clock < BANTER_CHECK_INTERVAL_SECS {
            return;
        }
        self.economy.banter_clock -= BANTER_CHECK_INTERVAL_SECS;
        self.unlock_all_personal_quests(events);
        self.play_banter(events);
    }

    fn play_banter(&mut self, events: &mut Vec<GameEvent>) {
        let rules = Arc::clone(&self.rules);
        let ctx = SimBanterContext { sim: self };
        let Some(def) = next_banter(
            &rules.banter,
            &self.economy.companions.banter,
            &ctx,
            self.time,
        ) else {
            return;
        };
        let speakers: Vec<_> = def
            .lines
            .iter()
            .map(|l| self.speaker_of(&l.speaker))
            .collect();
        let event = CompanionEvent::Banter {
            banter_id: def.id.clone(),
            lines: speakers
                .iter()
                .zip(&def.lines)
                .map(|((name, _), l)| (name.clone(), l.text.clone()))
                .collect(),
            speaker_uids: speakers.into_iter().map(|(_, uid)| uid).collect(),
        };
        self.economy.companions.banter.record(&def.id, self.time);
        events.push(GameEvent::Companion(event));
    }

    /// Hook run after a completed field rest: re-checks quest chains and plays
    /// at most one eligible camp scene.
    pub(crate) fn after_field_rest(&mut self, events: &mut Vec<GameEvent>) {
        self.unlock_all_personal_quests(events);
        let rules = Arc::clone(&self.rules);
        let scene = rules
            .companions
            .iter()
            .find_map(|def| self.eligible_scene(def).map(|s| (def, s)));
        let Some((def, scene)) = scene else {
            return;
        };
        self.economy
            .companions
            .seen_scenes
            .insert((def.id.clone(), scene.id.clone()));
        events.push(GameEvent::Companion(CompanionEvent::CampScene {
            companion_id: def.id.clone(),
            scene_id: scene.id.clone(),
            dialogue_id: scene.dialogue_id.clone(),
            lines: self.spoken(&scene.lines),
        }));
    }

    fn eligible_scene<'a>(
        &self,
        def: &'a CompanionDefinition,
    ) -> Option<&'a acrux_domain::companion::CampScene> {
        if !self.in_party(&def.character_id) {
            return None;
        }
        let tier = self.companion_tier(&def.id);
        def.camp_scenes.iter().find(|scene| {
            tier >= scene.min_tier
                && !(scene.once
                    && self
                        .economy
                        .companions
                        .seen_scenes
                        .contains(&(def.id.clone(), scene.id.clone())))
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
