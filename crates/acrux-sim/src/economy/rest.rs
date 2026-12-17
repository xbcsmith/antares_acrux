// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Resting and out-of-combat spell casting.

use super::{Outcome, conditions_event, is_dead, member_mut, refuse, sync_hp, vitals_event};
use crate::simulation::Simulation;
use acrux_domain::combat::dice::chance;
use acrux_domain::conditions::{Buff, rest as clear_rest_conditions};
use acrux_domain::magic::{
    Caster, EffectOutcome, Spell, SpellContext, SpellEffect, SpellSchool, SpellTarget,
    SpellTargetState, fizzle_chance, resolve_spell, validate_cast,
};
use acrux_domain::resources::{RestDuration, consume_food};
use acrux_domain::stats::AttributePair16;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::economy::{EconomyEvent, SpellOutcome};
use rand::RngExt;

/// Maps a class's caster school slug to the spell school it casts.
pub(super) fn school_of(slug: &str) -> Option<SpellSchool> {
    match slug {
        "divine" | "cleric" => Some(SpellSchool::Cleric),
        "arcane" | "sorcerer" => Some(SpellSchool::Sorcerer),
        _ => None,
    }
}

impl Simulation {
    /// Whether any monster is currently hostile to the party.
    fn enemies_aware(&self) -> bool {
        self.in_combat()
    }

    pub(super) fn rest_in_field(
        &mut self,
        duration: RestDuration,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        if self.enemies_aware() {
            return refuse("you cannot rest while enemies are hostile");
        }
        self.rest_party(duration, true, out)
    }

    /// Rests every living member. `eat` consumes one food unit per member and
    /// refuses the rest when the party has too little.
    pub(super) fn rest_party(
        &mut self,
        duration: RestDuration,
        eat: bool,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(party) = self.party.as_mut() else {
            return refuse("there is no party");
        };
        let mut food_eaten = 0;
        if eat {
            let mut packs: Vec<_> = party
                .members_mut()
                .iter_mut()
                .filter_map(|m| m.sheet.as_mut().map(|s| &mut s.inventory))
                .collect();
            if !packs.is_empty() {
                food_eaten = consume_food(&mut packs, &rules.items, 1)?;
            }
        }
        let long = duration != RestDuration::Short;
        for member in party.members_mut() {
            if is_dead(member) {
                continue;
            }
            match member.sheet.as_mut() {
                Some(sheet) => {
                    duration.restore(&mut sheet.hp);
                    duration.restore(&mut sheet.sp);
                    if duration == RestDuration::Full {
                        sheet.rest();
                    }
                }
                None => {
                    let mut pool = AttributePair16 {
                        base: u16::try_from(member.max_hp).unwrap_or(u16::MAX),
                        current: u16::try_from(member.hp).unwrap_or(u16::MAX),
                    };
                    duration.restore(&mut pool);
                    member.hp = u32::from(pool.current);
                }
            }
            sync_hp(member);
            if long {
                clear_rest_conditions(&mut member.conditions);
            }
            out.push(vitals_event(member));
            out.push(conditions_event(member));
        }
        let minutes = duration.hours() * 60;
        self.time.advance_minutes(minutes);
        self.economy.active_spells.pass_minutes(minutes);
        if let Some(party) = self.party.as_mut() {
            let clamp = u16::try_from(minutes).unwrap_or(u16::MAX);
            for member in party.members_mut() {
                acrux_domain::conditions::pass_minutes(&mut member.conditions, clamp);
            }
        }
        out.push(EconomyEvent::Rested {
            duration,
            hours: duration.hours(),
            food_eaten,
        });
        Ok(())
    }

    pub(super) fn cast_spell(
        &mut self,
        caster: EntityUid,
        spell_id: &ContentId,
        target: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(spell) = rules.spells.get(spell_id) else {
            return refuse("that spell is not defined");
        };
        refuse_combat_spell(spell)?;
        let in_combat = self.in_combat();
        let silenced = {
            let who = member_mut(self, caster)?;
            let mods = rules.conditions.modifiers(&who.conditions);
            mods.silenced || mods.incapacitated || is_dead(who)
        };
        let (level, sp, attribute, school) = {
            let who = member_mut(self, caster)?;
            let Some(sheet) = who.sheet.as_ref() else {
                return refuse("that member has no character sheet");
            };
            if !sheet.known_spells.contains(spell_id) {
                return refuse("that spell is not known");
            }
            let class = rules.classes.get(&sheet.class_id);
            let profile = class.and_then(|c| c.caster.as_ref());
            let Some(profile) = profile else {
                return refuse("that character cannot cast spells");
            };
            let Some(school) = school_of(profile.school.as_str()) else {
                return refuse("that character's magic school is unknown");
            };
            (
                sheet.level,
                sheet.sp.current,
                sheet.stats.get(profile.stat).current,
                school,
            )
        };
        let schools = [school];
        validate_cast(
            spell,
            &Caster {
                level,
                schools: &schools,
                sp,
                gems: self.party.as_ref().map_or(0, |p| p.gems),
                unable: silenced,
                in_combat,
                outdoors: true,
            },
        )?;
        let targets = self.spell_targets(spell, caster, target)?;
        let cost = spell.sp_cost;
        if let Some(party) = &mut self.party {
            party.gems = party.gems.saturating_sub(spell.gem_cost);
        }
        if let Some(sheet) = member_mut(self, caster)?.sheet.as_mut() {
            sheet.sp.current = sheet.sp.current.saturating_sub(cost);
        }
        let fizzle = fizzle_chance(attribute, spell.level);
        let fizzled = {
            let rng = &mut self.rng;
            let mut roller = |lo: u32, hi: u32| rng.random_range(lo..=hi);
            chance(&mut roller, fizzle)
        };
        if fizzled {
            out.push(EconomyEvent::SpellFizzled {
                caster,
                spell_id: spell_id.clone(),
            });
        } else {
            let mut outcomes = Vec::new();
            for who in &targets {
                outcomes.extend(self.apply_spell_to(spell, *who, out)?);
            }
            out.push(EconomyEvent::SpellCast {
                caster,
                spell_id: spell_id.clone(),
                target,
                sp_cost: cost,
                outcomes,
            });
        }
        out.push(vitals_event(member_mut(self, caster)?));
        Ok(())
    }

    fn spell_targets(
        &mut self,
        spell: &Spell,
        caster: EntityUid,
        target: EntityUid,
    ) -> Outcome<Vec<EntityUid>> {
        match spell.target {
            SpellTarget::Caster => Ok(vec![caster]),
            SpellTarget::Ally => {
                member_mut(self, target)?;
                Ok(vec![target])
            }
            SpellTarget::Party => Ok(self
                .party
                .as_ref()
                .map_or_else(Vec::new, |p| p.members().iter().map(|m| m.uid).collect())),
            SpellTarget::Enemy | SpellTarget::Point => {
                refuse("that spell needs an enemy or a point to aim at")
            }
        }
    }

    /// Casts a spell that an item carries, at no spell point cost.
    pub(super) fn apply_item_spell(
        &mut self,
        spell_id: &ContentId,
        target: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(spell) = rules.spells.get(spell_id) else {
            return refuse("that spell is not defined");
        };
        refuse_combat_spell(spell)?;
        let targets = self.spell_targets(spell, target, target)?;
        for who in targets {
            self.apply_spell_to(spell, who, out)?;
        }
        Ok(())
    }

    /// Resolves a non-hostile spell on one member and applies the results.
    fn apply_spell_to(
        &mut self,
        spell: &Spell,
        who: EntityUid,
        out: &mut Vec<EconomyEvent>,
    ) -> Outcome<Vec<SpellOutcome>> {
        let outcomes = {
            let rng = &mut self.rng;
            let mut roller = |lo: u32, hi: u32| rng.random_range(lo..=hi);
            resolve_spell(
                spell,
                SpellTargetState::default(),
                0,
                &mut None,
                &mut roller,
            )
        };
        let mut done = Vec::new();
        for outcome in outcomes {
            match outcome {
                EffectOutcome::Heal(amount) => {
                    let member = member_mut(self, who)?;
                    if is_dead(member) {
                        continue;
                    }
                    let healed = amount.min(member.max_hp.saturating_sub(member.hp));
                    if let Some(sheet) = member.sheet.as_mut() {
                        sheet.hp.modify(i32::try_from(healed).unwrap_or(i32::MAX));
                        sync_hp(member);
                    } else {
                        member.set_hp(member.hp + healed);
                    }
                    done.push(SpellOutcome::Healed(healed));
                }
                EffectOutcome::Cure(id) => {
                    member_mut(self, who)?
                        .conditions
                        .retain(|c| c.condition_id != id);
                    done.push(SpellOutcome::Cured(id));
                }
                EffectOutcome::Buff {
                    kind,
                    magnitude,
                    minutes,
                } => {
                    self.economy.active_spells.apply(
                        kind,
                        Buff {
                            magnitude,
                            remaining_minutes: minutes,
                        },
                    );
                    done.push(SpellOutcome::Buffed {
                        kind,
                        magnitude,
                        minutes,
                    });
                }
                EffectOutcome::Resurrect(hp) => {
                    let member = member_mut(self, who)?;
                    if !is_dead(member) {
                        return refuse("that member is not dead");
                    }
                    let hp = hp.max(1);
                    if let Some(sheet) = member.sheet.as_mut() {
                        sheet.hp.current = hp.min(sheet.hp.base);
                    }
                    sync_hp(member);
                    if member.sheet.is_none() {
                        member.set_hp(u32::from(hp));
                    }
                    done.push(SpellOutcome::Resurrected(hp));
                }
                EffectOutcome::Resisted
                | EffectOutcome::Damage(_)
                | EffectOutcome::Condition { .. }
                | EffectOutcome::Leap(_) => {}
            }
        }
        let member = member_mut(self, who)?;
        out.push(vitals_event(member));
        out.push(conditions_event(member));
        Ok(done)
    }
}

/// Refuses spells that only make sense against enemies or in combat.
fn refuse_combat_spell(spell: &Spell) -> Outcome {
    let hostile = spell.effects.iter().any(|e| {
        matches!(
            e,
            SpellEffect::Damage { .. }
                | SpellEffect::ApplyCondition { .. }
                | SpellEffect::Leap { .. }
        )
    });
    if hostile || spell.context == SpellContext::CombatOnly {
        return refuse("that spell can only be cast in combat");
    }
    Ok(())
}
