// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shapes for shared value types, items, spells, conditions, and monsters.

use super::{Payload, RefKind, Shape, Variant};

macro_rules! ints {
    ($($(#[$doc:meta])* $name:ident = $default:expr, $min:expr, $max:expr;)*) => {$(
        $(#[$doc])*
        pub static $name: Shape = Shape::Int { default: $default, min: $min, max: $max };
    )*};
}

ints! {
    /// `u8` starting at zero.
    U8 = 0, 0, 255;
    /// `u8` starting at one.
    U8_ONE = 1, 0, 255;
    /// `i8`.
    I8 = 0, -128, 127;
    /// `u16`.
    U16 = 0, 0, 65_535;
    /// `u16` starting at one.
    U16_ONE = 1, 0, 65_535;
    /// `i16`.
    I16 = 0, -32_768, 32_767;
    /// `u32`.
    U32 = 0, 0, 4_294_967_295;
    /// `u32` starting at one.
    U32_ONE = 1, 0, 4_294_967_295;
    /// `i32`.
    I32 = 0, -2_147_483_648, 2_147_483_647;
    /// `u64`.
    U64 = 0, 0, 9_007_199_254_740_991;
    /// A percentage.
    PERCENT = 0, 0, 100;
}

/// A free text field.
pub static TEXT: Shape = Shape::Text("");
/// A required display name.
pub static NAME: Shape = Shape::Text("New Entry");
/// Long text.
pub static MULTILINE: Shape = Shape::Multiline;
/// A locally defined slug.
pub static ID: Shape = Shape::Id;
/// `false` by default.
pub static NO: Shape = Shape::Bool(false);
/// `true` by default.
pub static YES: Shape = Shape::Bool(true);
/// `0.0`.
pub static ZERO: Shape = Shape::Float(0.0);
/// `1.0`.
pub static ONE: Shape = Shape::Float(1.0);

macro_rules! refs {
    ($($(#[$doc:meta])* $name:ident, $opt:ident, $list:ident => $kind:ident;)*) => {$(
        $(#[$doc])*
        pub static $name: Shape = Shape::Ref(RefKind::$kind);
        $(#[$doc])*
        pub static $opt: Shape = Shape::Optional(&$name);
        $(#[$doc])*
        pub static $list: Shape = Shape::List(&$name);
    )*};
}

refs! {
    /// Model reference.
    MODEL, OPT_MODEL, MODELS => Model;
    /// Item reference.
    ITEM, OPT_ITEM, ITEMS => Item;
    /// Spell reference.
    SPELL, OPT_SPELL, SPELLS => Spell;
    /// Condition reference.
    CONDITION_ID, OPT_CONDITION, CONDITION_IDS => Condition;
    /// Monster reference.
    MONSTER, OPT_MONSTER, MONSTERS => Monster;
    /// Class reference.
    CLASS, OPT_CLASS, CLASSES => Class;
    /// Race reference.
    RACE, OPT_RACE, RACES => Race;
    /// Proficiency reference.
    PROFICIENCY, OPT_PROFICIENCY, PROFICIENCIES => Proficiency;
    /// Skill reference.
    SKILL, OPT_SKILL, SKILLS => Skill;
    /// Quest reference.
    QUEST, OPT_QUEST, QUESTS => Quest;
    /// Dialogue reference.
    DIALOGUE, OPT_DIALOGUE, DIALOGUES => Dialogue;
    /// NPC reference.
    NPC, OPT_NPC, NPCS => Npc;
    /// Stock template reference.
    STOCK, OPT_STOCK, STOCKS => StockTemplate;
    /// Companion reference.
    COMPANION, OPT_COMPANION, COMPANIONS => Companion;
    /// Feat reference.
    FEAT, OPT_FEAT, FEATS => Feat;
    /// Area reference.
    AREA, OPT_AREA, AREAS => Area;
    /// Script reference.
    SCRIPT, OPT_SCRIPT, SCRIPTS => Script;
    /// Audio clip reference.
    AUDIO_CLIP, OPT_AUDIO, AUDIO_CLIPS => Audio;
    /// Waypoint reference.
    WAYPOINT, OPT_WAYPOINT, WAYPOINTS => Waypoint;
    /// Trigger reference.
    TRIGGER, OPT_TRIGGER, TRIGGERS => Trigger;
    /// Party member reference.
    CHARACTER, OPT_CHARACTER, CHARACTERS => Character;
    /// Building slot reference.
    SLOT, OPT_SLOT, SLOTS => BuildingSlot;
}

/// A list of free text strings.
pub static TEXT_LIST: Shape = Shape::List(&TEXT);
/// Optional free text.
pub static OPT_TEXT: Shape = Shape::Optional(&TEXT);
/// Two floats.
pub static VEC2: Shape = Shape::Tuple(&[&ZERO, &ZERO]);
/// Three floats.
pub static VEC3: Shape = Shape::Tuple(&[&ZERO, &ZERO, &ZERO]);
/// A per-axis scale.
pub static SCALE3: Shape = Shape::Tuple(&[&ONE, &ONE, &ONE]);
/// An RGB color.
pub static RGB: Shape = Shape::Tuple(&[&ONE, &ONE, &ONE]);
/// An RGBA color.
pub static RGBA: Shape = Shape::Tuple(&[&ONE, &ONE, &ONE, &ONE]);

/// `Attribute` variants.
pub static ATTRIBUTE: Shape = Shape::Choice(&[
    "Might",
    "Intellect",
    "Personality",
    "Endurance",
    "Speed",
    "Accuracy",
    "Luck",
]);
/// `DamageType` variants.
pub static DAMAGE_TYPE: Shape = Shape::Choice(&[
    "Physical",
    "Magic",
    "Fire",
    "Cold",
    "Electricity",
    "Acid",
    "Fear",
    "Poison",
]);
/// `ActionCost` variants.
pub static ACTION_COST: Shape = Shape::Choice(&["Action", "BonusAction", "Reaction", "Free"]);
/// Optional action cost.
pub static OPT_ACTION_COST: Shape = Shape::Optional(&ACTION_COST);

static RADIUS: Shape = Shape::Float(3.0);
static LENGTH: Shape = Shape::Float(6.0);
static ANGLE: Shape = Shape::Float(60.0);
static WIDTH: Shape = Shape::Float(1.5);
/// `AoeShape`.
pub static AOE: Shape = Shape::Enum(&[
    Variant {
        name: "Sphere",
        payload: Payload::Value(&Shape::Struct(&[("radius_m", &RADIUS)])),
    },
    Variant {
        name: "Cone",
        payload: Payload::Value(&Shape::Struct(&[
            ("length_m", &LENGTH),
            ("angle_deg", &ANGLE),
        ])),
    },
    Variant {
        name: "Line",
        payload: Payload::Value(&Shape::Struct(&[
            ("length_m", &LENGTH),
            ("width_m", &WIDTH),
        ])),
    },
    Variant {
        name: "Cylinder",
        payload: Payload::Value(&Shape::Struct(&[
            ("radius_m", &RADIUS),
            ("height_m", &LENGTH),
        ])),
    },
]);
/// Optional area of effect.
pub static OPT_AOE: Shape = Shape::Optional(&AOE);

static DIE_SIDES: Shape = Shape::Int {
    default: 6,
    min: 1,
    max: 255,
};
/// `DiceRoll`.
pub static DICE: Shape =
    Shape::Struct(&[("count", &U8_ONE), ("sides", &DIE_SIDES), ("bonus", &I16)]);

static STAT: Shape = Shape::Int {
    default: 10,
    min: 0,
    max: 255,
};
static STAT_PAIR: Shape = Shape::Struct(&[("base", &STAT), ("current", &STAT)]);
static RESIST_PAIR: Shape = Shape::Struct(&[("base", &U8), ("current", &U8)]);
/// `Stats`.
pub static STATS: Shape = Shape::Struct(&[
    ("might", &STAT_PAIR),
    ("intellect", &STAT_PAIR),
    ("personality", &STAT_PAIR),
    ("endurance", &STAT_PAIR),
    ("speed", &STAT_PAIR),
    ("accuracy", &STAT_PAIR),
    ("luck", &STAT_PAIR),
]);
/// Optional stats.
pub static OPT_STATS: Shape = Shape::Optional(&STATS);
/// `Resistances`.
pub static RESISTANCES: Shape = Shape::Struct(&[
    ("magic", &RESIST_PAIR),
    ("fire", &RESIST_PAIR),
    ("cold", &RESIST_PAIR),
    ("electricity", &RESIST_PAIR),
    ("acid", &RESIST_PAIR),
    ("fear", &RESIST_PAIR),
    ("poison", &RESIST_PAIR),
    ("psychic", &RESIST_PAIR),
]);

/// `ScriptHook` names.
pub static SCRIPT_HOOK: Shape = Shape::Choice(&[
    "OnAreaEnter",
    "OnAreaExit",
    "OnTriggerEnter",
    "OnTriggerExit",
    "OnHeartbeat",
    "OnSpawn",
    "OnPerception",
    "OnDialogueStart",
    "OnUsed",
    "OnLockTamper",
    "OnDamaged",
    "OnDeath",
    "OnCombatRoundEnd",
    "OnRest",
]);
/// `ScriptBindings`.
pub static BINDINGS: Shape = Shape::Map(&SCRIPT_HOOK, &SCRIPT);

static ALIGNMENT_RESTRICTION: Shape = Shape::Choice(&["GoodOnly", "EvilOnly"]);
static OPT_ALIGNMENT_RESTRICTION: Shape = Shape::Optional(&ALIGNMENT_RESTRICTION);
static WEAPON_CLASS: Shape = Shape::Choice(&[
    "Simple",
    "MartialMelee",
    "MartialRanged",
    "Blunt",
    "Unarmed",
]);
static ARMOR_CLASS_KIND: Shape = Shape::Choice(&[
    "Light",
    "Medium",
    "Heavy",
    "Clothing",
    "Shield",
    "Helmet",
    "Shoulders",
    "Cloak",
    "Gloves",
    "Legs",
    "Boots",
]);
static MAGIC_CLASS: Shape = Shape::Choice(&["Arcane", "Divine", "Universal"]);
static OPT_MAGIC_CLASS: Shape = Shape::Optional(&MAGIC_CLASS);
static AMMO_TYPE: Shape = Shape::Choice(&["Arrow", "Bolt", "Stone"]);
static OPT_AMMO_TYPE: Shape = Shape::Optional(&AMMO_TYPE);
static ACCESSORY_SLOT: Shape = Shape::Choice(&["Ring", "Amulet", "Belt", "Cloak"]);
static HANDS: Shape = Shape::Int {
    default: 1,
    min: 1,
    max: 2,
};
static REACH: Shape = Shape::Float(1.5);
static OPT_RANGE: Shape = Shape::Optional(&LENGTH);
static OPT_U16: Shape = Shape::Optional(&U16);

static CONSUMABLE_EFFECT: Shape = Shape::Enum(&[
    Variant {
        name: "HealHp",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "RestoreSp",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "CureCondition",
        payload: Payload::Value(&CONDITION_ID),
    },
    Variant {
        name: "BoostAttribute",
        payload: Payload::Value(&Shape::Tuple(&[&ATTRIBUTE, &I8])),
    },
    Variant {
        name: "BoostResistance",
        payload: Payload::Value(&Shape::Tuple(&[&DAMAGE_TYPE, &I8])),
    },
    Variant {
        name: "IsFood",
        payload: Payload::Value(&U8_ONE),
    },
    Variant {
        name: "Resurrect",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "CastSpell",
        payload: Payload::Value(&SPELL),
    },
    Variant {
        name: "LearnSpell",
        payload: Payload::Value(&SPELL),
    },
]);

static ITEM_TYPE: Shape = Shape::Enum(&[
    Variant {
        name: "Weapon",
        payload: Payload::Value(&Shape::Struct(&[
            ("damage", &DICE),
            ("bonus", &I8),
            ("hands_required", &HANDS),
            ("classification", &WEAPON_CLASS),
            ("damage_type", &DAMAGE_TYPE),
            ("reach_m", &REACH),
            ("range_m", &OPT_RANGE),
            ("action_cost", &ACTION_COST),
            ("aoe_shape", &OPT_AOE),
            ("ammo", &OPT_AMMO_TYPE),
        ])),
    },
    Variant {
        name: "Armor",
        payload: Payload::Value(&Shape::Struct(&[
            ("ac_bonus", &U8_ONE),
            ("weight", &U8),
            ("classification", &ARMOR_CLASS_KIND),
        ])),
    },
    Variant {
        name: "Accessory",
        payload: Payload::Value(&Shape::Struct(&[
            ("slot", &ACCESSORY_SLOT),
            ("classification", &OPT_MAGIC_CLASS),
        ])),
    },
    Variant {
        name: "Consumable",
        payload: Payload::Value(&Shape::Struct(&[
            ("effect", &CONSUMABLE_EFFECT),
            ("is_combat_usable", &NO),
            ("duration_minutes", &OPT_U16),
            ("action_cost", &ACTION_COST),
        ])),
    },
    Variant {
        name: "Ammo",
        payload: Payload::Value(&Shape::Struct(&[
            ("ammo_type", &AMMO_TYPE),
            ("quantity", &U16_ONE),
        ])),
    },
    Variant {
        name: "Quest",
        payload: Payload::Value(&Shape::Struct(&[
            ("quest_id", &QUEST),
            ("is_key_item", &NO),
        ])),
    },
]);

static BONUS_ATTRIBUTE: Shape = Shape::Enum(&[
    Variant {
        name: "Attribute",
        payload: Payload::Value(&ATTRIBUTE),
    },
    Variant {
        name: "Resistance",
        payload: Payload::Value(&DAMAGE_TYPE),
    },
    Variant {
        name: "ArmorClass",
        payload: Payload::Unit,
    },
]);
static BONUS: Shape = Shape::Struct(&[("attribute", &BONUS_ATTRIBUTE), ("value", &I8)]);
static OPT_BONUS: Shape = Shape::Optional(&BONUS);

/// `Item` (`items.ron`).
pub static ITEM_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("item_type", &ITEM_TYPE),
    ("base_cost", &U32),
    ("sell_cost", &U32),
    ("alignment_restriction", &OPT_ALIGNMENT_RESTRICTION),
    ("constant_bonus", &OPT_BONUS),
    ("temporary_bonus", &OPT_BONUS),
    ("spell_effect", &OPT_SPELL),
    ("max_charges", &U8),
    ("is_cursed", &NO),
    ("tags", &TEXT_LIST),
    ("icon_path", &OPT_TEXT),
    ("model_id", &OPT_MODEL),
    ("scripts", &BINDINGS),
]);

static BUFF_KIND: Shape = Shape::Enum(&[
    Variant {
        name: "Protection",
        payload: Payload::Value(&DAMAGE_TYPE),
    },
    Variant {
        name: "Light",
        payload: Payload::Unit,
    },
    Variant {
        name: "Blessing",
        payload: Payload::Unit,
    },
    Variant {
        name: "Shield",
        payload: Payload::Unit,
    },
]);

static SPELL_EFFECT: Shape = Shape::Enum(&[
    Variant {
        name: "Damage",
        payload: Payload::Value(&Shape::Struct(&[
            ("dice", &DICE),
            ("damage_type", &DAMAGE_TYPE),
        ])),
    },
    Variant {
        name: "Heal",
        payload: Payload::Value(&DICE),
    },
    Variant {
        name: "ApplyCondition",
        payload: Payload::Value(&Shape::Struct(&[
            ("condition_id", &CONDITION_ID),
            ("rounds", &U16_ONE),
        ])),
    },
    Variant {
        name: "CureCondition",
        payload: Payload::Value(&CONDITION_ID),
    },
    Variant {
        name: "Buff",
        payload: Payload::Value(&Shape::Struct(&[
            ("kind", &BUFF_KIND),
            ("magnitude", &U8_ONE),
            ("minutes", &U32_ONE),
        ])),
    },
    Variant {
        name: "Resurrect",
        payload: Payload::Value(&Shape::Struct(&[("hp", &U16_ONE)])),
    },
    Variant {
        name: "Leap",
        payload: Payload::Value(&Shape::Struct(&[("max_distance_m", &LENGTH)])),
    },
]);
static SPELL_EFFECTS: Shape = Shape::List(&SPELL_EFFECT);

static SPELL_SCHOOL: Shape = Shape::Choice(&["Cleric", "Sorcerer"]);
static SPELL_CONTEXT: Shape =
    Shape::Choice(&["Anytime", "CombatOnly", "ExplorationOnly", "OutdoorOnly"]);
static SPELL_TARGET: Shape = Shape::Choice(&["Caster", "Ally", "Enemy", "Party", "Point"]);
static SAVING_THROW: Shape = Shape::Struct(&[("attribute", &ATTRIBUTE)]);
static OPT_SAVING_THROW: Shape = Shape::Optional(&SAVING_THROW);

/// `Spell` (`spells.ron`).
pub static SPELL_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("school", &SPELL_SCHOOL),
    ("level", &U8_ONE),
    ("sp_cost", &U16_ONE),
    ("gem_cost", &U32),
    ("context", &SPELL_CONTEXT),
    ("target", &SPELL_TARGET),
    ("description", &MULTILINE),
    ("effects", &SPELL_EFFECTS),
    ("saving_throw", &OPT_SAVING_THROW),
    ("range_m", &ZERO),
    ("action_cost", &ACTION_COST),
    ("aoe_shape", &OPT_AOE),
]);

static DURATION: Shape = Shape::Enum(&[
    Variant {
        name: "Rounds",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "Minutes",
        payload: Payload::Value(&U16_ONE),
    },
    Variant {
        name: "UntilCombatEnd",
        payload: Payload::Unit,
    },
    Variant {
        name: "UntilRest",
        payload: Payload::Unit,
    },
    Variant {
        name: "Permanent",
        payload: Payload::Unit,
    },
]);
static HALF: Shape = Shape::Float(0.5);
static CONDITION_EFFECT: Shape = Shape::Enum(&[
    Variant {
        name: "Attribute",
        payload: Payload::Value(&Shape::Struct(&[
            ("attribute", &ATTRIBUTE),
            ("amount", &I16),
        ])),
    },
    Variant {
        name: "ArmorClass",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "AttackModifier",
        payload: Payload::Value(&I32),
    },
    Variant {
        name: "DamageOverTime",
        payload: Payload::Value(&Shape::Struct(&[
            ("damage", &DICE),
            ("damage_type", &DAMAGE_TYPE),
        ])),
    },
    Variant {
        name: "HealOverTime",
        payload: Payload::Value(&DICE),
    },
    Variant {
        name: "MovementMultiplier",
        payload: Payload::Value(&HALF),
    },
    Variant {
        name: "Incapacitated",
        payload: Payload::Unit,
    },
    Variant {
        name: "Silenced",
        payload: Payload::Unit,
    },
]);
static CONDITION_EFFECTS: Shape = Shape::List(&CONDITION_EFFECT);

/// `ConditionDefinition` (`conditions.ron`).
pub static CONDITION_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("effects", &CONDITION_EFFECTS),
    ("default_duration", &DURATION),
]);

static ON_HIT: Shape = Shape::Struct(&[
    ("condition_id", &CONDITION_ID),
    ("chance_percent", &PERCENT),
]);
static OPT_ON_HIT: Shape = Shape::Optional(&ON_HIT);
static ATTACK: Shape = Shape::Struct(&[
    ("name", &NAME),
    ("damage", &DICE),
    ("damage_type", &DAMAGE_TYPE),
    ("attack_bonus", &I32),
    ("ranged", &NO),
    ("reach_m", &REACH),
    ("range_m", &ZERO),
    ("action_cost", &ACTION_COST),
    ("aoe_shape", &OPT_AOE),
    ("on_hit", &OPT_ON_HIT),
    ("cooldown_rounds", &U8),
]);
static ATTACKS: Shape = Shape::List(&ATTACK);
static MONSTER_SPELL: Shape = Shape::Struct(&[("spell_id", &SPELL), ("cooldown_rounds", &U8)]);
static MONSTER_SPELLS: Shape = Shape::List(&MONSTER_SPELL);
static LOOT_ENTRY: Shape = Shape::Struct(&[("item_id", &ITEM), ("chance_percent", &PERCENT)]);
static LOOT_ENTRIES: Shape = Shape::List(&LOOT_ENTRY);
static RANGE_U32: Shape = Shape::Tuple(&[&U32, &U32]);
static LOOT: Shape = Shape::Struct(&[
    ("gold", &RANGE_U32),
    ("gems", &RANGE_U32),
    ("items", &LOOT_ENTRIES),
    ("experience", &U32),
]);
static MOVEMENT: Shape = Shape::Float(9.0);
static BODY_RADIUS: Shape = Shape::Float(0.4);
static BODY_HEIGHT: Shape = Shape::Float(1.8);
static PERCEPTION_RADIUS: Shape = Shape::Float(12.0);
static MONSTER_HP: Shape = Shape::Int {
    default: 10,
    min: 1,
    max: 65_535,
};
static MONSTER_AC: Shape = Shape::Int {
    default: 10,
    min: -2_147_483_648,
    max: 2_147_483_647,
};

/// `MonsterDefinition` (`monsters.ron`).
pub static MONSTER_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("model_id", &MODEL),
    ("level", &U8_ONE),
    ("max_hp", &MONSTER_HP),
    ("armor_class", &MONSTER_AC),
    ("stats", &STATS),
    ("resistances", &RESISTANCES),
    ("magic_resistance", &PERCENT),
    ("immune_conditions", &CONDITION_IDS),
    ("attacks", &ATTACKS),
    ("spells", &MONSTER_SPELLS),
    ("movement_m", &MOVEMENT),
    ("radius_m", &BODY_RADIUS),
    ("height_m", &BODY_HEIGHT),
    ("perception_radius_m", &PERCEPTION_RADIUS),
    ("perception_modifier", &I32),
    ("flee_below_percent", &PERCENT),
    ("regeneration", &U16),
    ("undead", &NO),
    ("loot", &LOOT),
    ("scripts", &BINDINGS),
]);
