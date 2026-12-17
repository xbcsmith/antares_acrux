// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Floating damage numbers: which combat events produce them and how each
//! kind is worded and colored.

use acrux_domain::types::EntityUid;
use acrux_protocol::combat::{CombatEvent, EffectResult};

/// Look of a floating number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    /// Ordinary damage.
    Damage,
    /// Critical hit damage.
    Critical,
    /// A missed attack or a resisted effect.
    Miss,
    /// Healing.
    Heal,
    /// A condition was applied or cured.
    Status,
}

impl NumberKind {
    /// Text color, `[r, g, b]`.
    #[must_use]
    pub const fn color(self) -> [f32; 3] {
        match self {
            Self::Damage => [0.95, 0.35, 0.30],
            Self::Critical => [1.0, 0.80, 0.15],
            Self::Miss => [0.72, 0.72, 0.72],
            Self::Heal => [0.40, 0.90, 0.50],
            Self::Status => [0.65, 0.55, 0.95],
        }
    }
}

/// A number or word that rises from a combatant and fades.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingNumber {
    /// Combatant it rises from.
    pub target: EntityUid,
    /// What it shows, such as `12`, `12!`, or `Miss`.
    pub text: String,
    /// Look.
    pub kind: NumberKind,
    /// Extra note: `cover` or `high ground` when that modified the attack.
    pub tag: Option<&'static str>,
}

fn from_effect(target: EntityUid, effect: &EffectResult) -> Option<FloatingNumber> {
    let (text, kind) = match effect {
        EffectResult::Damage(n) => (n.to_string(), NumberKind::Damage),
        EffectResult::Heal(n) | EffectResult::Resurrected(n) => (format!("+{n}"), NumberKind::Heal),
        EffectResult::Resisted => ("Resisted".to_string(), NumberKind::Miss),
        EffectResult::Immune(_) => ("Immune".to_string(), NumberKind::Miss),
        EffectResult::Condition(id) => (id.to_string().replace('_', " "), NumberKind::Status),
        EffectResult::Cure(id) => (
            format!("Cured {}", id.to_string().replace('_', " ")),
            NumberKind::Status,
        ),
        EffectResult::Leaped | EffectResult::Buffed => return None,
    };
    Some(FloatingNumber {
        target,
        text,
        kind,
        tag: None,
    })
}

/// The floating numbers one event should spawn.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::numbers::{NumberKind, floating_numbers};
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::combat::CombatEvent;
///
/// let (attacker, target) = (EntityUid::new(), EntityUid::new());
/// let miss = CombatEvent::AttackResolved {
///     attacker,
///     target,
///     weapon: "Sword".into(),
///     natural: 3,
///     total: 5,
///     armor_class: 14,
///     hit: false,
///     critical: false,
///     damage: 0,
///     cover_bonus: 0,
///     elevation_bonus: 0,
///     ranged: false,
/// };
/// assert_eq!(floating_numbers(&miss)[0].kind, NumberKind::Miss);
/// ```
#[must_use]
pub fn floating_numbers(event: &CombatEvent) -> Vec<FloatingNumber> {
    match event {
        CombatEvent::AttackResolved {
            target,
            hit,
            critical,
            damage,
            cover_bonus,
            elevation_bonus,
            ..
        } => {
            let tag = if *cover_bonus > 0 {
                Some("cover")
            } else if *elevation_bonus > 0 {
                Some("high ground")
            } else {
                None
            };
            let (text, kind) = match (*hit, *critical) {
                (false, _) => ("Miss".to_string(), NumberKind::Miss),
                (true, true) => (format!("{damage}!"), NumberKind::Critical),
                (true, false) => (damage.to_string(), NumberKind::Damage),
            };
            vec![FloatingNumber {
                target: *target,
                text,
                kind,
                tag,
            }]
        }
        CombatEvent::SpellCast { results, .. } => results
            .iter()
            .flat_map(|(uid, effects)| effects.iter().filter_map(|e| from_effect(*uid, e)))
            .collect(),
        CombatEvent::ItemUsed {
            target, results, ..
        } => results
            .iter()
            .filter_map(|e| from_effect(*target, e))
            .collect(),
        CombatEvent::OverTime {
            uid,
            damage,
            healing,
        } => {
            let mut out = Vec::new();
            if *damage > 0 {
                out.extend(from_effect(*uid, &EffectResult::Damage(*damage)));
            }
            if *healing > 0 {
                out.extend(from_effect(*uid, &EffectResult::Heal(*healing)));
            }
            out
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attack(hit: bool, critical: bool, cover: i32, elevation: i32) -> CombatEvent {
        CombatEvent::AttackResolved {
            attacker: EntityUid::new(),
            target: EntityUid::new(),
            weapon: "Sword".into(),
            natural: 10,
            total: 15,
            armor_class: 12,
            hit,
            critical,
            damage: 7,
            cover_bonus: cover,
            elevation_bonus: elevation,
            ranged: false,
        }
    }

    #[test]
    fn test_floating_numbers_with_attack_outcomes_classifies_each() {
        let cases = [
            (attack(false, false, 0, 0), "Miss", NumberKind::Miss, None),
            (attack(true, false, 0, 0), "7", NumberKind::Damage, None),
            (attack(true, true, 0, 0), "7!", NumberKind::Critical, None),
            (
                attack(true, false, 2, 0),
                "7",
                NumberKind::Damage,
                Some("cover"),
            ),
            (
                attack(true, false, 0, 2),
                "7",
                NumberKind::Damage,
                Some("high ground"),
            ),
        ];
        for (event, text, kind, tag) in cases {
            let numbers = floating_numbers(&event);
            assert_eq!(numbers.len(), 1);
            assert_eq!(
                (numbers[0].text.as_str(), numbers[0].kind, numbers[0].tag),
                (text, kind, tag)
            );
        }
    }

    #[test]
    fn test_floating_numbers_with_spell_and_over_time_effects_maps_each_result() {
        let target = EntityUid::new();
        let spell = CombatEvent::SpellCast {
            caster: EntityUid::new(),
            spell_id: acrux_domain::types::ContentId::new("fireball").unwrap_or_else(|_| {
                panic!("valid id");
            }),
            aim: acrux_protocol::combat::SpellAim::Entity(target),
            results: vec![(
                target,
                vec![
                    EffectResult::Damage(9),
                    EffectResult::Heal(4),
                    EffectResult::Resisted,
                    EffectResult::Buffed,
                ],
            )],
        };
        let kinds: Vec<_> = floating_numbers(&spell).iter().map(|n| n.kind).collect();
        assert_eq!(
            kinds,
            [NumberKind::Damage, NumberKind::Heal, NumberKind::Miss]
        );
        let dot = CombatEvent::OverTime {
            uid: target,
            damage: 3,
            healing: 0,
        };
        assert_eq!(floating_numbers(&dot).len(), 1);
    }
}
