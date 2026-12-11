// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A read-only view of one fighter, and the writes that keep party members and
//! monsters consistent.

use super::{MonsterRuntime, Simulation};
use acrux_domain::combat::dice::DiceRoller;
use acrux_domain::combat::monster::MonsterAttack;
use acrux_domain::conditions::{ActiveCondition, BuffKind, ConditionModifiers};
use acrux_domain::feats::ManeuverKind;
use acrux_domain::items::equipment_validation::{armor_class_bonus, equipped_weapon};
use acrux_domain::stats::{Attribute, DamageType, Resistances};
use acrux_domain::tactics::{ActionCost, AoeShape, BASE_MOVEMENT_M, STANDARD_REACH_M};
use acrux_domain::types::{ContentId, DiceRoll, EntityUid, WorldPos};
use acrux_protocol::combat::CombatEvent;
use rand::RngExt;
use rand_chacha::ChaCha8Rng;

/// Body dimensions of party members.
const PARTY_RADIUS_M: f32 = 0.4;
const PARTY_HEIGHT_M: f32 = 1.8;

/// Adapts the simulation's seeded generator to the domain's dice seam.
pub(crate) struct SimDice<'a>(pub(crate) &'a mut ChaCha8Rng);

impl DiceRoller for SimDice<'_> {
    fn roll_range(&mut self, low: u32, high: u32) -> u32 {
        if high <= low {
            low
        } else {
            self.0.random_range(low..=high)
        }
    }
}

/// Everything the rules need to know about one fighter right now.
#[derive(Debug, Clone)]
pub(crate) struct Combatant {
    pub(crate) uid: EntityUid,
    pub(crate) is_party: bool,
    pub(crate) name: String,
    pub(crate) position: WorldPos,
    pub(crate) radius_m: f32,
    pub(crate) height_m: f32,
    pub(crate) hp: u32,
    pub(crate) max_hp: u32,
    pub(crate) armor_class: i32,
    pub(crate) speed: u8,
    pub(crate) movement_base_m: f32,
    pub(crate) mods: ConditionModifiers,
    pub(crate) resistances: Resistances,
    pub(crate) magic_resistance: u8,
    pub(crate) immune: Vec<ContentId>,
}

impl Combatant {
    pub(crate) fn alive(&self) -> bool {
        self.hp > 0
    }
}

/// One way a fighter can strike.
#[derive(Debug, Clone)]
pub(crate) struct AttackProfile {
    pub(crate) name: String,
    pub(crate) damage: DiceRoll,
    pub(crate) damage_bonus: i32,
    pub(crate) attack_bonus: i32,
    pub(crate) damage_type: DamageType,
    pub(crate) reach_m: f32,
    /// `Some` for ranged attacks.
    pub(crate) range_m: Option<f32>,
    pub(crate) action_cost: ActionCost,
    pub(crate) aoe: Option<AoeShape>,
    pub(crate) on_hit: Option<(ContentId, u8)>,
    pub(crate) cooldown_rounds: u8,
}

impl AttackProfile {
    pub(crate) fn from_monster(attack: &MonsterAttack) -> Self {
        Self {
            name: attack.name.clone(),
            damage: attack.damage,
            damage_bonus: 0,
            attack_bonus: attack.attack_bonus,
            damage_type: attack.damage_type,
            reach_m: attack.reach_m,
            range_m: attack.ranged.then_some(attack.range_m),
            action_cost: attack.action_cost,
            aoe: attack.aoe_shape,
            on_hit: attack
                .on_hit
                .as_ref()
                .map(|h| (h.condition_id.clone(), h.chance_percent)),
            cooldown_rounds: attack.cooldown_rounds,
        }
    }

    /// Greatest distance this attack can reach.
    pub(crate) fn max_distance_m(&self) -> f32 {
        self.range_m.unwrap_or(self.reach_m)
    }
}

impl Simulation {
    /// Builds the view of `uid`, whether party member or bound monster.
    pub(crate) fn combatant(&self, uid: EntityUid) -> Option<Combatant> {
        if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
            let mods = self.rules.conditions.modifiers(&member.conditions);
            let (mut speed, mut armor_class, mut base) = (10u8, 10, BASE_MOVEMENT_M);
            let mut resistances = Resistances::default();
            if let Some(sheet) = &member.sheet {
                let passive = self.rules.feats.passive_totals(sheet);
                speed = sheet.stats.speed.current;
                armor_class += self.rules.levels.system.bonus(sheet.stats.speed)
                    + armor_class_bonus(&sheet.equipment, &self.rules.items)
                    + passive.armor_class
                    + self.stronghold_party_bonus().1;
                resistances = sheet.resistances;
                if let Some(race) = self.rules.races.get(&sheet.race_id) {
                    base = race.movement_m;
                }
                base = (base + passive.movement_m).max(0.0);
                if self.combat.maneuvers.stances.contains(&uid) {
                    armor_class += ManeuverKind::DefensiveStance.profile().ac_bonus;
                }
            }
            armor_class += self.buff_bonus(BuffKind::Shield);
            for (kind, buff) in self.economy.active_spells.iter() {
                if let BuffKind::Protection(damage) = kind {
                    resistances.boost(*damage, buff.magnitude);
                }
            }
            let speed_shift = mods.attributes.get(&Attribute::Speed).copied().unwrap_or(0);
            return Some(Combatant {
                uid,
                is_party: true,
                name: member.name.clone(),
                position: member.position,
                radius_m: PARTY_RADIUS_M,
                height_m: PARTY_HEIGHT_M,
                hp: member.hp,
                max_hp: member.max_hp,
                armor_class: armor_class + mods.armor_class,
                speed: u8::try_from((i16::from(speed) + speed_shift).clamp(0, 255))
                    .unwrap_or(speed),
                movement_base_m: base,
                mods,
                resistances,
                magic_resistance: 0,
                immune: Vec::new(),
            });
        }
        let runtime = self.combat.monsters.get(&uid)?;
        let def = self.rules.monsters.get(&runtime.monster_id)?;
        let actor = self.actors.iter().find(|a| a.uid == uid)?;
        let mods = self.rules.conditions.modifiers(&runtime.conditions);
        Some(Combatant {
            uid,
            is_party: false,
            name: def.name.clone(),
            position: actor.position,
            radius_m: def.radius_m,
            height_m: def.height_m,
            hp: runtime.hp,
            max_hp: u32::from(def.max_hp),
            armor_class: def.armor_class + mods.armor_class,
            speed: def.speed(),
            movement_base_m: def.movement_m,
            mods,
            resistances: def.resistances,
            magic_resistance: def.magic_resistance,
            immune: def.immune_conditions.clone(),
        })
    }

    /// The party member's weapon as an attack, or fists, or a legacy club for
    /// members without an RPG sheet.
    pub(crate) fn party_attack(&self, uid: EntityUid) -> Option<AttackProfile> {
        let member = self.party.as_ref()?.member(uid)?;
        let mods = self.rules.conditions.modifiers(&member.conditions);
        let Some(sheet) = &member.sheet else {
            return Some(AttackProfile {
                name: "Strike".to_string(),
                damage: DiceRoll::new(1, 6, 0),
                damage_bonus: 0,
                attack_bonus: 2
                    + mods.attack
                    + self.stronghold_party_bonus().0
                    + self.buff_bonus(BuffKind::Blessing),
                damage_type: DamageType::Physical,
                reach_m: STANDARD_REACH_M,
                range_m: None,
                action_cost: ActionCost::Action,
                aoe: None,
                on_hit: None,
                cooldown_rounds: 0,
            });
        };
        let level_bonus = i32::try_from(sheet.level / 2).unwrap_or(0);
        let weapon = equipped_weapon(&sheet.equipment, &self.rules.items);
        let ranged = weapon.is_some_and(|(_, data)| data.range_m.is_some());
        let stat = if ranged {
            &sheet.stats.accuracy
        } else {
            &sheet.stats.might
        };
        let passive = self.rules.feats.passive_totals(sheet);
        let stance = if self.combat.maneuvers.stances.contains(&uid) {
            ManeuverKind::DefensiveStance.profile().attack_modifier
        } else {
            0
        };
        let base = self.rules.levels.system.bonus(*stat)
            + level_bonus
            + mods.attack
            + passive.attack
            + stance
            + self.stronghold_party_bonus().0
            + self.buff_bonus(BuffKind::Blessing);
        let mut profile = match weapon {
            Some((item, data)) => AttackProfile {
                name: item.name.clone(),
                damage: data.damage,
                damage_bonus: self.rules.levels.system.bonus(sheet.stats.might)
                    + i32::from(data.bonus),
                attack_bonus: base + i32::from(data.bonus),
                damage_type: data.damage_type,
                reach_m: data.reach_m,
                range_m: data.range_m,
                action_cost: data.action_cost,
                aoe: None,
                on_hit: None,
                cooldown_rounds: 0,
            },
            None => AttackProfile {
                name: "Unarmed".to_string(),
                damage: DiceRoll::new(1, 2, 0),
                damage_bonus: self.rules.levels.system.bonus(sheet.stats.might).max(0),
                attack_bonus: base,
                damage_type: DamageType::Physical,
                reach_m: STANDARD_REACH_M,
                range_m: None,
                action_cost: ActionCost::Action,
                aoe: None,
                on_hit: None,
                cooldown_rounds: 0,
            },
        };
        profile.damage_bonus += passive.damage;
        Some(profile)
    }

    /// Strength of a running party buff.
    fn buff_bonus(&self, kind: BuffKind) -> i32 {
        i32::from(self.economy.active_spells.magnitude(kind))
    }

    /// Initiative bonus from the feats of a party member; zero for others.
    pub(crate) fn feat_initiative(&self, uid: EntityUid) -> i32 {
        self.party
            .as_ref()
            .and_then(|p| p.member(uid))
            .and_then(|m| m.sheet.as_ref())
            .map_or(0, |s| self.rules.feats.passive_totals(s).initiative)
    }

    /// Whether any condition currently affects a party member or monster.
    pub(crate) fn has_condition(&self, uid: EntityUid) -> bool {
        if let Some(member) = self.party.as_ref().and_then(|p| p.member(uid)) {
            return !member.conditions.is_empty();
        }
        self.combat
            .monsters
            .get(&uid)
            .is_some_and(|r| !r.conditions.is_empty())
    }

    /// The attack a creature makes when it opportunistically strikes someone
    /// leaving its reach: always a melee one.
    pub(crate) fn melee_attack(&self, uid: EntityUid) -> Option<AttackProfile> {
        if let Some(runtime) = self.combat.monsters.get(&uid) {
            let def = self.rules.monsters.get(&runtime.monster_id)?;
            return def
                .attacks
                .iter()
                .find(|a| !a.ranged && a.aoe_shape.is_none())
                .map(AttackProfile::from_monster);
        }
        let mut profile = self.party_attack(uid)?;
        if profile.range_m.is_some() {
            // A bow-wielder swings it as a club.
            profile.range_m = None;
            profile.reach_m = STANDARD_REACH_M;
        }
        Some(profile)
    }

    /// Reach used for engagement and threat rings.
    pub(crate) fn melee_reach_m(&self, uid: EntityUid) -> f32 {
        self.melee_attack(uid)
            .map_or(STANDARD_REACH_M, |a| a.reach_m)
    }

    pub(crate) fn set_position(&mut self, uid: EntityUid, position: WorldPos) {
        if let Some(party) = &mut self.party
            && let Some(member) = party.members_mut().iter_mut().find(|m| m.uid == uid)
        {
            member.position = position;
            return;
        }
        if let Some(actor) = self.actors.iter_mut().find(|a| a.uid == uid) {
            actor.position = position;
            if let Some(target) = self.interactables.get_mut(&uid) {
                target.position = position;
            }
        }
    }

    pub(crate) fn set_hit_points(&mut self, uid: EntityUid, hp: u32) {
        if let Some(party) = &mut self.party
            && let Some(member) = party.members_mut().iter_mut().find(|m| m.uid == uid)
        {
            member.set_hp(hp);
        } else if let Some(runtime) = self.combat.monsters.get_mut(&uid) {
            let max = self
                .rules
                .monsters
                .get(&runtime.monster_id)
                .map_or(u32::MAX, |d| u32::from(d.max_hp));
            runtime.hp = hp.min(max);
        }
    }

    pub(crate) fn conditions_mut(&mut self, uid: EntityUid) -> Option<&mut Vec<ActiveCondition>> {
        if let Some(party) = &mut self.party
            && let Some(member) = party.members_mut().iter_mut().find(|m| m.uid == uid)
        {
            return Some(&mut member.conditions);
        }
        self.combat
            .monsters
            .get_mut(&uid)
            .map(|r| &mut r.conditions)
    }

    /// Whether `uid` is a combatant at zero hit points: a party member who is
    /// down, or a monster killed in a fight that has not ended yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::types::EntityUid;
    /// # use acrux_sim::Simulation;
    /// assert!(!Simulation::new(1).is_down(EntityUid::new()));
    /// ```
    #[must_use]
    pub fn is_down(&self, uid: EntityUid) -> bool {
        self.combatant(uid).is_some_and(|c| !c.alive()) || self.bodies.contains_key(&uid)
    }

    /// Subtracts hit points and reports the new total plus whether this killed.
    pub(crate) fn damage(&mut self, uid: EntityUid, amount: u32, events: &mut Vec<CombatEvent>) {
        let Some(view) = self.combatant(uid) else {
            return;
        };
        let hp = view.hp.saturating_sub(amount);
        self.set_hit_points(uid, hp);
        events.push(CombatEvent::HealthChanged {
            uid,
            hp,
            max_hp: view.max_hp,
        });
        if view.hp > 0 && hp == 0 {
            if let Some(runtime) = self.combat.monsters.get_mut(&uid) {
                runtime.dead = true;
            }
            events.push(CombatEvent::ActorDied { uid });
        }
    }

    /// Adds hit points up to the maximum.
    pub(crate) fn heal(&mut self, uid: EntityUid, amount: u32, events: &mut Vec<CombatEvent>) {
        let Some(view) = self.combatant(uid) else {
            return;
        };
        let hp = (view.hp + amount).min(view.max_hp);
        self.set_hit_points(uid, hp);
        events.push(CombatEvent::HealthChanged {
            uid,
            hp,
            max_hp: view.max_hp,
        });
    }

    /// Applies a condition unless the target is immune. Returns whether it
    /// took hold.
    pub(crate) fn inflict(
        &mut self,
        uid: EntityUid,
        condition_id: &ContentId,
        rounds: u16,
        events: &mut Vec<CombatEvent>,
    ) -> bool {
        let Some(view) = self.combatant(uid) else {
            return false;
        };
        if view.immune.contains(condition_id) {
            return false;
        }
        let Some(list) = self.conditions_mut(uid) else {
            return false;
        };
        acrux_domain::conditions::apply_condition(
            list,
            ActiveCondition {
                condition_id: condition_id.clone(),
                duration: acrux_domain::conditions::ConditionDuration::Rounds(rounds),
            },
        );
        events.push(CombatEvent::ConditionChanged {
            uid,
            condition_id: condition_id.clone(),
            applied: true,
        });
        true
    }
}

impl MonsterRuntime {
    pub(crate) fn new(monster_id: ContentId, hp: u32) -> Self {
        Self {
            monster_id,
            hp,
            conditions: Vec::new(),
            cooldowns: acrux_domain::combat::monster::Cooldowns::default(),
            dead: false,
        }
    }
}
