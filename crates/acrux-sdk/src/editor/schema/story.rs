// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shapes for quests, dialogues, NPCs, merchant stock, companions, and banter.

use super::content::*;
use super::{Payload, Shape, Variant};

static RADIUS: Shape = Shape::Float(3.0);
static REVEAL_RADIUS: Shape = Shape::Float(12.0);
static FLOOR_LEVEL: Shape = Shape::Int {
    default: 0,
    min: -10,
    max: 10,
};
static JOURNAL_CATEGORY: Shape =
    Shape::Choice(&["Quest", "Exploration", "People", "Lore", "PlayerNote"]);
static TRUE_VALUE: Shape = Shape::Bool(true);
static FLAG: Shape = Shape::Struct(&[("flag", &TEXT), ("value", &TRUE_VALUE)]);

static OBJECTIVE: Shape = Shape::Enum(&[
    Variant {
        name: "KillMonsters",
        payload: Payload::Value(&Shape::Struct(&[
            ("monster_id", &MONSTER),
            ("quantity", &U32_ONE),
        ])),
    },
    Variant {
        name: "CollectItems",
        payload: Payload::Value(&Shape::Struct(&[
            ("item_id", &ITEM),
            ("quantity", &U32_ONE),
        ])),
    },
    Variant {
        name: "ReachLocation",
        payload: Payload::Value(&Shape::Struct(&[
            ("area_id", &AREA),
            ("position", &VEC3),
            ("radius_m", &RADIUS),
        ])),
    },
    Variant {
        name: "TalkToNpc",
        payload: Payload::Value(&Shape::Struct(&[("npc_id", &NPC)])),
    },
    Variant {
        name: "DeliverItem",
        payload: Payload::Value(&Shape::Struct(&[
            ("item_id", &ITEM),
            ("npc_id", &NPC),
            ("quantity", &U32_ONE),
        ])),
    },
    Variant {
        name: "EscortNpc",
        payload: Payload::Value(&Shape::Struct(&[
            ("npc_id", &NPC),
            ("area_id", &AREA),
            ("position", &VEC3),
            ("radius_m", &RADIUS),
        ])),
    },
    Variant {
        name: "CustomFlag",
        payload: Payload::Value(&FLAG),
    },
]);
static OBJECTIVES: Shape = Shape::List(&OBJECTIVE);

static REWARD: Shape = Shape::Enum(&[
    Variant {
        name: "Experience",
        payload: Payload::Value(&U32),
    },
    Variant {
        name: "Gold",
        payload: Payload::Value(&U32),
    },
    Variant {
        name: "Item",
        payload: Payload::Value(&Shape::Struct(&[
            ("item_id", &ITEM),
            ("quantity", &U32_ONE),
        ])),
    },
    Variant {
        name: "UnlockQuest",
        payload: Payload::Value(&QUEST),
    },
    Variant {
        name: "SetFlag",
        payload: Payload::Value(&FLAG),
    },
    Variant {
        name: "Reputation",
        payload: Payload::Value(&Shape::Struct(&[("faction", &ID), ("change", &I16)])),
    },
    Variant {
        name: "LearnSpell",
        payload: Payload::Value(&SPELL),
    },
]);
static REWARDS: Shape = Shape::List(&REWARD);
static STAGE: Shape = Shape::Struct(&[
    ("name", &NAME),
    ("description", &MULTILINE),
    ("objectives", &OBJECTIVES),
    ("require_all", &YES),
]);
static STAGES: Shape = Shape::List(&STAGE);
static OPT_U32: Shape = Shape::Optional(&U32);

/// `Quest` (`quests.ron`).
pub static QUEST_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("stages", &STAGES),
    ("rewards", &REWARDS),
    ("min_level", &U32),
    ("max_level", &OPT_U32),
    ("required_quests", &QUESTS),
    ("repeatable", &NO),
    ("main_quest", &NO),
]);

pub static ALIGNMENT: Shape = Shape::Choice(&["Good", "Neutral", "Evil"]);
pub(crate) static SCOPE: Shape = Shape::Choice(&[
    "ActiveLeader",
    "BestInParty",
    "AnyPartyMember",
    "AllPartyMembers",
]);
static SCRIPT_CALL: Shape = Shape::Struct(&[("script_id", &SCRIPT), ("function", &TEXT)]);

pub(crate) static CONDITIONS: Shape = Shape::List(&CONDITION);
static CONDITION: Shape = Shape::Enum(&[
    Variant {
        name: "HasQuest",
        payload: Payload::Value(&QUEST),
    },
    Variant {
        name: "CompletedQuest",
        payload: Payload::Value(&QUEST),
    },
    Variant {
        name: "QuestStage",
        payload: Payload::Value(&Shape::Struct(&[("quest_id", &QUEST), ("stage", &U32)])),
    },
    Variant {
        name: "HasItem",
        payload: Payload::Value(&Shape::Struct(&[
            ("item_id", &ITEM),
            ("quantity", &U32_ONE),
        ])),
    },
    Variant {
        name: "HasGold",
        payload: Payload::Value(&U64),
    },
    Variant {
        name: "Class",
        payload: Payload::Value(&CLASS),
    },
    Variant {
        name: "Race",
        payload: Payload::Value(&RACE),
    },
    Variant {
        name: "Alignment",
        payload: Payload::Value(&ALIGNMENT),
    },
    Variant {
        name: "StatAtLeast",
        payload: Payload::Value(&Shape::Struct(&[("attribute", &ATTRIBUTE), ("value", &U8)])),
    },
    Variant {
        name: "CompanionApproval",
        payload: Payload::Value(&Shape::Struct(&[
            ("companion_id", &COMPANION),
            ("at_least", &I16),
        ])),
    },
    Variant {
        name: "MinLevel",
        payload: Payload::Value(&U32_ONE),
    },
    Variant {
        name: "Flag",
        payload: Payload::Value(&FLAG),
    },
    Variant {
        name: "Reputation",
        payload: Payload::Value(&Shape::Struct(&[("faction", &ID), ("at_least", &I16)])),
    },
    Variant {
        name: "SkillCheck",
        payload: Payload::Value(&Shape::Struct(&[
            ("skill_id", &SKILL),
            ("minimum_rank", &U8),
            ("scope", &SCOPE),
        ])),
    },
    Variant {
        name: "Script",
        payload: Payload::Value(&SCRIPT_CALL),
    },
    Variant {
        name: "All",
        payload: Payload::Value(&CONDITIONS),
    },
    Variant {
        name: "Any",
        payload: Payload::Value(&CONDITIONS),
    },
    Variant {
        name: "Not",
        payload: Payload::Value(&CONDITION),
    },
]);

static QUANTIFIED_ITEM: Shape = Shape::Struct(&[("item_id", &ITEM), ("quantity", &U32_ONE)]);
static ACTION: Shape = Shape::Enum(&[
    Variant {
        name: "StartQuest",
        payload: Payload::Value(&QUEST),
    },
    Variant {
        name: "CompleteQuestStage",
        payload: Payload::Value(&Shape::Struct(&[("quest_id", &QUEST), ("stage", &U32)])),
    },
    Variant {
        name: "GiveItem",
        payload: Payload::Value(&QUANTIFIED_ITEM),
    },
    Variant {
        name: "TakeItem",
        payload: Payload::Value(&QUANTIFIED_ITEM),
    },
    Variant {
        name: "GiveGold",
        payload: Payload::Value(&U64),
    },
    Variant {
        name: "TakeGold",
        payload: Payload::Value(&U64),
    },
    Variant {
        name: "SetFlag",
        payload: Payload::Value(&FLAG),
    },
    Variant {
        name: "ChangeReputation",
        payload: Payload::Value(&Shape::Struct(&[("faction", &ID), ("change", &I16)])),
    },
    Variant {
        name: "ModifyApproval",
        payload: Payload::Value(&Shape::Struct(&[
            ("companion_id", &COMPANION),
            ("delta", &I16),
        ])),
    },
    Variant {
        name: "GrantExperience",
        payload: Payload::Value(&U32),
    },
    Variant {
        name: "LearnSpell",
        payload: Payload::Value(&SPELL),
    },
    Variant {
        name: "RecruitToParty",
        payload: Payload::Value(&ID),
    },
    Variant {
        name: "RecruitToInn",
        payload: Payload::Value(&Shape::Struct(&[
            ("character_id", &ID),
            ("innkeeper_id", &NPC),
        ])),
    },
    Variant {
        name: "OpenInn",
        payload: Payload::Value(&NPC),
    },
    Variant {
        name: "OpenMerchant",
        payload: Payload::Value(&NPC),
    },
    Variant {
        name: "OpenTemple",
        payload: Payload::Value(&NPC),
    },
    Variant {
        name: "OpenTraining",
        payload: Payload::Value(&NPC),
    },
    Variant {
        name: "OpenSkillTraining",
        payload: Payload::Value(&NPC),
    },
    Variant {
        name: "AddJournalEntry",
        payload: Payload::Value(&Shape::Struct(&[
            ("id", &TEXT),
            ("category", &JOURNAL_CATEGORY),
            ("title", &TEXT),
            ("body", &MULTILINE),
        ])),
    },
    Variant {
        name: "RevealAreaMap",
        payload: Payload::Value(&Shape::Struct(&[
            ("area_id", &AREA),
            ("center", &VEC2),
            ("floor_level", &FLOOR_LEVEL),
            ("radius_m", &REVEAL_RADIUS),
        ])),
    },
    Variant {
        name: "TriggerEvent",
        payload: Payload::Value(&TEXT),
    },
    Variant {
        name: "Script",
        payload: Payload::Value(&SCRIPT_CALL),
    },
]);
pub(crate) static ACTIONS: Shape = Shape::List(&ACTION);

static NODE_ID: Shape = Shape::Int {
    default: 1,
    min: 0,
    max: 65_535,
};
static OPT_NODE: Shape = Shape::Optional(&NODE_ID);
pub(crate) static DC: Shape = Shape::Int {
    default: 12,
    min: -100,
    max: 100,
};
pub(crate) static CHECK_KIND: Shape = Shape::Enum(&[
    Variant {
        name: "Skill",
        payload: Payload::Value(&Shape::Struct(&[("skill_id", &SKILL)])),
    },
    Variant {
        name: "Stat",
        payload: Payload::Value(&Shape::Struct(&[("attribute", &ATTRIBUTE)])),
    },
]);
pub(crate) static CHECK: Shape = Shape::Struct(&[
    ("kind", &CHECK_KIND),
    ("dc", &DC),
    ("scope", &SCOPE),
    ("on_success", &OPT_NODE),
    ("on_failure", &OPT_NODE),
    ("success_actions", &ACTIONS),
    ("failure_actions", &ACTIONS),
]);
static OPT_CHECK: Shape = Shape::Optional(&CHECK);
pub(crate) static CHOICE: Shape = Shape::Struct(&[
    ("text", &NAME),
    ("target", &OPT_NODE),
    ("conditions", &CONDITIONS),
    ("actions", &ACTIONS),
    ("check", &OPT_CHECK),
]);
static CHOICES: Shape = Shape::List(&CHOICE);
static NODE: Shape = Shape::Struct(&[
    ("text", &MULTILINE),
    ("speaker", &OPT_TEXT),
    ("conditions", &CONDITIONS),
    ("actions", &ACTIONS),
    ("choices", &CHOICES),
]);
static NODES: Shape = Shape::Map(&NODE_ID, &NODE);

/// `DialogueTree` (`dialogues.ron`).
pub static DIALOGUE_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("speaker", &NAME),
    ("root", &NODE_ID),
    ("nodes", &NODES),
]);

static SERVICE_EFFECT: Shape = Shape::Enum(&[
    Variant {
        name: "RestoreHp",
        payload: Payload::Unit,
    },
    Variant {
        name: "RestoreSp",
        payload: Payload::Unit,
    },
    Variant {
        name: "FullRestore",
        payload: Payload::Unit,
    },
    Variant {
        name: "CureCondition",
        payload: Payload::Value(&CONDITION_ID),
    },
    Variant {
        name: "CureAllConditions",
        payload: Payload::Unit,
    },
    Variant {
        name: "Resurrect",
        payload: Payload::Unit,
    },
    Variant {
        name: "RemoveCurse",
        payload: Payload::Unit,
    },
    Variant {
        name: "Rest",
        payload: Payload::Unit,
    },
]);
static SERVICE: Shape = Shape::Struct(&[
    ("service_id", &ID),
    ("cost", &U32),
    ("effect", &SERVICE_EFFECT),
    ("description", &TEXT),
]);
static SERVICES: Shape = Shape::List(&SERVICE);
static SERVICE_CATALOG: Shape = Shape::Struct(&[("services", &SERVICES)]);
static ECONOMY: Shape = Shape::Struct(&[("buy_rate", &ONE), ("sell_rate", &ONE)]);
static FEATURES: Shape = Shape::Struct(&[
    ("is_merchant", &NO),
    ("is_innkeeper", &NO),
    ("is_priest", &NO),
    ("is_trainer", &NO),
    ("trainable_skill_ids", &SKILLS),
]);
static OPT_FACTION: Shape = Shape::Optional(&ID);
static COMBAT_EVENT_TYPE: Shape = Shape::Choice(&["Normal", "Boss", "Ambush", "Scripted"]);
static MONSTERS: Shape = Shape::List(&MONSTER);
static NPC_COMBAT_SWITCH: Shape = Shape::Struct(&[
    ("trigger_flag", &TEXT),
    ("monster_id", &MONSTER),
    ("support_monsters", &MONSTERS),
    ("defeat_flag", &OPT_TEXT),
    ("combat_type", &COMBAT_EVENT_TYPE),
]);
static OPT_NPC_COMBAT_SWITCH: Shape = Shape::Optional(&NPC_COMBAT_SWITCH);

/// `NpcDefinition` (`npcs.ron`).
pub static NPC_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("model_id", &OPT_MODEL),
    ("dialogue_id", &OPT_DIALOGUE),
    ("quest_ids", &QUESTS),
    ("faction", &OPT_FACTION),
    ("features", &FEATURES),
    ("stock_template", &OPT_STOCK),
    ("service_catalog", &SERVICE_CATALOG),
    ("economy", &ECONOMY),
    ("training_fee_base", &U32),
    ("scripts", &BINDINGS),
    ("combat_switch", &OPT_NPC_COMBAT_SWITCH),
    ("suppress_flag", &OPT_TEXT),
]);

static OPT_PRICE: Shape = Shape::Optional(&U32);
static STOCK_ENTRY: Shape = Shape::Struct(&[
    ("item_id", &ITEM),
    ("quantity", &U8_ONE),
    ("override_price", &OPT_PRICE),
]);
static STOCK_ENTRIES: Shape = Shape::List(&STOCK_ENTRY);

/// `MerchantStockTemplate` (`npc_stock_templates.ron`).
pub static STOCK_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("entries", &STOCK_ENTRIES),
    ("magic_item_pool", &ITEMS),
    ("magic_slot_count", &U8),
    ("magic_refresh_days", &U32),
]);

static TIER: Shape = Shape::Choice(&["Hostile", "Cold", "Neutral", "Warm", "Devoted"]);
static COLD: Shape = Shape::Int {
    default: -50,
    min: -100,
    max: 100,
};
static NEUTRAL: Shape = Shape::Int {
    default: -10,
    min: -100,
    max: 100,
};
static WARM: Shape = Shape::Int {
    default: 25,
    min: -100,
    max: 100,
};
static DEVOTED: Shape = Shape::Int {
    default: 70,
    min: -100,
    max: 100,
};
static THRESHOLDS: Shape = Shape::Struct(&[
    ("cold", &COLD),
    ("neutral", &NEUTRAL),
    ("warm", &WARM),
    ("devoted", &DEVOTED),
]);
static OPT_THRESHOLDS: Shape = Shape::Optional(&THRESHOLDS);
static APPROVAL: Shape = Shape::Int {
    default: 0,
    min: -100,
    max: 100,
};
static HOOK: Shape = Shape::Struct(&[("quest_id", &QUEST), ("min_tier", &TIER)]);
static HOOKS: Shape = Shape::List(&HOOK);
static LINE: Shape = Shape::Struct(&[("speaker", &CHARACTER), ("text", &NAME)]);
static LINES: Shape = Shape::List(&LINE);
static SCENE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("min_tier", &TIER),
    ("dialogue_id", &OPT_DIALOGUE),
    ("lines", &LINES),
    ("once", &NO),
]);
static SCENES: Shape = Shape::List(&SCENE);

/// `CompanionDefinition` (`companions.ron`).
pub static COMPANION_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("character_id", &CHARACTER),
    ("starting_approval", &APPROVAL),
    ("tier_thresholds", &OPT_THRESHOLDS),
    ("personal_quests", &HOOKS),
    ("camp_scenes", &SCENES),
    ("likes", &TEXT_LIST),
    ("dislikes", &TEXT_LIST),
]);

static TIME_OF_DAY: Shape =
    Shape::Choice(&["Night", "Dawn", "Morning", "Afternoon", "Dusk", "Evening"]);
static OPT_TIME_OF_DAY: Shape = Shape::Optional(&TIME_OF_DAY);
static COMPANION_TIER: Shape = Shape::Tuple(&[&COMPANION, &TIER]);
static OPT_COMPANION_TIER: Shape = Shape::Optional(&COMPANION_TIER);
static BANTER_TRIGGER: Shape = Shape::Struct(&[
    ("areas", &AREAS),
    ("time_of_day", &OPT_TIME_OF_DAY),
    ("requires_members", &CHARACTERS),
    ("excludes_members", &CHARACTERS),
    ("min_tier", &OPT_COMPANION_TIER),
    ("requires_flag", &OPT_TEXT),
]);

/// `BanterDefinition` (`banter.ron`).
pub static BANTER_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("lines", &LINES),
    ("trigger", &BANTER_TRIGGER),
    ("cooldown_minutes", &U32),
    ("once", &NO),
    ("priority", &I32),
]);
