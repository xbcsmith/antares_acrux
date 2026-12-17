// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Casting spells and using consumables in combat.

use super::Simulation;
use super::attack::{CHEST_HEIGHT_M, raised};
use super::combatant::SimDice;
use crate::ai::EYE_HEIGHT_M;
use crate::movement::MovementWorld;
use acrux_domain::combat::aoe::{Body, intersects};
use acrux_domain::conditions::Buff;
use acrux_domain::feats::Metamagic;
use acrux_domain::items::consumable_usage::{ConsumableOutcome, ConsumableTarget, use_item};
use acrux_domain::items::types::ItemType;
use acrux_domain::magic::{
    Caster, EffectOutcome, Spell, SpellEffect, SpellSchool, SpellTarget, SpellTargetState,
    resolve_spell, save_difficulty, validate_cast, validate_leap,
};
use acrux_domain::stats::{Attribute, DamageType};
use acrux_domain::tactics::{AoeShape, STANDARD_REACH_M};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::combat::{CombatEvent, EffectResult, SpellAim};

/// `value` times `percent` percent, rounded down.
fn percent_of(value: u32, percent: u32) -> u32 {
    u32::try_from(u64::from(value) * u64::from(percent) / 100).unwrap_or(u32::MAX)
}

/// Scales every linear dimension of a template by `sqrt(percent / 100)`, so
/// its footprint grows by exactly `percent`.
fn scale_shape(shape: AoeShape, percent: u32) -> AoeShape {
    let k = (percent as f32 / 100.0).sqrt();
    match shape {
        AoeShape::Sphere { radius_m } => AoeShape::Sphere {
            radius_m: radius_m * k,
        },
        AoeShape::Cone {
            length_m,
            angle_deg,
        } => AoeShape::Cone {
            length_m: length_m * k,
            angle_deg,
        },
        AoeShape::Line { length_m, width_m } => AoeShape::Line {
            length_m: length_m * k,
            width_m: width_m * k,
        },
        AoeShape::Cylinder { radius_m, height_m } => AoeShape::Cylinder {
            radius_m: radius_m * k,
            height_m,
        },
    }
}

/// Applies metamagic to a spell: extra spell points, a changed action cost,
/// longer condition and buff durations, and a larger area. Returns the changed
/// copy and the damage and healing percentage to apply to rolled results.
/// Multipliers of several metamagics compose.
fn apply_metamagic(spell: &Spell, chosen: &[Metamagic]) -> (Spell, u32) {
    let mut out = spell.clone();
    let (mut duration, mut effect, mut area) = (100u32, 100u32, 100u32);
    for meta in chosen {
        let profile = meta.profile();
        out.sp_cost = meta.total_cost(out.sp_cost);
        duration = duration * u32::from(profile.duration_pct) / 100;
        effect = effect * u32::from(profile.effect_pct) / 100;
        area = area * u32::from(profile.area_pct) / 100;
        if let Some(cost) = profile.action_cost {
            out.action_cost = cost;
        }
    }
    for effect in &mut out.effects {
        match effect {
            SpellEffect::ApplyCondition { rounds, .. } => {
                *rounds =
                    u16::try_from(percent_of(u32::from(*rounds), duration)).unwrap_or(u16::MAX);
            }
            SpellEffect::Buff { minutes, .. } => *minutes = percent_of(*minutes, duration),
            _ => {}
        }
    }
    if let Some(shape) = out.aoe_shape {
        out.aoe_shape = Some(scale_shape(shape, area));
    }
    (out, effect)
}

impl Simulation {
    /// Attribute modifier of a party member or monster.
    fn attribute_modifier(&self, uid: EntityUid, attribute: Attribute) -> i32 {
        if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
            return member.sheet.as_ref().map_or(0, |s| {
                self.rules.levels.system.bonus(s.stats.get(attribute))
            });
        }
        self.combat
            .monsters
            .get(&uid)
            .and_then(|r| self.rules.monsters.get(&r.monster_id))
            .map_or(0, |d| {
                self.rules.levels.system.bonus(d.stats.get(attribute))
            })
    }

    /// A party member casts a spell they know, paying spell points.
    pub(crate) fn cmd_cast(
        &mut self,
        world: &dyn MovementWorld,
        actor: EntityUid,
        spell_id: &ContentId,
        aim: SpellAim,
        metamagic: &[Metamagic],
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
        let known = rules.feats.metamagic_known(sheet);
        let mut chosen: Vec<Metamagic> = Vec::new();
        for meta in metamagic {
            if !known.contains(meta) {
                return Err(format!("{} does not know {meta:?}", sheet.name));
            }
            if !chosen.contains(meta) {
                chosen.push(*meta);
            }
        }
        let (priced, effect_pct) = apply_metamagic(spell, &chosen);
        let spell = &priced;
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
                gems: self.party.as_ref().map_or(0, |p| p.gems),
                unable: view.mods.incapacitated || view.mods.silenced,
                in_combat: true,
                outdoors: true,
            },
        )
        .map_err(|e| e.to_string())?;
        if !self.turn_mut(actor)?.can_spend(spell.action_cost) {
            return Err("that turn resource is already spent".to_string());
        }
        self.cast_spell_scaled(world, actor, spell, aim, effect_pct, out)?;
        if let Some(party) = &mut self.party {
            party.gems = party.gems.saturating_sub(spell.gem_cost);
        }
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
        self.cast_spell_scaled(world, caster, spell, aim, 100, out)
    }

    /// As [`Self::cast_spell_resolved`], with damage and healing multiplied by
    /// `effect_pct` percent after saves and resistances (metamagic).
    fn cast_spell_scaled(
        &mut self,
        world: &dyn MovementWorld,
        caster: EntityUid,
        spell: &Spell,
        aim: SpellAim,
        effect_pct: u32,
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
            let applied = self.apply_outcomes(uid, outcomes, effect_pct, &mut inner);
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
        effect_pct: u32,
        out: &mut Vec<CombatEvent>,
    ) -> Vec<EffectResult> {
        let mut results = Vec::new();
        for outcome in outcomes {
            match outcome {
                EffectOutcome::Resisted => results.push(EffectResult::Resisted),
                EffectOutcome::Damage(n) => {
                    let n = percent_of(n, effect_pct);
                    self.damage(uid, n, out);
                    results.push(EffectResult::Damage(n));
                }
                EffectOutcome::Heal(n) => {
                    let n = percent_of(n, effect_pct);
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
                EffectOutcome::Buff {
                    kind,
                    magnitude,
                    minutes,
                } => {
                    // Buffs are shared by the party; monsters have none.
                    if self.party.as_ref().is_some_and(|p| p.member(uid).is_some()) {
                        self.economy.active_spells.apply(
                            kind,
                            Buff {
                                magnitude,
                                remaining_minutes: minutes,
                            },
                        );
                        results.push(EffectResult::Buffed);
                    }
                }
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
            rules.levels.system.stats.clamp_stats(target.stats);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FlatGround;
    use acrux_domain::conditions::BuffKind;
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::rules::RulesContent;
    use acrux_domain::types::WorldPos;

    /// Armor class, attack bonus, and fire resistance of a fighter.
    fn defenses(sim: &Simulation, uid: EntityUid) -> Option<(i32, i32, u8)> {
        let body = sim.combatant(uid)?;
        let attack = sim.party_attack(uid)?.attack_bonus;
        Some((
            body.armor_class,
            attack,
            body.resistances.percent(DamageType::Fire),
        ))
    }

    #[test]
    fn test_apply_outcomes_with_each_buff_changes_combat_numbers()
    -> Result<(), Box<dyn std::error::Error>> {
        let data =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let cases = [
            (BuffKind::Shield, (3, 0, 0)),
            (BuffKind::Blessing, (0, 3, 0)),
            (BuffKind::Protection(DamageType::Fire), (0, 0, 3)),
        ];
        for (kind, (armor, attack, fire)) in cases {
            let mut sim = Simulation::new(1);
            sim.set_rules(RulesContent::load_from_dir(&data)?);
            let def = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
            sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)?;
            let uid = sim.party().ok_or("party")?.lead_member_uid();
            let before = defenses(&sim, uid).ok_or("lead")?;
            let outcome = EffectOutcome::Buff {
                kind,
                magnitude: 3,
                minutes: 10,
            };
            sim.apply_outcomes(uid, vec![outcome], 100, &mut Vec::new());
            let after = defenses(&sim, uid).ok_or("lead")?;
            assert_eq!(
                (after.0 - before.0, after.1 - before.1, after.2 - before.2),
                (armor, attack, fire),
                "{kind:?}"
            );
        }
        Ok(())
    }
}
