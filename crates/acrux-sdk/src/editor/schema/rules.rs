// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shapes for classes, levels, races, proficiencies, skills, and feats.

use super::content::*;
use super::{Payload, Shape, Variant};

static CASTER: Shape =
    Shape::Struct(&[("school", &ID), ("stat", &ATTRIBUTE), ("full_caster", &NO)]);
static OPT_CASTER: Shape = Shape::Optional(&CASTER);
static SKILL_GRANT: Shape = Shape::Struct(&[
    ("skill_id", &SKILL),
    ("flat_bonus", &I16),
    ("per_level_bonus", &I16),
]);
static SKILL_GRANTS: Shape = Shape::List(&SKILL_GRANT);
static ATTRIBUTE_MINIMUM: Shape = Shape::Tuple(&[&ATTRIBUTE, &U8]);
static OPT_ATTRIBUTE_MINIMUM: Shape = Shape::Optional(&ATTRIBUTE_MINIMUM);
static HIT_DIE: Shape = Shape::Int {
    default: 8,
    min: 1,
    max: 255,
};

/// `ClassDefinition` (`classes.ron`).
pub static CLASS_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("hit_die", &HIT_DIE),
    ("caster", &OPT_CASTER),
    ("proficiencies", &PROFICIENCIES),
    ("skill_grants", &SKILL_GRANTS),
    ("starting_items", &ITEMS),
    ("multiclass_requirement", &OPT_ATTRIBUTE_MINIMUM),
]);

static THRESHOLDS: Shape = Shape::List(&U64);

/// `ClassLevelThresholds` (`levels.ron`); the id is a class id.
pub static LEVEL_RECORD: Shape = Shape::Struct(&[("id", &CLASS), ("thresholds", &THRESHOLDS)]);

static STAT_MODIFIERS: Shape = Shape::Map(&ATTRIBUTE, &I8);
static MOVEMENT: Shape = Shape::Float(9.0);

/// `RaceDefinition` (`races.ron`).
pub static RACE_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("stat_modifiers", &STAT_MODIFIERS),
    ("resistances", &RESISTANCES),
    ("movement_m", &MOVEMENT),
    ("proficiencies", &PROFICIENCIES),
    ("skill_grants", &SKILL_GRANTS),
    ("incompatible_item_tags", &TEXT_LIST),
]);

static PROFICIENCY_CATEGORY: Shape = Shape::Choice(&["Weapon", "Armor", "Shield", "MagicItem"]);

/// `ProficiencyDefinition` (`proficiencies.ron`).
pub static PROFICIENCY_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("category", &PROFICIENCY_CATEGORY),
    ("description", &MULTILINE),
]);

static SKILL_CATEGORY: Shape =
    Shape::Choice(&["Combat", "Exploration", "Knowledge", "Social", "Utility"]);
static BONUSES: Shape = Shape::List(&U16);
static SCALING: Shape = Shape::Enum(&[
    Variant {
        name: "Flat",
        payload: Payload::Unit,
    },
    Variant {
        name: "Linear",
        payload: Payload::Value(&Shape::Struct(&[("per_level", &U16_ONE)])),
    },
    Variant {
        name: "Step",
        payload: Payload::Value(&Shape::Struct(&[
            ("every_levels", &U16_ONE),
            ("bonus", &U16_ONE),
        ])),
    },
    Variant {
        name: "Table",
        payload: Payload::Value(&Shape::Struct(&[("bonuses", &BONUSES)])),
    },
]);
static MAX_RANK: Shape = Shape::Int {
    default: 20,
    min: 1,
    max: 65_535,
};

/// `SkillDefinition` (`skills.ron`).
pub static SKILL_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("category", &SKILL_CATEGORY),
    ("description", &MULTILINE),
    ("scaling", &SCALING),
    ("max_rank", &MAX_RANK),
]);

static PREREQUISITE: Shape = Shape::Enum(&[
    Variant {
        name: "MinAttribute",
        payload: Payload::Value(&Shape::Struct(&[("attribute", &ATTRIBUTE), ("value", &U8)])),
    },
    Variant {
        name: "MinLevel",
        payload: Payload::Value(&U32_ONE),
    },
    Variant {
        name: "Class",
        payload: Payload::Value(&CLASS),
    },
    Variant {
        name: "MinSkill",
        payload: Payload::Value(&Shape::Struct(&[("skill_id", &SKILL), ("rank", &U16_ONE)])),
    },
    Variant {
        name: "Feat",
        payload: Payload::Value(&FEAT),
    },
    Variant {
        name: "Race",
        payload: Payload::Value(&RACE),
    },
]);
static PREREQUISITES: Shape = Shape::List(&PREREQUISITE);
static PASSIVE: Shape = Shape::Enum(&[
    Variant {
        name: "AttackBonus",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "ArmorClass",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "Damage",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "Initiative",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "MovementM",
        payload: Payload::Value(&ONE),
    },
    Variant {
        name: "Skill",
        payload: Payload::Value(&Shape::Struct(&[("skill_id", &SKILL), ("bonus", &I32)])),
    },
    Variant {
        name: "MaxHpPerLevel",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "SpellPoints",
        payload: Payload::Value(&U16_ONE),
    },
]);
static PASSIVES: Shape = Shape::List(&PASSIVE);
static MANEUVER: Shape = Shape::Choice(&[
    "PowerAttack",
    "Knockdown",
    "Cleave",
    "SneakAttack",
    "DefensiveStance",
]);
static OPT_MANEUVER: Shape = Shape::Optional(&MANEUVER);
static METAMAGIC: Shape = Shape::Choice(&["Extend", "Empower", "Widen", "Quicken"]);
static OPT_METAMAGIC: Shape = Shape::Optional(&METAMAGIC);

/// `FeatDefinition` (`feats.ron`).
pub static FEAT_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("prerequisites", &PREREQUISITES),
    ("passive", &PASSIVES),
    ("maneuver", &OPT_MANEUVER),
    ("maneuver_condition", &OPT_CONDITION),
    ("metamagic", &OPT_METAMAGIC),
]);
