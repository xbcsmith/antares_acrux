// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Feats (`feats.ron`): prerequisites, passive modifiers, tactical maneuvers,
//! and spell metamagic.

use crate::character::CharacterSheet;
use crate::rules::RulesContent;
use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::skill_resolver::effective_skill_multi;
use crate::stats::Attribute;
use crate::tactics::ActionCost;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// A requirement a character must meet before taking a feat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatPrerequisite {
    /// The attribute's current value is at least `value`.
    MinAttribute {
        /// Attribute checked.
        attribute: Attribute,
        /// Required value.
        value: u8,
    },
    /// The character level is at least this.
    MinLevel(u32),
    /// The character holds at least one level in this class (primary or extra).
    Class(ContentId),
    /// The effective skill value (scaling, grants of every held class, race,
    /// and ranks) is at least `rank`. When the skill, race, or classes are not
    /// in the rules, the trained rank alone is compared.
    MinSkill {
        /// Skill checked.
        skill_id: ContentId,
        /// Required value.
        rank: u16,
    },
    /// Another feat must already be held.
    Feat(ContentId),
    /// The character must be of this race.
    Race(ContentId),
}

/// A bonus a held feat grants permanently. Each variant is consumed by
/// [`PassiveTotals`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PassiveModifier {
    /// Added to attack rolls.
    AttackBonus(i32),
    /// Added to armor class.
    ArmorClass(i32),
    /// Added to weapon damage.
    Damage(i32),
    /// Added to initiative rolls.
    Initiative(i32),
    /// Added to per-round movement, in meters.
    MovementM(f32),
    /// Added to one skill's effective value.
    Skill {
        /// Skill receiving the bonus.
        skill_id: ContentId,
        /// Bonus amount.
        bonus: i32,
    },
    /// Extra maximum hit points for every character level.
    MaxHpPerLevel(u16),
    /// Extra maximum spell points (flat).
    SpellPoints(u16),
}

/// An active tactical maneuver a feat unlocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManeuverKind {
    /// Trade accuracy for damage.
    PowerAttack,
    /// A hit forces the feat's `maneuver_condition` (for example `prone`).
    Knockdown,
    /// The attack also strikes a second enemy adjacent to the target.
    Cleave,
    /// Extra damage dice when the target is flanked or has a condition.
    SneakAttack,
    /// Trade offense for armor until the next turn.
    DefensiveStance,
}

/// The rules numbers of a [`ManeuverKind`], as pure data for combat to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManeuverProfile {
    /// Turn resource spent to use the maneuver.
    pub action_cost: ActionCost,
    /// Added to the attack roll (negative is a penalty).
    pub attack_modifier: i32,
    /// Flat damage added on a hit.
    pub damage_bonus: i32,
    /// Added to armor class until the user's next turn.
    pub ac_bonus: i32,
    /// Rounds before the maneuver can be used again.
    pub cooldown_rounds: u8,
    /// Further adjacent enemies the attack also hits.
    pub extra_targets: u8,
    /// Extra damage dice (d6 each) dealt only when the target is flanked or
    /// already suffers a condition; zero for other maneuvers.
    pub sneak_dice: u8,
    /// Whether a hit applies the feat's `maneuver_condition`.
    pub applies_condition: bool,
}

impl ManeuverKind {
    /// The documented numbers for this maneuver.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::feats::ManeuverKind;
    ///
    /// let p = ManeuverKind::PowerAttack.profile();
    /// assert_eq!((p.attack_modifier, p.damage_bonus), (-2, 4));
    /// ```
    #[must_use]
    pub const fn profile(self) -> ManeuverProfile {
        let none = ManeuverProfile {
            action_cost: ActionCost::Free,
            attack_modifier: 0,
            damage_bonus: 0,
            ac_bonus: 0,
            cooldown_rounds: 0,
            extra_targets: 0,
            sneak_dice: 0,
            applies_condition: false,
        };
        match self {
            Self::PowerAttack => ManeuverProfile {
                attack_modifier: -2,
                damage_bonus: 4,
                ..none
            },
            Self::Knockdown => ManeuverProfile {
                action_cost: ActionCost::Action,
                attack_modifier: -2,
                cooldown_rounds: 3,
                applies_condition: true,
                ..none
            },
            Self::Cleave => ManeuverProfile {
                action_cost: ActionCost::Action,
                attack_modifier: -2,
                cooldown_rounds: 2,
                extra_targets: 1,
                ..none
            },
            Self::SneakAttack => ManeuverProfile {
                sneak_dice: 2,
                ..none
            },
            Self::DefensiveStance => ManeuverProfile {
                action_cost: ActionCost::BonusAction,
                attack_modifier: -4,
                ac_bonus: 4,
                ..none
            },
        }
    }
}

/// A modification applied to a spell as it is cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Metamagic {
    /// Doubles duration.
    Extend,
    /// Raises damage and healing by half.
    Empower,
    /// Doubles the area of effect.
    Widen,
    /// Casts as a bonus action.
    Quicken,
}

/// The rules numbers of a [`Metamagic`]. Multipliers are percentages, so `100`
/// leaves the value unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetamagicProfile {
    /// Extra spell points charged on top of the spell's cost.
    pub sp_surcharge: u16,
    /// Duration multiplier in percent.
    pub duration_pct: u16,
    /// Damage and healing multiplier in percent.
    pub effect_pct: u16,
    /// Area multiplier in percent.
    pub area_pct: u16,
    /// Replaces the spell's action cost when set.
    pub action_cost: Option<ActionCost>,
}

impl Metamagic {
    /// The documented numbers for this metamagic.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::feats::Metamagic;
    ///
    /// assert_eq!(Metamagic::Empower.profile().effect_pct, 150);
    /// assert_eq!(Metamagic::Empower.total_cost(10), 13);
    /// ```
    #[must_use]
    pub const fn profile(self) -> MetamagicProfile {
        let base = MetamagicProfile {
            sp_surcharge: 0,
            duration_pct: 100,
            effect_pct: 100,
            area_pct: 100,
            action_cost: None,
        };
        match self {
            Self::Extend => MetamagicProfile {
                sp_surcharge: 1,
                duration_pct: 200,
                ..base
            },
            Self::Empower => MetamagicProfile {
                sp_surcharge: 3,
                effect_pct: 150,
                ..base
            },
            Self::Widen => MetamagicProfile {
                sp_surcharge: 2,
                area_pct: 200,
                ..base
            },
            Self::Quicken => MetamagicProfile {
                sp_surcharge: 4,
                action_cost: Some(ActionCost::BonusAction),
                ..base
            },
        }
    }

    /// Spell points to cast a spell of `base_cost` with this metamagic.
    #[must_use]
    pub const fn total_cost(self, base_cost: u16) -> u16 {
        base_cost.saturating_add(self.profile().sp_surcharge)
    }
}

/// One entry of `feats.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Flavor and rules text.
    #[serde(default)]
    pub description: String,
    /// Every requirement must be met to take the feat.
    #[serde(default)]
    pub prerequisites: Vec<FeatPrerequisite>,
    /// Permanent bonuses while the feat is held.
    #[serde(default)]
    pub passive: Vec<PassiveModifier>,
    /// Maneuver unlocked, if any.
    #[serde(default)]
    pub maneuver: Option<ManeuverKind>,
    /// Condition applied by the maneuver (used by `Knockdown`).
    #[serde(default)]
    pub maneuver_condition: Option<ContentId>,
    /// Metamagic unlocked, if any.
    #[serde(default)]
    pub metamagic: Option<Metamagic>,
}

/// A prerequisite a character does not meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmetPrerequisite {
    /// The failed requirement.
    pub prerequisite: FeatPrerequisite,
}

/// Why a feat cannot be taken.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum FeatError {
    /// The feat is not in the database.
    #[error("Unknown feat '{0}'")]
    UnknownFeat(ContentId),
    /// The character already has the feat.
    #[error("Feat '{0}' is already held")]
    AlreadyHeld(ContentId),
    /// At least one prerequisite fails.
    #[error("Feat '{feat}' has {} unmet prerequisite(s)", .unmet.len())]
    Unmet {
        /// The feat.
        feat: ContentId,
        /// The failed requirements.
        unmet: Vec<UnmetPrerequisite>,
    },
    /// Every feat slot is used.
    #[error("No free feat slot: {slots} slot(s), {taken} taken")]
    NoFreeSlot {
        /// Slots available at the character's level.
        slots: u32,
        /// Feats already held.
        taken: u32,
    },
}

/// Feat slots at `level`: one at level 1 and one more every three levels.
///
/// # Examples
///
/// ```
/// use acrux_domain::feats::feat_slots;
///
/// assert_eq!([feat_slots(1), feat_slots(3), feat_slots(6)], [1, 2, 3]);
/// ```
#[must_use]
pub const fn feat_slots(level: u32) -> u32 {
    1 + level / 3
}

/// The summed passive modifiers of a character's feats.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PassiveTotals {
    /// Attack roll bonus.
    pub attack: i32,
    /// Armor class bonus.
    pub armor_class: i32,
    /// Weapon damage bonus.
    pub damage: i32,
    /// Initiative bonus.
    pub initiative: i32,
    /// Movement bonus in meters per round.
    pub movement_m: f32,
    /// Bonus per skill.
    pub skills: BTreeMap<ContentId, i32>,
    /// Maximum hit points added in total (`MaxHpPerLevel` times level).
    pub max_hp: u32,
    /// Maximum spell points added.
    pub spell_points: u32,
}

/// A maneuver a character can use, and the feat that grants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownManeuver {
    /// Granting feat.
    pub feat_id: ContentId,
    /// The maneuver.
    pub kind: ManeuverKind,
    /// Condition it applies, if any.
    pub condition: Option<ContentId>,
}

/// All feat definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeatDatabase {
    entries: BTreeMap<ContentId, FeatDefinition>,
}

fn find_cycle(
    id: &ContentId,
    entries: &BTreeMap<ContentId, FeatDefinition>,
    visiting: &mut Vec<ContentId>,
    done: &mut Vec<ContentId>,
) -> Option<ContentId> {
    if done.contains(id) {
        return None;
    }
    if visiting.contains(id) {
        return Some(id.clone());
    }
    visiting.push(id.clone());
    if let Some(feat) = entries.get(id) {
        for prerequisite in &feat.prerequisites {
            if let FeatPrerequisite::Feat(next) = prerequisite
                && let Some(found) = find_cycle(next, entries, visiting, done)
            {
                return Some(found);
            }
        }
    }
    visiting.pop();
    done.push(id.clone());
    None
}

impl FeatDatabase {
    /// Parses a RON list of definitions and validates it: unique ids, a
    /// non-empty name, prior-feat prerequisites that exist and are not the feat
    /// itself, and no cycle in the prerequisite graph.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::feats::FeatDatabase;
    ///
    /// let db = FeatDatabase::from_ron(r#"[
    ///     (id: "power_attack", name: "Power Attack",
    ///      prerequisites: [MinAttribute(attribute: Might, value: 13)],
    ///      maneuver: Some(PowerAttack)),
    /// ]"#)?;
    /// assert_eq!(db.len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &FeatDefinition| &entry.id)?;
        for entry in entries.values() {
            let invalid = |reason: String| RulesError::Invalid {
                id: entry.id.clone(),
                reason,
            };
            if entry.name.trim().is_empty() {
                return Err(invalid("name is empty".to_string()));
            }
            for prerequisite in &entry.prerequisites {
                if let FeatPrerequisite::Feat(prior) = prerequisite {
                    if *prior == entry.id {
                        return Err(invalid("requires itself".to_string()));
                    }
                    if !entries.contains_key(prior) {
                        return Err(invalid(format!("unknown prerequisite feat '{prior}'")));
                    }
                }
            }
        }
        let (mut visiting, mut done) = (Vec::new(), Vec::new());
        for id in entries.keys() {
            if let Some(culprit) = find_cycle(id, &entries, &mut visiting, &mut done) {
                return Err(RulesError::Invalid {
                    id: culprit,
                    reason: "prerequisite cycle".to_string(),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Reads and parses a RON file.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on I/O, parse, or validation failure.
    pub fn load_from_file(path: &Path) -> Result<Self, RulesError> {
        Self::from_ron(&read(path)?)
    }

    /// Looks up one definition.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&FeatDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &FeatDefinition> {
        self.entries.values()
    }

    /// Number of definitions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the database holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn is_met(
        prerequisite: &FeatPrerequisite,
        sheet: &CharacterSheet,
        rules: &RulesContent,
    ) -> bool {
        match prerequisite {
            FeatPrerequisite::MinAttribute { attribute, value } => {
                sheet.stats.get(*attribute).current >= *value
            }
            FeatPrerequisite::MinLevel(level) => sheet.level >= *level,
            FeatPrerequisite::Class(class) => sheet.has_class(class),
            FeatPrerequisite::MinSkill { skill_id, rank } => {
                let resolved = rules
                    .skills
                    .get(skill_id)
                    .zip(rules.races.get(&sheet.race_id))
                    .map(|(skill, race)| {
                        effective_skill_multi(skill, sheet, &rules.classes, race).total
                    });
                resolved.unwrap_or_else(|| i32::from(sheet.trained_rank(skill_id)))
                    >= i32::from(*rank)
            }
            FeatPrerequisite::Feat(prior) => sheet.feats.contains(prior),
            FeatPrerequisite::Race(race) => sheet.race_id == *race,
        }
    }

    /// The prerequisites of `feat` the character fails. Empty for an unknown
    /// feat; use [`Self::take_feat`] to distinguish that case.
    #[must_use]
    pub fn unmet_prerequisites(
        &self,
        feat: &ContentId,
        sheet: &CharacterSheet,
        rules: &RulesContent,
    ) -> Vec<UnmetPrerequisite> {
        self.get(feat)
            .map(|def| {
                def.prerequisites
                    .iter()
                    .filter(|p| !Self::is_met(p, sheet, rules))
                    .map(|p| UnmetPrerequisite {
                        prerequisite: p.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether `sheet` could take `feat` now: known, not held, prerequisites
    /// met, and a slot free.
    #[must_use]
    pub fn can_take(&self, feat: &ContentId, sheet: &CharacterSheet, rules: &RulesContent) -> bool {
        self.check(feat, sheet, rules).is_ok()
    }

    fn check(
        &self,
        feat: &ContentId,
        sheet: &CharacterSheet,
        rules: &RulesContent,
    ) -> Result<(), FeatError> {
        if !self.entries.contains_key(feat) {
            return Err(FeatError::UnknownFeat(feat.clone()));
        }
        if sheet.feats.contains(feat) {
            return Err(FeatError::AlreadyHeld(feat.clone()));
        }
        let unmet = self.unmet_prerequisites(feat, sheet, rules);
        if !unmet.is_empty() {
            return Err(FeatError::Unmet {
                feat: feat.clone(),
                unmet,
            });
        }
        let slots = feat_slots(sheet.level);
        let taken = u32::try_from(sheet.feats.len()).unwrap_or(u32::MAX);
        if taken >= slots {
            return Err(FeatError::NoFreeSlot { slots, taken });
        }
        Ok(())
    }

    /// Adds `feat_id` to the sheet.
    ///
    /// # Errors
    ///
    /// Returns [`FeatError`] when the feat is unknown, held, has unmet
    /// prerequisites, or no slot is free.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::character::CharacterSheet;
    /// use acrux_domain::feats::FeatDatabase;
    /// use acrux_domain::rules::RulesContent;
    /// use acrux_domain::stats::Stats;
    /// use acrux_domain::types::ContentId;
    ///
    /// let mut rules = RulesContent::default();
    /// rules.classes = acrux_domain::classes::ClassDatabase::from_ron(
    ///     r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
    /// rules.races = acrux_domain::races::RaceDatabase::from_ron(
    ///     r#"[(id: "human", name: "Human")]"#)?;
    /// rules.feats = FeatDatabase::from_ron(r#"[(id: "toughness", name: "Toughness")]"#)?;
    /// let class = rules.classes.iter().next().ok_or("class")?;
    /// let race = rules.races.iter().next().ok_or("race")?;
    /// let mut hero = CharacterSheet::create(ContentId::new("ada")?, "Ada", class, race, Stats::default());
    /// rules.feats.take_feat(&mut hero, &ContentId::new("toughness")?, &rules)?;
    /// assert_eq!(hero.feats.len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn take_feat(
        &self,
        sheet: &mut CharacterSheet,
        feat_id: &ContentId,
        rules: &RulesContent,
    ) -> Result<(), FeatError> {
        self.check(feat_id, sheet, rules)?;
        sheet.feats.insert(feat_id.clone());
        Ok(())
    }

    /// Sums the passive modifiers of every feat the sheet holds. Feats missing
    /// from the database are ignored.
    #[must_use]
    pub fn passive_totals(&self, sheet: &CharacterSheet) -> PassiveTotals {
        let mut totals = PassiveTotals::default();
        for feat in sheet.feats.iter().filter_map(|id| self.get(id)) {
            for modifier in &feat.passive {
                match modifier {
                    PassiveModifier::AttackBonus(v) => totals.attack += v,
                    PassiveModifier::ArmorClass(v) => totals.armor_class += v,
                    PassiveModifier::Damage(v) => totals.damage += v,
                    PassiveModifier::Initiative(v) => totals.initiative += v,
                    PassiveModifier::MovementM(v) => totals.movement_m += v,
                    PassiveModifier::Skill { skill_id, bonus } => {
                        *totals.skills.entry(skill_id.clone()).or_insert(0) += bonus;
                    }
                    PassiveModifier::MaxHpPerLevel(v) => {
                        totals.max_hp = totals
                            .max_hp
                            .saturating_add(u32::from(*v).saturating_mul(sheet.level));
                    }
                    PassiveModifier::SpellPoints(v) => {
                        totals.spell_points = totals.spell_points.saturating_add(u32::from(*v));
                    }
                }
            }
        }
        totals
    }

    /// The maneuvers unlocked by the sheet's feats.
    #[must_use]
    pub fn maneuvers_known(&self, sheet: &CharacterSheet) -> Vec<KnownManeuver> {
        sheet
            .feats
            .iter()
            .filter_map(|id| self.get(id))
            .filter_map(|feat| {
                feat.maneuver.map(|kind| KnownManeuver {
                    feat_id: feat.id.clone(),
                    kind,
                    condition: feat.maneuver_condition.clone(),
                })
            })
            .collect()
    }

    /// The metamagics unlocked by the sheet's feats.
    #[must_use]
    pub fn metamagic_known(&self, sheet: &CharacterSheet) -> Vec<Metamagic> {
        sheet
            .feats
            .iter()
            .filter_map(|id| self.get(id))
            .filter_map(|feat| feat.metamagic)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classes::ClassDatabase;
    use crate::races::RaceDatabase;
    use crate::skills::SkillDatabase;
    use crate::stats::Stats;

    fn id(s: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
        Ok(ContentId::new(s)?)
    }

    fn rules() -> Result<RulesContent, Box<dyn std::error::Error>> {
        Ok(RulesContent {
            classes: ClassDatabase::from_ron(
                r#"[(id: "knight", name: "Knight", hit_die: 10),
                (id: "rogue", name: "Rogue", hit_die: 8)]"#,
            )?,
            races: RaceDatabase::from_ron(
                r#"[(id: "human", name: "Human"), (id: "elf", name: "Elf")]"#,
            )?,
            skills: SkillDatabase::from_ron(
                r#"[(id: "stealth", name: "Stealth", category: Utility, scaling: Linear(per_level: 0), max_rank: 20)]"#,
            )?,
            feats: FeatDatabase::from_ron(
                r#"[
            (id: "tough", name: "Tough"),
            (id: "might13", name: "A", prerequisites: [MinAttribute(attribute: Might, value: 13)]),
            (id: "lvl4", name: "B", prerequisites: [MinLevel(4)]),
            (id: "rogue_only", name: "C", prerequisites: [Class("rogue")]),
            (id: "sneaky", name: "D", prerequisites: [MinSkill(skill_id: "stealth", rank: 5)]),
            (id: "chain", name: "E", prerequisites: [Feat("tough")]),
            (id: "elven", name: "F", prerequisites: [Race("elf")]),
            ]"#,
            )?,
            ..RulesContent::default()
        })
    }

    fn hero(rules: &RulesContent) -> Result<CharacterSheet, Box<dyn std::error::Error>> {
        let class = rules.classes.get(&id("knight")?).ok_or("class")?;
        let race = rules.races.get(&id("human")?).ok_or("race")?;
        Ok(CharacterSheet::create(
            id("h")?,
            "H",
            class,
            race,
            Stats::default(),
        ))
    }

    #[test]
    fn test_unmet_prerequisites_by_kind_reports_failures() -> Result<(), Box<dyn std::error::Error>>
    {
        let rules = rules()?;
        let mut sheet = hero(&rules)?;
        sheet.stats.might = crate::stats::AttributePair::new(13);
        sheet.level = 4;
        sheet.extra_classes.push(crate::character::ClassLevel {
            class_id: id("rogue")?,
            levels: 1,
        });
        sheet.skill_ranks.insert(id("stealth")?, 5);
        sheet.feats.insert(id("tough")?);
        let met = ["tough", "might13", "lvl4", "rogue_only", "sneaky", "chain"];
        for feat in met {
            assert!(
                rules
                    .feats
                    .unmet_prerequisites(&id(feat)?, &sheet, &rules)
                    .is_empty(),
                "{feat}"
            );
        }
        // Race fails, and every other kind fails on a fresh sheet.
        let fresh = hero(&rules)?;
        for feat in ["might13", "lvl4", "rogue_only", "sneaky", "chain", "elven"] {
            assert_eq!(
                rules
                    .feats
                    .unmet_prerequisites(&id(feat)?, &fresh, &rules)
                    .len(),
                1,
                "{feat}"
            );
        }
        assert!(
            rules
                .feats
                .unmet_prerequisites(&id("elven")?, &sheet, &rules)
                .len()
                == 1
        );
        Ok(())
    }

    #[test]
    fn test_take_feat_enforces_slots_and_rules() -> Result<(), Box<dyn std::error::Error>> {
        let rules = rules()?;
        let mut sheet = hero(&rules)?;
        let db = &rules.feats;
        assert_eq!(
            db.take_feat(&mut sheet, &id("nope")?, &rules),
            Err(FeatError::UnknownFeat(id("nope")?))
        );
        assert!(matches!(
            db.take_feat(&mut sheet, &id("lvl4")?, &rules),
            Err(FeatError::Unmet { .. })
        ));
        db.take_feat(&mut sheet, &id("tough")?, &rules)?;
        assert_eq!(
            db.take_feat(&mut sheet, &id("tough")?, &rules),
            Err(FeatError::AlreadyHeld(id("tough")?))
        );
        // Level 1 has one slot.
        assert_eq!(
            db.take_feat(&mut sheet, &id("chain")?, &rules),
            Err(FeatError::NoFreeSlot { slots: 1, taken: 1 })
        );
        sheet.level = 3;
        assert!(db.can_take(&id("chain")?, &sheet, &rules));
        db.take_feat(&mut sheet, &id("chain")?, &rules)?;
        assert_eq!(sheet.feats.len(), 2);
        Ok(())
    }

    #[test]
    fn test_from_ron_rejects_bad_prerequisite_graphs() {
        let cases = [
            (
                r#"[(id: "a", name: "A", prerequisites: [Feat("a")])]"#,
                false,
            ),
            (
                r#"[(id: "a", name: "A", prerequisites: [Feat("zzz")])]"#,
                false,
            ),
            (
                r#"[(id: "a", name: "A", prerequisites: [Feat("b")]),
                    (id: "b", name: "B", prerequisites: [Feat("c")]),
                    (id: "c", name: "C", prerequisites: [Feat("a")])]"#,
                false,
            ),
            (
                r#"[(id: "a", name: "A", prerequisites: [Feat("b"), Feat("c")]),
                    (id: "b", name: "B", prerequisites: [Feat("c")]),
                    (id: "c", name: "C")]"#,
                true,
            ),
            (r#"[(id: "a", name: "A"), (id: "a", name: "B")]"#, false),
            (r#"[(id: "a", name: " ")]"#, false),
        ];
        for (text, ok) in cases {
            assert_eq!(FeatDatabase::from_ron(text).is_ok(), ok, "{text}");
        }
    }

    #[test]
    fn test_feats_wire_format_parses_maneuvers_and_passives()
    -> Result<(), Box<dyn std::error::Error>> {
        let db = FeatDatabase::from_ron(
            r#"[(id: "knockdown", name: "Knockdown", maneuver: Some(Knockdown),
                 maneuver_condition: Some("prone"),
                 passive: [AttackBonus(1), MovementM(1.5), Skill(skill_id: "stealth", bonus: 2),
                           MaxHpPerLevel(1), SpellPoints(3)],
                 metamagic: Some(Quicken))]"#,
        )?;
        let rules = RulesContent {
            feats: db,
            ..RulesContent::default()
        };
        let mut sheet = hero(&self::rules()?)?;
        sheet.level = 5;
        sheet.feats.insert(id("knockdown")?);
        let totals = rules.feats.passive_totals(&sheet);
        assert_eq!(
            (totals.attack, totals.max_hp, totals.spell_points),
            (1, 5, 3)
        );
        assert_eq!(totals.skills.get(&id("stealth")?), Some(&2));
        let known = rules.feats.maneuvers_known(&sheet);
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].kind, ManeuverKind::Knockdown);
        assert_eq!(known[0].condition, Some(id("prone")?));
        assert!(known[0].kind.profile().applies_condition);
        assert_eq!(
            rules.feats.metamagic_known(&sheet),
            vec![Metamagic::Quicken]
        );
        Ok(())
    }
}
