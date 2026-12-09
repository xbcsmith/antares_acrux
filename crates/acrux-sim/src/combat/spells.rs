// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Casting spells and using consumables in combat.

use super::Simulation;
use super::attack::{CHEST_HEIGHT_M, raised};
use super::combatant::SimDice;
use crate::ai::EYE_HEIGHT_M;
use crate::movement::MovementWorld;
use acrux_domain::combat::aoe::{Body, intersects};
use acrux_domain::items::consumable_usage::{ConsumableOutcome, ConsumableTarget, use_item};
use acrux_domain::items::types::ItemType;
use acrux_domain::magic::{
    Caster, EffectOutcome, Spell, SpellEffect, SpellSchool, SpellTarget, SpellTargetState,
    resolve_spell, save_difficulty, validate_cast, validate_leap,
};
use acrux_domain::stats::{Attribute, DamageType};
use acrux_domain::tactics::STANDARD_REACH_M;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::combat::{CombatEvent, EffectResult, SpellAim};

impl Simulation {
    /// Attribute modifier of a party member or monster.
    fn attribute_modifier(&self, uid: EntityUid, attribute: Attribute) -> i32 {
        if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
            return member
                .sheet
                .as_ref()
                .map_or(0, |s| s.stats.get(attribute).modifier());
        }
        self.combat
            .monsters
            .get(&uid)
            .and_then(|r| self.rules.monsters.get(&r.monster_id))
            .map_or(0, |d| d.stats.get(attribute).modifier())
    }

    /// A party member casts a spell they know, paying spell points.
    pub(crate) fn cmd_cast(
        &mut self,
        world: &dyn MovementWorld,
        actor: EntityUid,
        spell_id: &ContentId,
        aim: SpellAim,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let rules = self.rules.clone();
        let spell = rules
            .spells
            .get(spell_id)
            .ok_or_else(|| format!("unknown spell '{spell_id}'"))?;
        let view = self.combatant(actor).ok_or("unknown caster")?;
        let member = self
            .party
            .as_ref()
            .and_then(|p| p.member(actor))
            .ok_or("only party members cast from a spellbook")?;
        let sheet = member
            .sheet
            .as_ref()
            .ok_or("that member has no spellbook")?;
        if !sheet.known_spells.contains(spell_id) {
            return Err(format!("{} does not know {}", sheet.name, spell.name));
        }
        let profile = rules
            .classes
            .get(&sheet.class_id)
            .and_then(|c| c.caster.as_ref())
            .ok_or("that class cannot cast")?;
        let school = if profile.stat == Attribute::Personality {
            SpellSchool::Cleric
        } else {
            SpellSchool::Sorcerer
        };
        let schools = [school];
        validate_cast(
            spell,
            &Caster {
                level: sheet.level,
                schools: &schools,
                sp: sheet.sp.current,
                // Gems are not tracked yet, so they never block a cast.
                gems: spell.gem_cost,
                unable: view.mods.incapacitated || view.mods.silenced,
                in_combat: true,
                outdoors: true,
            },
        )
        .map_err(|e| e.to_string())?;
        if !self.turn_mut(actor)?.can_spend(spell.action_cost) {
            return Err("that turn resource is already spent".to_string());
        }
        self.cast_spell_resolved(world, actor, spell, aim, out)?;
        if let Some(party) = &mut self.party
            && let Some(sheet) = party
                .members_mut()
                .iter_mut()
                .find(|m| m.uid == actor)
                .and_then(|m| m.sheet.as_mut())
        {
            sheet.sp.current = sheet.sp.current.saturating_sub(spell.sp_cost);
        }
        self.turn_mut(actor)?
            .spend(spell.action_cost)
            .map_err(|e| e.to_string())?;
        self.push_resources(actor, out);
        self.check_end(out);
        Ok(())
    }

    /// Finds who a spell touches and rolls its effects on each of them.
    /// Costs and turn resources are the caller's business.
    pub(crate) fn cast_spell_resolved(
        &mut self,
        world: &dyn MovementWorld,
        caster: EntityUid,
        spell: &Spell,
        aim: SpellAim,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let c = self.combatant(caster).ok_or("unknown caster")?;
        let aim_pos = match aim {
            SpellAim::Entity(uid) => self.combatant(uid).ok_or("unknown target")?.position,
            SpellAim::Point(p) => p,
        };
        let eye = raised(c.position, EYE_HEIGHT_M);
        if spell.target != SpellTarget::Caster {
            let reach = if spell.range_m > 0.0 {
                spell.range_m
            } else {
                STANDARD_REACH_M
            };
            if c.position.distance(aim_pos) > reach + 0.5 {
                return Err("the target is out of range".to_string());
            }
            if !world.has_line_of_sight(eye, raised(aim_pos, CHEST_HEIGHT_M)) {
                return Err("there is no line of sight".to_string());
            }
        }
        if let Some(max) = spell.effects.iter().find_map(|e| match e {
            SpellEffect::Leap { max_distance_m } => Some(*max_distance_m),
            _ => None,
        }) {
            let SpellAim::Point(point) = aim else {
                return Err("a leap needs a point to land on".to_string());
            };
            let landing = world.project_to_nav(point);
            validate_leap(c.position, point, max, landing.is_some()).map_err(|e| e.to_string())?;
            self.set_position(caster, landing.unwrap_or(point));
            out.push(CombatEvent::SpellCast {
                caster,
                spell_id: spell.id.clone(),
                aim,
                results: vec![(caster, vec![EffectResult::Leaped])],
            });
            out.push(CombatEvent::Moved {
                uid: caster,
                path: vec![landing.unwrap_or(point)],
                spent_m: 0.0,
                truncated: false,
            });
            return Ok(());
        }
        let targets = self.combat_spell_targets(&c, spell, aim, aim_pos)?;
        let difficulty = save_difficulty(spell.level, self.casting_attribute_value(caster));
        let mut damage_roll = None;
        let mut results = Vec::new();
        let mut inner = Vec::new();
        for uid in targets {
            let Some(t) = self.combatant(uid) else {
                continue;
            };
            let cover = if uid == caster {
                0
            } else {
                let level = world.cover_level(eye, t.position, t.radius_m, t.height_m);
                if !level.has_line_of_sight() && spell.aoe_shape.is_some() {
                    continue;
                }
                level.defense_bonus()
            };
            let damage_type = spell.effects.iter().find_map(|e| match e {
                SpellEffect::Damage { damage_type, .. } => Some(*damage_type),
                _ => None,
            });
            let state = SpellTargetState {
                resistance_percent: t
                    .resistances
                    .percent(damage_type.unwrap_or(DamageType::Magic)),
                magic_resistance: t.magic_resistance,
                save_modifier: spell
                    .saving_throw
                    .map_or(0, |s| self.attribute_modifier(uid, s.attribute))
                    + cover,
            };
            let outcomes = resolve_spell(
                spell,
                state,
                difficulty,
                &mut damage_roll,
                &mut SimDice(&mut self.rng),
            );
            let applied = self.apply_outcomes(uid, outcomes, &mut inner);
            results.push((uid, applied));
        }
        out.push(CombatEvent::SpellCast {
            caster,
            spell_id: spell.id.clone(),
            aim,
            results,
        });
        out.append(&mut inner);
        Ok(())
    }

    fn casting_attribute_value(&self, caster: EntityUid) -> u8 {
        if let Some(sheet) = self
            .party
            .as_ref()
            .and_then(|p| p.member(caster))
            .and_then(|m| m.sheet.as_ref())
        {
            let attribute = self
                .rules
                .classes
                .get(&sheet.class_id)
                .and_then(|c| c.caster.as_ref())
                .map_or(Attribute::Intellect, |p| p.stat);
            return sheet.stats.get(attribute).current;
        }
        self.combat
            .monsters
            .get(&caster)
            .and_then(|r| self.rules.monsters.get(&r.monster_id))
            .map_or(10, |d| d.stats.intellect.current)
    }

    fn combat_spell_targets(
        &self,
        caster: &super::combatant::Combatant,
        spell: &Spell,
        aim: SpellAim,
        aim_pos: acrux_domain::types::WorldPos,
    ) -> Result<Vec<EntityUid>, String> {
        let encounter = self.combat.encounter.as_ref().ok_or("there is no combat")?;
        let alive = |uid: &EntityUid| self.combatant(*uid).is_some_and(|c| c.alive());
        if let Some(shape) = spell.aoe_shape {
            let origin = raised(caster.position, CHEST_HEIGHT_M);
            let aim_point = match aim {
                SpellAim::Entity(_) => raised(aim_pos, CHEST_HEIGHT_M),
                SpellAim::Point(p) => p,
            };
            return Ok(encounter
                .participants
                .keys()
                .copied()
                .filter(alive)
                .filter(|uid| {
                    // Cones and lines start at the caster and never include them.
                    let from_caster = matches!(
                        shape,
                        acrux_domain::tactics::AoeShape::Cone { .. }
                            | acrux_domain::tactics::AoeShape::Line { .. }
                    );
                    if from_caster && *uid == caster.uid {
                        return false;
                    }
                    self.combatant(*uid).is_some_and(|t| {
                        intersects(
                            shape,
                            origin,
                            aim_point,
                            Body {
                                feet: t.position,
                                radius_m: t.radius_m,
                                height_m: t.height_m,
                            },
                        )
                    })
                })
                .collect());
        }
        let raises = spell
            .effects
            .iter()
            .any(|e| matches!(e, SpellEffect::Resurrect { .. }));
        match spell.target {
            SpellTarget::Caster => Ok(vec![caster.uid]),
            SpellTarget::Ally | SpellTarget::Enemy => {
                let SpellAim::Entity(uid) = aim else {
                    return Err("that spell needs a creature target".to_string());
                };
                let hostile = self.opposed(caster.uid, uid);
                if (spell.target == SpellTarget::Enemy) != hostile {
                    return Err("that is not a valid target for the spell".to_string());
                }
                if !raises && !alive(&uid) {
                    return Err("that creature is already down".to_string());
                }
                Ok(vec![uid])
            }
            SpellTarget::Party => Ok(encounter
                .participants
                .iter()
                .filter(|(_, p)| p.is_party == caster.is_party)
                .map(|(uid, _)| *uid)
                .filter(alive)
                .collect()),
            SpellTarget::Point => Err("that spell has no area to aim".to_string()),
        }
    }

    fn apply_outcomes(
        &mut self,
        uid: EntityUid,
        outcomes: Vec<EffectOutcome>,
        out: &mut Vec<CombatEvent>,
    ) -> Vec<EffectResult> {
        let mut results = Vec::new();
        for outcome in outcomes {
            match outcome {
                EffectOutcome::Resisted => results.push(EffectResult::Resisted),
                EffectOutcome::Damage(n) => {
                    self.damage(uid, n, out);
                    results.push(EffectResult::Damage(n));
                }
                EffectOutcome::Heal(n) => {
                    self.heal(uid, n, out);
                    results.push(EffectResult::Heal(n));
                }
                EffectOutcome::Condition {
                    condition_id,
                    rounds,
                } => {
                    if self.inflict(uid, &condition_id, rounds, out) {
                        results.push(EffectResult::Condition(condition_id));
                    } else {
                        results.push(EffectResult::Immune(condition_id));
                    }
                }
                EffectOutcome::Cure(id) => {
                    self.cure(uid, &id, out);
                    results.push(EffectResult::Cure(id));
                }
                EffectOutcome::Resurrect(hp) => {
                    if self.combatant(uid).is_some_and(|c| !c.alive()) {
                        self.heal(uid, u32::from(hp), out);
                        results.push(EffectResult::Resurrected(u32::from(hp)));
                    }
                }
                EffectOutcome::Buff { .. } => results.push(EffectResult::Buffed),
                EffectOutcome::Leap(_) => results.push(EffectResult::Leaped),
            }
        }
        results
    }

    fn cure(&mut self, uid: EntityUid, id: &ContentId, out: &mut Vec<CombatEvent>) {
        if let Some(list) = self.conditions_mut(uid) {
            let before = list.len();
            list.retain(|c| &c.condition_id != id);
            if list.len() != before {
                out.push(CombatEvent::ConditionChanged {
                    uid,
                    condition_id: id.clone(),
                    applied: false,
                });
            }
        }
    }

    /// A party member uses a consumable on themselves or an ally.
    pub(crate) fn cmd_use_item(
        &mut self,
        actor: EntityUid,
        index: usize,
        target: Option<EntityUid>,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let rules = self.rules.clone();
        let target_uid = target.unwrap_or(actor);
        if self.opposed(actor, target_uid) {
            return Err("items are used on allies".to_string());
        }
        let cost = self
            .party
            .as_ref()
            .and_then(|p| p.member(actor))
            .and_then(|m| m.sheet.as_ref())
            .and_then(|s| s.inventory.items.get(index))
            .and_then(|slot| rules.items.get(&slot.item_id))
            .and_then(|item| match &item.item_type {
                ItemType::Consumable(data) => Some(data.action_cost),
                _ => None,
            })
            .ok_or("that is not a usable item")?;
        if !self.turn_mut(actor)?.can_spend(cost) {
            return Err("that turn resource is already spent".to_string());
        }
        let party = self.party.as_mut().ok_or("there is no party")?;
        let mut backpack = party
            .members_mut()
            .iter_mut()
            .find(|m| m.uid == actor)
            .and_then(|m| m.sheet.as_mut())
            .map(|s| std::mem::take(&mut s.inventory))
            .ok_or("that member has no backpack")?;
        let used = party
            .members_mut()
            .iter_mut()
            .find(|m| m.uid == target_uid)
            .ok_or_else(|| "that target is not in the party".to_string());
        let used = used.and_then(|member| {
            let sheet = member
                .sheet
                .as_mut()
                .ok_or_else(|| "that target has no character sheet".to_string())?;
            let is_dead = sheet.hp.current == 0;
            let mut target = ConsumableTarget {
                hp: &mut sheet.hp,
                sp: &mut sheet.sp,
                stats: &mut sheet.stats,
                resistances: &mut sheet.resistances,
                is_dead,
            };
            let used = use_item(&mut backpack, index, &rules.items, &mut target, true)
                .map_err(|e| e.to_string());
            let hp_now = u32::from(target.hp.current);
            member.hp = hp_now;
            used
        });
        if let Some(sheet) = party
            .members_mut()
            .iter_mut()
            .find(|m| m.uid == actor)
            .and_then(|m| m.sheet.as_mut())
        {
            sheet.inventory = backpack;
        }
        let used = used?;
        let mut results = Vec::new();
        match used.outcome {
            ConsumableOutcome::Healed(n) => results.push(EffectResult::Heal(u32::from(n))),
            ConsumableOutcome::Resurrected(n) => {
                results.push(EffectResult::Resurrected(u32::from(n)));
            }
            ConsumableOutcome::CureCondition(id) => {
                self.cure(target_uid, &id, out);
                results.push(EffectResult::Cure(id));
            }
            _ => {}
        }
        out.push(CombatEvent::ItemUsed {
            uid: actor,
            item_id: used.item_id,
            target: target_uid,
            results,
        });
        if let Some(view) = self.combatant(target_uid) {
            out.push(CombatEvent::HealthChanged {
                uid: target_uid,
                hp: view.hp,
                max_hp: view.max_hp,
            });
        }
        self.turn_mut(actor)?
            .spend(cost)
            .map_err(|e| e.to_string())?;
        self.push_resources(actor, out);
        Ok(())
    }
}
