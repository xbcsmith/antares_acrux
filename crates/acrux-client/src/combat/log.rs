// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Combat log wording.

use acrux_domain::types::EntityUid;
use acrux_protocol::combat::{CombatEvent, CombatOutcome, EffectResult, SpellAim};

fn effect_text(effect: &EffectResult) -> Option<String> {
    Some(match effect {
        EffectResult::Damage(n) => format!("{n} damage"),
        EffectResult::Heal(n) => format!("heals {n}"),
        EffectResult::Resurrected(n) => format!("rises with {n} HP"),
        EffectResult::Resisted => "resists".to_string(),
        EffectResult::Immune(id) => format!("is immune to {id}"),
        EffectResult::Condition(id) => format!("is {id}"),
        EffectResult::Cure(id) => format!("is cured of {id}"),
        EffectResult::Leaped | EffectResult::Buffed => return None,
    })
}

/// The combat log lines for one event. `name` resolves a combatant's name.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::log::log_lines;
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::combat::CombatEvent;
///
/// let lines = log_lines(&CombatEvent::RoundStarted { round: 2 }, &|_| String::new());
/// assert_eq!(lines, ["Round 2."]);
/// let _ = EntityUid::new();
/// ```
#[must_use]
pub fn log_lines(event: &CombatEvent, name: &dyn Fn(EntityUid) -> String) -> Vec<String> {
    match event {
        CombatEvent::Started { order, .. } => vec![format!(
            "Combat begins: {}.",
            order
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )],
        CombatEvent::Joined { slot, .. } => vec![format!("{} joins the fight.", slot.name)],
        CombatEvent::RoundStarted { round } => vec![format!("Round {round}.")],
        CombatEvent::TurnStarted { uid, .. } => vec![format!("{}'s turn.", name(*uid))],
        CombatEvent::Moved {
            uid,
            spent_m,
            truncated,
            ..
        } => vec![format!(
            "{} moves {spent_m:.1} m{}.",
            name(*uid),
            if *truncated {
                " and runs out of movement"
            } else {
                ""
            }
        )],
        CombatEvent::OpportunityAttack { attacker, target } => vec![format!(
            "{} gets an opportunity attack on {}.",
            name(*attacker),
            name(*target)
        )],
        CombatEvent::AttackResolved {
            attacker,
            target,
            weapon,
            natural,
            total,
            armor_class,
            hit,
            critical,
            damage,
            ..
        } => {
            let roll = format!("(rolled {natural}, {total} vs AC {armor_class})");
            vec![if !*hit {
                format!(
                    "{} misses {} with {weapon} {roll}.",
                    name(*attacker),
                    name(*target)
                )
            } else if *critical {
                format!(
                    "{} critically hits {} with {weapon} for {damage} {roll}!",
                    name(*attacker),
                    name(*target)
                )
            } else {
                format!(
                    "{} hits {} with {weapon} for {damage} {roll}.",
                    name(*attacker),
                    name(*target)
                )
            }]
        }
        CombatEvent::SpellCast {
            caster,
            spell_id,
            aim,
            results,
        } => {
            let at = match aim {
                SpellAim::Entity(uid) => format!(" at {}", name(*uid)),
                SpellAim::Point(_) => String::new(),
            };
            let mut lines = vec![format!("{} casts {spell_id}{at}.", name(*caster))];
            for (uid, effects) in results {
                let text: Vec<_> = effects.iter().filter_map(effect_text).collect();
                if !text.is_empty() {
                    lines.push(format!("  {}: {}.", name(*uid), text.join(", ")));
                }
            }
            lines
        }
        CombatEvent::ItemUsed {
            uid,
            item_id,
            target,
            ..
        } => vec![format!(
            "{} uses {item_id} on {}.",
            name(*uid),
            name(*target)
        )],
        CombatEvent::ConditionChanged {
            uid,
            condition_id,
            applied,
        } => vec![format!(
            "{} {} {condition_id}.",
            name(*uid),
            if *applied { "is now" } else { "is no longer" }
        )],
        CombatEvent::OverTime {
            uid,
            damage,
            healing,
        } => {
            let mut parts = Vec::new();
            if *damage > 0 {
                parts.push(format!("takes {damage} damage"));
            }
            if *healing > 0 {
                parts.push(format!("recovers {healing}"));
            }
            if parts.is_empty() {
                Vec::new()
            } else {
                vec![format!("{} {} over time.", name(*uid), parts.join(" and "))]
            }
        }
        CombatEvent::ManeuverUsed { uid, maneuver, .. } => {
            vec![format!("{} uses {maneuver:?}.", name(*uid))]
        }
        CombatEvent::StanceChanged {
            uid,
            maneuver,
            active,
        } => vec![format!(
            "{} {} {maneuver:?}.",
            name(*uid),
            if *active { "takes" } else { "leaves" }
        )],
        CombatEvent::ActorDied { uid } => vec![format!("{} falls.", name(*uid))],
        CombatEvent::ActorFled { uid } => vec![format!("{} flees.", name(*uid))],
        CombatEvent::Ended {
            outcome, summary, ..
        } => {
            let mut lines = vec![match outcome {
                CombatOutcome::Victory => "Victory!".to_string(),
                CombatOutcome::Defeat => "The party is defeated.".to_string(),
                CombatOutcome::Fled => "The party escapes.".to_string(),
            }];
            if summary.experience > 0 || summary.gold > 0 {
                lines.push(format!(
                    "Gained {} XP and {} gold.",
                    summary.experience, summary.gold
                ));
            }
            for item in &summary.items {
                lines.push(format!("Found {item}."));
            }
            for (uid, level) in &summary.level_ups {
                lines.push(format!("{} reaches level {level}!", name(*uid)));
            }
            lines
        }
        CombatEvent::TurnEnded { .. }
        | CombatEvent::ResourcesChanged { .. }
        | CombatEvent::HealthChanged { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_lines_with_attack_outcomes_words_each_distinctly() {
        let (a, b) = (EntityUid::new(), EntityUid::new());
        let attack = |hit, critical| CombatEvent::AttackResolved {
            attacker: a,
            target: b,
            weapon: "Sword".into(),
            natural: 12,
            total: 17,
            armor_class: 14,
            hit,
            critical,
            damage: 6,
            cover_bonus: 0,
            elevation_bonus: 0,
            ranged: false,
        };
        let name = |uid: EntityUid| {
            if uid == a {
                "Ada".to_string()
            } else {
                "Imp".to_string()
            }
        };
        let cases = [
            (attack(false, false), "Ada misses Imp"),
            (attack(true, false), "Ada hits Imp with Sword for 6"),
            (attack(true, true), "Ada critically hits Imp"),
        ];
        for (event, expected) in cases {
            let lines = log_lines(&event, &name);
            assert!(lines[0].starts_with(expected), "{}", lines[0]);
        }
    }
}
