// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Casting validation, fizzle, and per-target effect resolution.

use super::types::{Spell, SpellContext, SpellEffect, SpellError, SpellSchool};
use crate::combat::dice::{DiceRoller, chance, roll};
use crate::combat::math::{apply_resistance, saving_throw};
use crate::conditions::BuffKind;
use crate::types::{ContentId, WorldPos};

/// What casting rules need to know about the caster.
#[derive(Debug, Clone, PartialEq)]
pub struct Caster<'a> {
    /// Character level.
    pub level: u32,
    /// Schools the class can use.
    pub schools: &'a [SpellSchool],
    /// Remaining spell points.
    pub sp: u16,
    /// Gems available.
    pub gems: u32,
    /// Silenced or incapacitated.
    pub unable: bool,
    /// In an encounter.
    pub in_combat: bool,
    /// Under open sky.
    pub outdoors: bool,
}

/// What effect resolution needs to know about one target.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpellTargetState {
    /// Resistance percentage to the spell's damage type.
    pub resistance_percent: u8,
    /// Percent chance to ignore a hostile spell entirely.
    pub magic_resistance: u8,
    /// Save modifier, including any cover bonus.
    pub save_modifier: i32,
}

/// One thing a spell did to a target.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectOutcome {
    /// The target ignored the spell.
    Resisted,
    /// Hit points lost.
    Damage(u32),
    /// Hit points restored.
    Heal(u32),
    /// Condition inflicted.
    Condition {
        /// Condition.
        condition_id: ContentId,
        /// Duration.
        rounds: u16,
    },
    /// Condition removed.
    Cure(ContentId),
    /// Party buff started.
    Buff {
        /// Kind.
        kind: BuffKind,
        /// Strength.
        magnitude: u8,
        /// Duration.
        minutes: u32,
    },
    /// Fallen ally raised.
    Resurrect(u16),
    /// Caster may move this far.
    Leap(f32),
}

/// Checks school, level, resources, and context, in that order.
///
/// A spell of level `n` needs caster level `2n - 1`.
///
/// # Errors
///
/// Returns the first [`SpellError`] that forbids the cast.
///
/// # Examples
///
/// ```
/// use acrux_domain::magic::{Caster, SpellDatabase, SpellError, SpellSchool, validate_cast};
///
/// let db = SpellDatabase::from_ron_str(
///     r#"[(id: "spark", name: "Spark", school: Sorcerer, level: 1, sp_cost: 2,
///         target: Enemy, effects: [])]"#,
/// )
/// .expect("valid RON");
/// let spell = db.iter().next().expect("one spell");
/// let caster = Caster { level: 1, schools: &[SpellSchool::Sorcerer], sp: 1, gems: 0,
///     unable: false, in_combat: true, outdoors: false };
/// assert!(matches!(validate_cast(spell, &caster), Err(SpellError::NotEnoughSp { .. })));
/// ```
pub fn validate_cast(spell: &Spell, caster: &Caster<'_>) -> Result<(), SpellError> {
    if caster.unable {
        return Err(SpellError::Unable);
    }
    if !caster.schools.contains(&spell.school) {
        return Err(SpellError::WrongSchool(spell.school));
    }
    let required = (u32::from(spell.level) * 2).saturating_sub(1);
    if caster.level < required {
        return Err(SpellError::LevelTooLow {
            level: caster.level,
            required,
        });
    }
    let allowed = match spell.context {
        SpellContext::Anytime => true,
        SpellContext::CombatOnly => caster.in_combat,
        SpellContext::ExplorationOnly => !caster.in_combat,
        SpellContext::OutdoorOnly => caster.outdoors,
    };
    if !allowed {
        return Err(SpellError::WrongContext(spell.context));
    }
    if caster.sp < spell.sp_cost {
        return Err(SpellError::NotEnoughSp {
            needed: spell.sp_cost,
            available: caster.sp,
        });
    }
    if caster.gems < spell.gem_cost {
        return Err(SpellError::NotEnoughGems {
            needed: spell.gem_cost,
            available: caster.gems,
        });
    }
    Ok(())
}

/// Percent chance a cast fails, from the casting attribute and spell level.
#[must_use]
pub fn fizzle_chance(casting_attribute: u8, spell_level: u8) -> u8 {
    let base = (50 - (i32::from(casting_attribute) - 10) * 2).max(0);
    if base == 0 {
        return 0;
    }
    (base + (i32::from(spell_level) - 1) * 2).clamp(0, 100) as u8
}

/// Difficulty class of a saving throw against a spell.
#[must_use]
pub fn save_difficulty(spell_level: u8, casting_attribute: u8) -> i32 {
    8 + i32::from(spell_level) + (i32::from(casting_attribute) - 10).div_euclid(2)
}

/// Resolves a spell against one target.
///
/// `damage_roll` is shared by every target of an area spell; pass `None` to
/// have it rolled on first use. Magic resistance applies only to spells that
/// deal damage or inflict conditions. A successful save halves damage and
/// negates conditions.
pub fn resolve_spell(
    spell: &Spell,
    target: SpellTargetState,
    difficulty: i32,
    damage_roll: &mut Option<u32>,
    roller: &mut dyn DiceRoller,
) -> Vec<EffectOutcome> {
    let hostile = spell.effects.iter().any(|effect| {
        matches!(
            effect,
            SpellEffect::Damage { .. } | SpellEffect::ApplyCondition { .. }
        )
    });
    if hostile && chance(roller, target.magic_resistance) {
        return vec![EffectOutcome::Resisted];
    }
    let saved =
        spell.saving_throw.is_some() && saving_throw(roller, target.save_modifier, difficulty);
    let mut outcomes = Vec::new();
    for effect in &spell.effects {
        match effect {
            SpellEffect::Damage { dice, .. } => {
                let rolled = *damage_roll.get_or_insert_with(|| roll(roller, *dice));
                let rolled = if saved { rolled / 2 } else { rolled };
                outcomes.push(EffectOutcome::Damage(apply_resistance(
                    rolled,
                    target.resistance_percent,
                )));
            }
            SpellEffect::ApplyCondition {
                condition_id,
                rounds,
            } => {
                if !saved {
                    outcomes.push(EffectOutcome::Condition {
                        condition_id: condition_id.clone(),
                        rounds: *rounds,
                    });
                }
            }
            SpellEffect::Heal(dice) => outcomes.push(EffectOutcome::Heal(roll(roller, *dice))),
            SpellEffect::CureCondition(id) => outcomes.push(EffectOutcome::Cure(id.clone())),
            SpellEffect::Buff {
                kind,
                magnitude,
                minutes,
            } => outcomes.push(EffectOutcome::Buff {
                kind: *kind,
                magnitude: *magnitude,
                minutes: *minutes,
            }),
            SpellEffect::Resurrect { hp } => outcomes.push(EffectOutcome::Resurrect(*hp)),
            SpellEffect::Leap { max_distance_m } => {
                outcomes.push(EffectOutcome::Leap(*max_distance_m));
            }
        }
    }
    outcomes
}

/// Validates a leap destination; the host reports whether it is on the NavMesh.
///
/// # Errors
///
/// Returns [`SpellError::OutOfRange`] or [`SpellError::NotWalkable`].
pub fn validate_leap(
    from: WorldPos,
    to: WorldPos,
    max_distance_m: f32,
    on_navmesh: bool,
) -> Result<(), SpellError> {
    if from.distance(to) > max_distance_m + 1e-3 {
        return Err(SpellError::OutOfRange);
    }
    if !on_navmesh {
        return Err(SpellError::NotWalkable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::magic::SpellDatabase;

    fn spells() -> Option<SpellDatabase> {
        SpellDatabase::from_ron_str(
            r#"[(id: "flame", name: "Flame", school: Sorcerer, level: 2, sp_cost: 4, gem_cost: 1,
                context: CombatOnly, target: Enemy, saving_throw: Some((attribute: Speed)),
                effects: [Damage(dice: (count: 2, sides: 6, bonus: 0), damage_type: Fire),
                    ApplyCondition(condition_id: "burning", rounds: 2)])]"#,
        )
        .ok()
    }

    #[test]
    fn test_validate_cast_rejects_each_missing_requirement() {
        let db = spells();
        let Some(spell) = db.as_ref().and_then(|db| db.iter().next()) else {
            assert!(db.is_some());
            return;
        };
        let ok = Caster {
            level: 3,
            schools: &[SpellSchool::Sorcerer],
            sp: 4,
            gems: 1,
            unable: false,
            in_combat: true,
            outdoors: false,
        };
        assert!(validate_cast(spell, &ok).is_ok());
        for (name, caster) in [
            (
                "unable",
                Caster {
                    unable: true,
                    ..ok.clone()
                },
            ),
            (
                "school",
                Caster {
                    schools: &[],
                    ..ok.clone()
                },
            ),
            (
                "level",
                Caster {
                    level: 2,
                    ..ok.clone()
                },
            ),
            (
                "sp",
                Caster {
                    sp: 3,
                    ..ok.clone()
                },
            ),
            (
                "gems",
                Caster {
                    gems: 0,
                    ..ok.clone()
                },
            ),
            (
                "context",
                Caster {
                    in_combat: false,
                    ..ok.clone()
                },
            ),
        ] {
            assert!(validate_cast(spell, &caster).is_err(), "{name}");
        }
    }

    #[test]
    fn test_resolve_spell_save_halves_damage_and_negates_condition() {
        let db = spells();
        let Some(spell) = db.as_ref().and_then(|db| db.iter().next()) else {
            assert!(db.is_some());
            return;
        };
        let mut max = |_: u32, high: u32| high;
        let target = SpellTargetState::default();
        let failed = resolve_spell(spell, target, 30, &mut None, &mut max);
        assert_eq!(failed[0], EffectOutcome::Damage(12));
        assert_eq!(failed.len(), 2);
        let saved = resolve_spell(spell, target, 10, &mut None, &mut max);
        assert_eq!(saved, vec![EffectOutcome::Damage(6)]);
    }
}
