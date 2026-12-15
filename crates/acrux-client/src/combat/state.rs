// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The client's picture of the running encounter, rebuilt from
//! [`CombatEvent`]s. Pure data, so it is testable without an engine.

use acrux_domain::types::EntityUid;
use acrux_protocol::combat::{CombatEvent, CombatOutcome, InitiativeSlot};
use bevy::prelude::Resource;
use std::collections::HashMap;

/// One portrait in the initiative ribbon.
#[derive(Debug, Clone, PartialEq)]
pub struct RibbonEntry {
    /// Combatant.
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Rolled initiative total.
    pub initiative: i32,
    /// Whether the combatant fights for the party.
    pub is_party: bool,
    /// Dead or fled; shown greyed out.
    pub out: bool,
}

impl From<&InitiativeSlot> for RibbonEntry {
    fn from(slot: &InitiativeSlot) -> Self {
        Self {
            uid: slot.uid,
            name: slot.name.clone(),
            initiative: slot.initiative,
            is_party: slot.is_party,
            out: false,
        }
    }
}

/// What a combatant has left this turn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TurnBar {
    /// Movement budget for the turn in meters.
    pub movement_budget_m: f32,
    /// Movement left in meters.
    pub movement_remaining_m: f32,
    /// Action available.
    pub action: bool,
    /// Bonus Action available.
    pub bonus_action: bool,
    /// Reaction available.
    pub reaction: bool,
}

/// Everything the combat HUD draws, kept current by [`CombatView::apply`].
#[derive(Resource, Debug, Clone, Default)]
pub struct CombatView {
    /// An encounter is running.
    pub active: bool,
    /// Current round, from 1.
    pub round: u32,
    /// Initiative order, highest first.
    pub order: Vec<RibbonEntry>,
    /// Whose turn it is.
    pub current: Option<EntityUid>,
    /// Remaining turn resources by combatant.
    pub bars: HashMap<EntityUid, TurnBar>,
    /// `(hp, max_hp)` by combatant, as last reported.
    pub health: HashMap<EntityUid, (u32, u32)>,
    /// Active condition ids by combatant.
    pub conditions: HashMap<EntityUid, Vec<String>>,
    /// Display names by combatant, kept after they leave the order.
    pub names: HashMap<EntityUid, String>,
    /// How the last encounter ended, until the next starts.
    pub outcome: Option<CombatOutcome>,
}

impl CombatView {
    /// Whether the combatant whose turn it is fights for the party.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::combat::CombatView;
    ///
    /// assert!(!CombatView::default().is_party_turn());
    /// ```
    #[must_use]
    pub fn is_party_turn(&self) -> bool {
        self.active
            && self
                .current
                .and_then(|uid| self.order.iter().find(|e| e.uid == uid))
                .is_some_and(|e| e.is_party && !e.out)
    }

    /// The name recorded for `uid`, or `"Someone"`.
    #[must_use]
    pub fn name(&self, uid: EntityUid) -> String {
        self.names
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| "Someone".to_string())
    }

    fn remember(&mut self, slot: &InitiativeSlot) {
        self.names.insert(slot.uid, slot.name.clone());
    }

    fn mark_out(&mut self, uid: EntityUid) {
        if let Some(entry) = self.order.iter_mut().find(|e| e.uid == uid) {
            entry.out = true;
        }
    }

    /// Folds one event into the view.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::combat::CombatView;
    /// use acrux_domain::types::EntityUid;
    /// use acrux_protocol::combat::{CombatEvent, InitiativeSlot};
    ///
    /// let slot = |name: &str, initiative| InitiativeSlot {
    ///     uid: EntityUid::new(),
    ///     name: name.into(),
    ///     initiative,
    ///     is_party: true,
    /// };
    /// let (a, b) = (slot("Ada", 18), slot("Bo", 9));
    /// let mut view = CombatView::default();
    /// view.apply(&CombatEvent::Started {
    ///     encounter_uid: EntityUid::new(),
    ///     order: vec![a.clone(), b],
    /// });
    /// assert_eq!(view.order.len(), 2);
    /// view.apply(&CombatEvent::Joined { slot: slot("Imp", 12), order_index: 1 });
    /// assert_eq!(view.order[1].name, "Imp");
    /// ```
    pub fn apply(&mut self, event: &CombatEvent) {
        match event {
            CombatEvent::Started { order, .. } => {
                *self = Self {
                    active: true,
                    round: 1,
                    order: order.iter().map(RibbonEntry::from).collect(),
                    ..Self::default()
                };
                for slot in order {
                    self.remember(slot);
                }
            }
            CombatEvent::Joined { slot, order_index } => {
                self.remember(slot);
                let index = (*order_index).min(self.order.len());
                self.order.insert(index, RibbonEntry::from(slot));
            }
            CombatEvent::RoundStarted { round } => self.round = *round,
            CombatEvent::TurnStarted {
                uid,
                round,
                movement_budget_m,
            } => {
                self.current = Some(*uid);
                self.round = *round;
                self.bars.insert(
                    *uid,
                    TurnBar {
                        movement_budget_m: *movement_budget_m,
                        movement_remaining_m: *movement_budget_m,
                        action: true,
                        bonus_action: true,
                        reaction: true,
                    },
                );
            }
            CombatEvent::ResourcesChanged {
                uid,
                movement_remaining_m,
                action,
                bonus_action,
                reaction,
            } => {
                let bar = self.bars.entry(*uid).or_default();
                bar.movement_remaining_m = *movement_remaining_m;
                bar.movement_budget_m = bar.movement_budget_m.max(*movement_remaining_m);
                (bar.action, bar.bonus_action, bar.reaction) = (*action, *bonus_action, *reaction);
            }
            CombatEvent::HealthChanged { uid, hp, max_hp } => {
                let was_down = self.health.get(uid).is_some_and(|(old, _)| *old == 0);
                self.health.insert(*uid, (*hp, *max_hp));
                if was_down
                    && *hp > 0
                    && let Some(entry) = self.order.iter_mut().find(|e| e.uid == *uid)
                {
                    entry.out = false;
                }
            }
            CombatEvent::ConditionChanged {
                uid,
                condition_id,
                applied,
            } => {
                let list = self.conditions.entry(*uid).or_default();
                let id = condition_id.to_string();
                list.retain(|c| *c != id);
                if *applied {
                    list.push(id);
                }
            }
            CombatEvent::ActorDied { uid } | CombatEvent::ActorFled { uid } => self.mark_out(*uid),
            CombatEvent::Ended { outcome, .. } => {
                self.active = false;
                self.current = None;
                self.outcome = Some(*outcome);
            }
            CombatEvent::TurnEnded { .. }
            | CombatEvent::Moved { .. }
            | CombatEvent::OpportunityAttack { .. }
            | CombatEvent::AttackResolved { .. }
            | CombatEvent::SpellCast { .. }
            | CombatEvent::ManeuverUsed { .. }
            | CombatEvent::StanceChanged { .. }
            | CombatEvent::ItemUsed { .. }
            | CombatEvent::OverTime { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::types::ContentId;

    fn slot(name: &str, initiative: i32, is_party: bool) -> InitiativeSlot {
        InitiativeSlot {
            uid: EntityUid::new(),
            name: name.to_string(),
            initiative,
            is_party,
        }
    }

    #[test]
    fn test_apply_with_join_inserts_at_index_and_keeps_current_turn() {
        let (a, b, imp) = (
            slot("Ada", 18, true),
            slot("Bo", 9, false),
            slot("Imp", 12, false),
        );
        let mut view = CombatView::default();
        view.apply(&CombatEvent::Started {
            encounter_uid: EntityUid::new(),
            order: vec![a.clone(), b.clone()],
        });
        view.apply(&CombatEvent::TurnStarted {
            uid: b.uid,
            round: 1,
            movement_budget_m: 9.0,
        });
        view.apply(&CombatEvent::Joined {
            slot: imp.clone(),
            order_index: 1,
        });
        let names: Vec<_> = view.order.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Ada", "Imp", "Bo"]);
        assert_eq!(view.current, Some(b.uid));
        assert!(!view.is_party_turn());
        // A join past the end appends instead of panicking.
        view.apply(&CombatEvent::Joined {
            slot: slot("Late", 1, false),
            order_index: 99,
        });
        assert_eq!(view.order.last().map(|e| e.name.as_str()), Some("Late"));
    }

    #[test]
    fn test_apply_with_deaths_conditions_and_end_updates_flags() {
        let a = slot("Ada", 18, true);
        let mut view = CombatView::default();
        view.apply(&CombatEvent::Started {
            encounter_uid: EntityUid::new(),
            order: vec![a.clone()],
        });
        let Ok(poison) = ContentId::new("poisoned") else {
            panic!("valid id");
        };
        let change = |applied| CombatEvent::ConditionChanged {
            uid: a.uid,
            condition_id: poison.clone(),
            applied,
        };
        view.apply(&change(true));
        view.apply(&change(true));
        assert_eq!(view.conditions[&a.uid], ["poisoned"]);
        view.apply(&change(false));
        assert!(view.conditions[&a.uid].is_empty());
        view.apply(&CombatEvent::HealthChanged {
            uid: a.uid,
            hp: 0,
            max_hp: 10,
        });
        view.apply(&CombatEvent::ActorDied { uid: a.uid });
        assert!(view.order[0].out);
        view.apply(&CombatEvent::HealthChanged {
            uid: a.uid,
            hp: 5,
            max_hp: 10,
        });
        assert!(!view.order[0].out);
        view.apply(&CombatEvent::Ended {
            encounter_uid: EntityUid::new(),
            outcome: CombatOutcome::Victory,
            summary: acrux_protocol::combat::CombatSummary::default(),
        });
        assert!(!view.active);
        assert_eq!(view.outcome, Some(CombatOutcome::Victory));
    }
}
