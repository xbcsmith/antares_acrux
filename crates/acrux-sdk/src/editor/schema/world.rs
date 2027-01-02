// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shapes for campaign metadata, configuration, audio, models, the party, the
//! stronghold, and areas.

use super::content::*;
use super::{Payload, Shape, UNSET_ID, Variant};

macro_rules! floats {
    ($($name:ident = $value:expr;)*) => {$(
        static $name: Shape = Shape::Float($value);
    )*};
}

macro_rules! texts {
    ($($name:ident = $value:expr;)*) => {$(
        static $name: Shape = Shape::Text($value);
    )*};
}

macro_rules! counts {
    ($($name:ident = $value:expr;)*) => {$(
        static $name: Shape = Shape::Int { default: $value, min: 0, max: 4_294_967_295 };
    )*};
}

floats! {
    F_0_1 = 0.1; F_0_4 = 0.4; F_0_5 = 0.5; F_0_8 = 0.8; F_1_5 = 1.5; F_2 = 2.0;
    F_3 = 3.0; F_4 = 4.0; F_5 = 5.0; F_6 = 6.0; F_8 = 8.0; F_10 = 10.0;
    F_12 = 12.0; F_14 = 14.0; F_32 = 32.0; F_35 = 35.0; F_45 = 45.0; F_60 = 60.0;
    F_90 = 90.0; F_110 = 110.0; F_450 = 450.0; F_800 = 800.0;
}

counts! {
    C_1 = 1; C_5 = 5; C_10 = 10; C_33 = 33; C_64 = 64;
}

texts! {
    VERSION = "0.1.0";
    WAV_PATH = "assets/audio/clip.wav";
}

/// `CampaignMetadata` (`campaign.ron`).
pub static METADATA: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("version", &VERSION),
    ("author", &TEXT),
    ("description", &MULTILINE),
    ("starting_area", &AREA),
    ("stronghold", &OPT_TEXT),
    ("key_map", &KEY_MAP),
    ("rules", &SYSTEM_RULES),
]);

static STAT_MAX: Shape = Shape::Int {
    default: 255,
    min: 0,
    max: 255,
};
static STAT_DEFAULT: Shape = Shape::Int {
    default: 10,
    min: 0,
    max: 255,
};
static MODIFIER_BASE: Shape = Shape::Int {
    default: 10,
    min: 0,
    max: 255,
};
static MODIFIER_DIVISOR: Shape = Shape::Int {
    default: 2,
    min: 0,
    max: 255,
};
static LEVEL_ONE: Shape = Shape::Int {
    default: 1,
    min: 1,
    max: 4_294_967_295,
};
static LEVEL_MAX: Shape = Shape::Int {
    default: 200,
    min: 1,
    max: 4_294_967_295,
};
static BASE_XP: Shape = Shape::Int {
    default: 1000,
    min: 0,
    max: 9_007_199_254_740_991,
};
static DAYS_IN_MONTH: Shape = Shape::Int {
    default: 30,
    min: 1,
    max: 4_294_967_295,
};
static MONTHS_IN_YEAR: Shape = Shape::Int {
    default: 12,
    min: 1,
    max: 4_294_967_295,
};
static START_YEAR: Shape = Shape::Int {
    default: 1,
    min: 0,
    max: 4_294_967_295,
};
static ROUND_SECONDS: Shape = Shape::Int {
    default: 6,
    min: 0,
    max: 4_294_967_295,
};
static TRAVEL_MINUTES: Shape = Shape::Int {
    default: 10,
    min: 0,
    max: 4_294_967_295,
};
static CALENDAR: Shape = Shape::Struct(&[
    ("days_per_month", &DAYS_IN_MONTH),
    ("months_per_year", &MONTHS_IN_YEAR),
    ("start_year", &START_YEAR),
    ("month_names", &TEXT_LIST),
]);
static TIME_RULES: Shape = Shape::Struct(&[
    ("minutes_per_second", &ONE),
    ("combat_seconds_per_round", &ROUND_SECONDS),
    ("travel_minutes", &TRAVEL_MINUTES),
    ("calendar", &CALENDAR),
]);
static LEVEL_UP_MODE: Shape = Shape::Choice(&["Auto", "NpcTrainer"]);
static HP_GAIN: Shape = Shape::Choice(&["Roll", "Average", "Max"]);
static STAT_RULES: Shape =
    Shape::Struct(&[("min", &U8), ("max", &STAT_MAX), ("default", &STAT_DEFAULT)]);
static MODIFIER_RULE: Shape =
    Shape::Struct(&[("base", &MODIFIER_BASE), ("divisor", &MODIFIER_DIVISOR)]);
static LEVEL_RULES: Shape = Shape::Struct(&[
    ("starting_level", &LEVEL_ONE),
    ("max_level", &LEVEL_MAX),
    ("mode", &LEVEL_UP_MODE),
    ("trainer_base_cost", &OPT_U32),
    ("base_xp", &BASE_XP),
    ("xp_multiplier", &Shape::Float(1.5)),
    ("hp_gain", &HP_GAIN),
    ("hp_uses_modifier", &YES),
]);
/// `SystemRules` (the `rules` section of `campaign.ron`).
static SYSTEM_RULES: Shape = Shape::Struct(&[
    ("time", &TIME_RULES),
    ("stats", &STAT_RULES),
    ("modifier", &MODIFIER_RULE),
    ("leveling", &LEVEL_RULES),
]);

static INPUT_KEY: Shape = Shape::Choice(&[
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "Tab",
    "Space",
    "Enter",
    "Escape",
    "Home",
    "ShiftLeft",
    "ControlLeft",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
]);
static MANEUVER_KEYS: Shape =
    Shape::Tuple(&[&INPUT_KEY, &INPUT_KEY, &INPUT_KEY, &INPUT_KEY, &INPUT_KEY]);
static MEMBER_KEYS: Shape = Shape::Tuple(&[
    &INPUT_KEY, &INPUT_KEY, &INPUT_KEY, &INPUT_KEY, &INPUT_KEY, &INPUT_KEY,
]);
static ISOMETRIC: Shape = Shape::Struct(&[
    ("pan_speed", &F_12),
    ("edge_pan_enabled", &YES),
    ("edge_pan_margin_px", &F_12),
    ("zoom_min_m", &F_6),
    ("zoom_max_m", &F_35),
    ("zoom_default_m", &F_14),
    ("zoom_step_m", &F_2),
    ("pitch_min_deg", &F_35),
    ("pitch_max_deg", &F_60),
    ("pitch_default_deg", &F_45),
    ("yaw_default_deg", &F_45),
    ("orbit_sensitivity", &F_0_4),
    ("cutaway_radius_m", &F_2),
    ("cutaway_alpha", &F_0_4),
]);
static THIRD_PERSON: Shape = Shape::Struct(&[
    ("follow_distance_m", &F_5),
    ("min_distance_m", &F_1_5),
    ("eye_height_m", &F_1_5),
    ("shoulder_offset_m", &F_0_4),
    ("mouse_sensitivity", &F_0_1),
    ("mouse_look_requires_button", &YES),
    ("pitch_min_deg", &ZERO),
    ("pitch_max_deg", &F_60),
    ("pitch_default_deg", &F_10),
    ("collision_radius_m", &F_0_4),
    ("follow_smoothing", &F_12),
]);
static CAMERA_MODE: Shape = Shape::Choice(&["ThirdPerson", "Isometric"]);
static CAMERA: Shape = Shape::Struct(&[
    ("default_mode", &CAMERA_MODE),
    ("transition_secs", &F_0_5),
    ("key_rotate_deg_per_sec", &F_90),
    ("isometric", &ISOMETRIC),
    ("third_person", &THIRD_PERSON),
]);
static KEY_MAP: Shape = Shape::Struct(&[
    ("move_forward", &INPUT_KEY),
    ("move_backward", &INPUT_KEY),
    ("move_left", &INPUT_KEY),
    ("move_right", &INPUT_KEY),
    ("rotate_left", &INPUT_KEY),
    ("rotate_right", &INPUT_KEY),
    ("walk_modifier", &INPUT_KEY),
    ("toggle_camera", &INPUT_KEY),
    ("cycle_lead", &INPUT_KEY),
    ("snap_to_lead", &INPUT_KEY),
    ("cancel", &INPUT_KEY),
    ("cycle_formation", &INPUT_KEY),
    ("toggle_group", &INPUT_KEY),
    ("toggle_hold", &INPUT_KEY),
    ("open_inventory", &INPUT_KEY),
    ("open_spellbook", &INPUT_KEY),
    ("open_journal", &INPUT_KEY),
    ("open_automap", &INPUT_KEY),
    ("rest", &INPUT_KEY),
    ("character_creation", &INPUT_KEY),
    ("level_up", &INPUT_KEY),
    ("stronghold", &INPUT_KEY),
    ("combat_dash", &INPUT_KEY),
    ("combat_disengage", &INPUT_KEY),
    ("combat_end_turn", &INPUT_KEY),
    ("combat_flee", &INPUT_KEY),
    ("quick_save", &INPUT_KEY),
    ("quick_load", &INPUT_KEY),
    ("maneuver_hotbar", &MANEUVER_KEYS),
    ("select_member", &MEMBER_KEYS),
]);
static CONTROLS: Shape = Shape::Struct(&[
    ("double_tap_secs", &F_0_4),
    ("interaction_radius_m", &F_2),
    ("walk_speed_mps", &F_2),
    ("run_speed_mps", &F_5),
]);
static AUDIO_CONFIG: Shape = Shape::Struct(&[
    ("master_volume", &F_0_8),
    ("music_volume", &F_0_8),
    ("ambient_volume", &F_0_8),
    ("sfx_volume", &F_0_8),
    ("ui_volume", &F_0_8),
]);
static AUTOMAP_OUTDOOR_RADIUS: Shape = Shape::Float(24.0);
static AUTOMAP_INDOOR_RADIUS: Shape = Shape::Float(14.0);
static AUTOMAP_CONFIG: Shape = Shape::Struct(&[
    ("fog_of_war_enabled", &YES),
    ("minimap_uses_fog_of_war", &YES),
    ("outdoor_reveal_radius_m", &AUTOMAP_OUTDOOR_RADIUS),
    ("indoor_reveal_radius_m", &AUTOMAP_INDOOR_RADIUS),
]);
static DISPLAY_UNIT: Shape = Shape::Choice(&["Meters", "Feet"]);
static STREAM_RADIUS: Shape = Shape::Int {
    default: 1,
    min: 1,
    max: 2,
};
static HOUR: Shape = Shape::Int {
    default: 10,
    min: 0,
    max: 23,
};

/// `GameConfig` (`config.ron`).
pub static CONFIG: Shape = Shape::Struct(&[
    ("display_unit", &DISPLAY_UNIT),
    ("terrain_stream_radius", &STREAM_RADIUS),
    ("enable_grass_instancing", &YES),
    ("initial_hour", &HOUR),
    ("camera", &CAMERA),
    ("controls", &CONTROLS),
    ("audio", &AUDIO_CONFIG),
    ("automap", &AUTOMAP_CONFIG),
    ("search_bodies", &NO),
]);

static AUDIO_BUS: Shape = Shape::Choice(&["Music", "Ambient", "Sfx", "Ui"]);
/// `AudioClipDef` (`audio.ron`).
pub static AUDIO_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("path", &WAV_PATH),
    ("bus", &AUDIO_BUS),
    ("volume", &F_0_8),
    ("looping", &NO),
]);

static COLLIDER: Shape = Shape::Enum(&[
    Variant {
        name: "None",
        payload: Payload::Unit,
    },
    Variant {
        name: "Capsule",
        payload: Payload::Value(&Shape::Struct(&[("radius", &F_0_4), ("height", &F_1_5)])),
    },
    Variant {
        name: "Cuboid",
        payload: Payload::Value(&Shape::Struct(&[("half_extents", &SCALE3)])),
    },
    Variant {
        name: "Cylinder",
        payload: Payload::Value(&Shape::Struct(&[("radius", &F_0_5), ("height", &F_2)])),
    },
    Variant {
        name: "Sphere",
        payload: Payload::Value(&Shape::Struct(&[("radius", &F_0_5)])),
    },
    Variant {
        name: "Trimesh",
        payload: Payload::Unit,
    },
]);
static TEXT_MAP: Shape = Shape::Map(&TEXT, &TEXT);
static SOCKETS: Shape = Shape::Struct(&[
    ("hand_r", &OPT_TEXT),
    ("hand_l", &OPT_TEXT),
    ("head", &OPT_TEXT),
    ("back", &OPT_TEXT),
    ("chest", &OPT_TEXT),
    ("extra", &TEXT_MAP),
]);
static CLIPS: Shape = Shape::Struct(&[
    ("idle", &OPT_TEXT),
    ("walk", &OPT_TEXT),
    ("run", &OPT_TEXT),
    ("interact", &OPT_TEXT),
    ("combat_idle", &OPT_TEXT),
    ("attack_melee", &OPT_TEXT),
    ("attack_ranged", &OPT_TEXT),
    ("cast", &OPT_TEXT),
    ("hit", &OPT_TEXT),
    ("die", &OPT_TEXT),
]);

/// `ModelAssetDef` (`models.ron`).
pub static MODEL_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("glb_path", &TEXT),
    ("ahmt_path", &TEXT),
    ("procedural", &super::procedural::OPT_PROCEDURAL_MODEL_SPEC),
    ("scene_index", &U32),
    ("scale", &ONE),
    ("axis_scale", &SCALE3),
    ("y_offset", &ZERO),
    ("yaw_offset_deg", &ZERO),
    ("collider", &COLLIDER),
    ("sockets", &SOCKETS),
    ("animations", &CLIPS),
]);

pub use super::story::ALIGNMENT;

/// Character sex options (`Sex`).
pub static SEX: Shape = Shape::Choice(&["Male", "Female", "Other"]);

/// Structured character profile metadata (`CharacterProfile`).
pub static CHARACTER_PROFILE: Shape = Shape::Struct(&[
    ("title", &TEXT),
    ("archetype", &TEXT),
    ("core_motivation", &TEXT),
    ("combat_style", &TEXT),
]);

/// External character lore document (`CharacterLore`).
pub static CHARACTER_LORE: Shape =
    Shape::Struct(&[("backstory", &MULTILINE), ("profile", &CHARACTER_PROFILE)]);

static EQUIPMENT_MODELS: Shape = Shape::Map(&TEXT, &MODEL);
static MEMBER_HP: Shape = Shape::Int {
    default: 20,
    min: 1,
    max: 4_294_967_295,
};
/// One character entry (`PartyMemberDef`) in `data/characters.ron`.
pub static MEMBER: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("sex", &SEX),
    ("alignment", &ALIGNMENT),
    ("model_id", &MODEL),
    ("max_hp", &MEMBER_HP),
    ("portrait_color", &RGB),
    ("portrait_path", &OPT_TEXT),
    ("description", &MULTILINE),
    ("lore_file", &OPT_TEXT),
    ("starting_gold", &U32),
    ("starting_gems", &U32),
    ("equipment", &EQUIPMENT_MODELS),
    ("stealth_modifier", &I32),
    ("class_id", &OPT_CLASS),
    ("race_id", &OPT_RACE),
    ("stats", &OPT_STATS),
    ("starting_items", &ITEMS),
    ("known_spells", &SPELLS),
    ("in_party", &NO),
]);
static MEMBERS: Shape = Shape::List(&MEMBER);

/// `CharactersFile` (`characters.ron`).
pub static PARTY: Shape = Shape::Struct(&[("characters", &MEMBERS)]);

static STAFF_ROLE: Shape = Shape::Choice(&[
    "Marshal",
    "Steward",
    "Spymaster",
    "Arcanist",
    "Chaplain",
    "Merchant",
]);
static PREREQUISITE: Shape = Shape::Enum(&[
    Variant {
        name: "Quest",
        payload: Payload::Value(&QUEST),
    },
    Variant {
        name: "Flag",
        payload: Payload::Value(&TEXT),
    },
    Variant {
        name: "Building",
        payload: Payload::Value(&Shape::Struct(&[("slot", &SLOT), ("tier", &U32_ONE)])),
    },
]);
static PREREQUISITES: Shape = Shape::List(&PREREQUISITE);
static RESOURCES: Shape = Shape::Map(&ID, &U32);
static BONUS: Shape = Shape::Struct(&[
    ("security", &I32),
    ("prestige", &I32),
    ("economy", &I32),
    ("research", &I32),
    ("daily_income", &U32),
    ("daily_resources", &RESOURCES),
    ("party_attack_bonus", &I32),
    ("party_armor_class_bonus", &I32),
]);
static TIER: Shape = Shape::Struct(&[
    ("name", &NAME),
    ("model_id", &MODEL),
    ("gold_cost", &U32),
    ("resource_cost", &RESOURCES),
    ("build_days", &U32_ONE),
    ("prerequisites", &PREREQUISITES),
    ("bonuses", &BONUS),
    ("upkeep_per_day", &U32),
]);
static TIERS: Shape = Shape::List(&TIER);
static BUILDING_SLOT: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
    ("pad_radius_m", &F_4),
    ("ruined_model_id", &MODEL),
    ("tiers", &TIERS),
]);
static BUILDING_SLOTS: Shape = Shape::List(&BUILDING_SLOT);
static SPECIALIST: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("role", &STAFF_ROLE),
    ("rating", &U32_ONE),
    ("hire_cost", &U32),
    ("upkeep_per_day", &U32),
    ("prerequisites", &PREREQUISITES),
]);
static SPECIALISTS: Shape = Shape::List(&SPECIALIST);
static REWARD: Shape = Shape::Struct(&[
    ("gold", &U32),
    ("resources", &RESOURCES),
    ("items", &ITEMS),
    ("prestige", &U32),
    ("flags", &TEXT_LIST),
]);
static MISSION: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("description", &MULTILINE),
    ("days", &U32_ONE),
    ("difficulty", &C_10),
    ("role", &STAFF_ROLE),
    ("gold_cost", &U32),
    ("rewards", &REWARD),
    ("failure_gold_loss", &U32),
    ("repeatable", &NO),
    ("prerequisites", &PREREQUISITES),
]);
static MISSIONS: Shape = Shape::List(&MISSION);
static RECIPE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("item_id", &ITEM),
    ("quantity", &U32_ONE),
    ("gold_cost", &U32),
    ("resource_cost", &RESOURCES),
    ("days", &U32_ONE),
    ("min_research", &I32),
    ("prerequisites", &PREREQUISITES),
]);
static RECIPES: Shape = Shape::List(&RECIPE);
static ATTACKER: Shape = Shape::Struct(&[
    ("monster_id", &MONSTER),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
]);
static ATTACKERS: Shape = Shape::List(&ATTACKER);
static OPT_U32: Shape = Shape::Optional(&U32);
static SIEGE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("strength", &C_10),
    ("first_day", &OPT_U32),
    ("interval_days", &OPT_U32),
    ("warning_days", &C_1),
    ("attackers", &ATTACKERS),
    ("rewards", &REWARD),
    ("defeat_gold_loss", &U32),
    ("prerequisites", &PREREQUISITES),
]);
static SIEGES: Shape = Shape::List(&SIEGE);
static BASE_STATS: Shape = Shape::Struct(&[
    ("security", &I32),
    ("prestige", &I32),
    ("economy", &I32),
    ("research", &I32),
]);
static ECONOMY: Shape = Shape::Struct(&[
    ("daily_stipend", &U32),
    ("gold_per_economy_point", &U32),
    ("weekly_rent", &U32),
    ("daily_resources", &RESOURCES),
    ("companion_upkeep_per_day", &U32),
]);

/// The fields of `stronghold.ron` that are not record lists.
pub static STRONGHOLD_SETTINGS: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("kind", &ID),
    ("hub_area", &AREA),
    ("starting_treasury", &U32),
    ("starting_resources", &RESOURCES),
    ("base_stats", &BASE_STATS),
    ("economy", &ECONOMY),
]);

/// `StrongholdDefinition` (`stronghold.ron`).
pub static STRONGHOLD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("kind", &ID),
    ("hub_area", &AREA),
    ("starting_treasury", &U32),
    ("starting_resources", &RESOURCES),
    ("base_stats", &BASE_STATS),
    ("economy", &ECONOMY),
    ("building_slots", &BUILDING_SLOTS),
    ("specialists", &SPECIALISTS),
    ("missions", &MISSIONS),
    ("recipes", &RECIPES),
    ("sieges", &SIEGES),
]);

static NOISE: Shape = Shape::Struct(&[
    ("octaves", &C_5),
    ("frequency", &Shape::Float(0.015)),
    ("lacunarity", &F_2),
    ("persistence", &F_0_5),
    ("amplitude", &F_14),
    ("base_elevation", &F_2),
    ("moisture_frequency", &Shape::Float(0.008)),
    ("temperature_frequency", &Shape::Float(0.006)),
    ("domain_warp_strength", &F_4),
    ("terrace_steps", &ZERO),
    ("cliff_slope_deg", &Shape::Float(36.0)),
]);
static SPLAT_LAYER: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("albedo_color", &RGBA),
    ("roughness", &F_0_8),
    ("uv_scale", &F_0_5),
    ("min_elevation", &Shape::Float(-100.0)),
    ("max_elevation", &F_110),
    ("max_slope_deg", &F_90),
    ("min_moisture", &ZERO),
    ("max_moisture", &ONE),
    ("albedo_texture", &OPT_TEXT),
    ("normal_texture", &OPT_TEXT),
]);
static SPLAT_LAYERS: Shape = Shape::List(&SPLAT_LAYER);
static SCALE_RANGE: Shape = Shape::Tuple(&[&F_0_8, &F_1_5]);
static SLOPE_RANGE: Shape = Shape::Tuple(&[&ZERO, &F_35]);
static ELEVATION_RANGE: Shape = Shape::Tuple(&[&ZERO, &F_32]);
static MOISTURE_RANGE: Shape = Shape::Tuple(&[&ZERO, &ONE]);
static SALT: Shape = Shape::Int {
    default: 0,
    min: 0,
    max: i64::MAX,
};
static SCATTER_RULE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("variants", &super::procedural::SCATTER_VARIANTS),
    ("min_spacing_m", &F_4),
    ("density", &ONE),
    ("scale_range", &SCALE_RANGE),
    ("slope_range_deg", &SLOPE_RANGE),
    ("elevation_range", &ELEVATION_RANGE),
    ("moisture_range", &MOISTURE_RANGE),
    ("align_to_normal", &Shape::Bool(false)),
    ("random_yaw", &YES),
    ("seed_salt", &SALT),
]);
static SCATTER_RULES: Shape = Shape::List(&SCATTER_RULE);

static BOUNDS: Shape = Shape::Tuple(&[&ZERO, &ZERO, &F_10, &F_10]);
static OPT_BOUNDS: Shape = Shape::Optional(&BOUNDS);
static CONTROL_POINTS: Shape = Shape::List(&VEC3);
/// `TerrainStamp`.
pub static STAMP: Shape = Shape::Enum(&[
    Variant {
        name: "FlattenCircle",
        payload: Payload::Value(&Shape::Struct(&[
            ("center", &VEC2),
            ("radius", &F_5),
            ("falloff", &F_3),
            ("target_elevation", &F_2),
        ])),
    },
    Variant {
        name: "FlattenRect",
        payload: Payload::Value(&Shape::Struct(&[
            ("center", &VEC2),
            ("half_extents", &Shape::Tuple(&[&F_5, &F_5])),
            ("yaw_deg", &ZERO),
            ("falloff", &F_3),
            ("target_elevation", &F_2),
        ])),
    },
    Variant {
        name: "RoadSpline",
        payload: Payload::Value(&Shape::Struct(&[
            ("control_points", &CONTROL_POINTS),
            ("width", &F_3),
            ("shoulder_width", &F_1_5),
            ("conform_terrain", &YES),
        ])),
    },
    Variant {
        name: "WaterLevel",
        payload: Payload::Value(&Shape::Struct(&[
            ("elevation", &ZERO),
            ("bounds", &OPT_BOUNDS),
        ])),
    },
]);
static STAMPS: Shape = Shape::List(&STAMP);
static SKY: Shape = Shape::Struct(&[
    ("day_sky_color", &RGBA),
    ("dusk_dawn_sky_color", &RGBA),
    ("night_sky_color", &RGBA),
    ("sun_count", &C_1),
    ("star_density", &F_0_5),
    ("cloud_coverage", &F_0_4),
]);
static OUTDOOR: Shape = Shape::Struct(&[
    ("seed", &U64),
    ("chunk_size_m", &F_32),
    ("vertex_resolution", &C_33),
    ("stream_radius_chunks", &C_1),
    ("noise", &NOISE),
    ("biome_splat_layers", &SPLAT_LAYERS),
    ("scatter_tables", &SCATTER_RULES),
    ("stamps", &STAMPS),
    ("wind", &super::procedural::WIND),
    ("grass", &super::procedural::GRASS),
    ("trees", &super::procedural::TREES),
    ("buildings", &super::procedural::BUILDINGS),
    ("sky", &SKY),
]);

static OPEN_SOCKET: Shape = Shape::Text("open");
static PIECE_SOCKETS: Shape = Shape::Struct(&[
    ("x_pos", &OPEN_SOCKET),
    ("x_neg", &OPEN_SOCKET),
    ("z_pos", &OPEN_SOCKET),
    ("z_neg", &OPEN_SOCKET),
    ("y_pos", &OPEN_SOCKET),
    ("y_neg", &OPEN_SOCKET),
]);
static KIT_PIECE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("model_id", &MODEL),
    ("sockets", &PIECE_SOCKETS),
    ("weight", &ONE),
    ("allow_rotations", &YES),
]);
static KIT: Shape = Shape::List(&KIT_PIECE);
static GRID_POS: Shape = Shape::Tuple(&[&U32, &U32, &U32]);
static ROTATION: Shape = Shape::Int {
    default: 0,
    min: 0,
    max: 3,
};
static PINNED_CELL: Shape = Shape::Struct(&[
    ("grid_pos", &GRID_POS),
    ("piece_id", &ID),
    ("rotation_steps", &ROTATION),
]);
static PINNED_CELLS: Shape = Shape::List(&PINNED_CELL);
static PINNED_ROOM: Shape = Shape::Struct(&[("name", &NAME), ("cells", &PINNED_CELLS)]);
static PINNED_ROOMS: Shape = Shape::List(&PINNED_ROOM);
static GRID_BOUNDS: Shape = Shape::Tuple(&[&C_5, &C_1, &C_5]);
static SOCKET_PAIR: Shape = Shape::Tuple(&[&TEXT, &TEXT]);
static SOCKET_PAIRS: Shape = Shape::List(&SOCKET_PAIR);
static DUNGEON: Shape = Shape::Struct(&[
    ("seed", &U64),
    ("tile_size_m", &F_4),
    ("level_height_m", &F_4),
    ("grid_bounds", &GRID_BOUNDS),
    ("max_retries", &C_64),
    ("kit_registry", &KIT),
    ("socket_connections", &SOCKET_PAIRS),
    ("pinned_rooms", &PINNED_ROOMS),
]);
static GENERATOR: Shape = Shape::Enum(&[
    Variant {
        name: "Outdoor",
        payload: Payload::Value(&OUTDOOR),
    },
    Variant {
        name: "DungeonWfc",
        payload: Payload::Value(&DUNGEON),
    },
]);

static STRUCTURE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("model_id", &MODEL),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
    ("scale", &SCALE3),
    ("snap_to_terrain", &YES),
]);
static STRUCTURES: Shape = Shape::List(&STRUCTURE);
static LIGHT_KIND: Shape = Shape::Enum(&[
    Variant {
        name: "Point",
        payload: Payload::Value(&Shape::Struct(&[("intensity", &F_800), ("range", &F_8)])),
    },
    Variant {
        name: "Directional",
        payload: Payload::Value(&Shape::Struct(&[
            ("illuminance", &F_800),
            ("direction", &VEC3),
        ])),
    },
]);
static LIGHT: Shape = Shape::Struct(&[
    ("id", &ID),
    ("position", &VEC3),
    ("color", &RGB),
    ("kind", &LIGHT_KIND),
    ("shadows_enabled", &NO),
]);
static LIGHTS: Shape = Shape::List(&LIGHT);
static TRIGGER_SHAPE: Shape = Shape::Enum(&[
    Variant {
        name: "Sphere",
        payload: Payload::Value(&Shape::Struct(&[("radius", &F_3)])),
    },
    Variant {
        name: "Box",
        payload: Payload::Value(&Shape::Struct(&[("half_extents", &SCALE3)])),
    },
]);
static TRIGGER_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("position", &VEC3),
    ("shape", &TRIGGER_SHAPE),
    ("scripts", &BINDINGS),
]);
static TRIGGER_LIST: Shape = Shape::List(&TRIGGER_RECORD);
static WAYPOINT_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
    ("tags", &TEXT_LIST),
]);
static WAYPOINT_LIST: Shape = Shape::List(&WAYPOINT_RECORD);

static ANIMATION: Shape = Shape::Choice(&[
    "Idle",
    "Walk",
    "Run",
    "Interact",
    "CombatIdle",
    "AttackMelee",
    "AttackRanged",
    "Cast",
    "Hit",
    "Die",
]);
static TIME: Shape = Shape::Choice(&["Night", "Dawn", "Morning", "Afternoon", "Dusk", "Evening"]);
static ROUTE_MODE: Shape = Shape::Choice(&["Loop", "PingPong", "Once"]);
static OPT_VEC3: Shape = Shape::Optional(&VEC3);
static SCHEDULE_ENTRY: Shape = Shape::Struct(&[
    ("time", &TIME),
    ("waypoint_id", &WAYPOINT),
    ("animation", &ANIMATION),
]);
static SCHEDULE: Shape = Shape::List(&SCHEDULE_ENTRY);
static BEHAVIOR: Shape = Shape::Enum(&[
    Variant {
        name: "Idle",
        payload: Payload::Unit,
    },
    Variant {
        name: "Wander",
        payload: Payload::Value(&Shape::Struct(&[
            ("home_pos", &OPT_VEC3),
            ("radius_m", &F_6),
            ("pause_seconds", &F_2),
        ])),
    },
    Variant {
        name: "Patrol",
        payload: Payload::Value(&Shape::Struct(&[
            ("waypoint_ids", &WAYPOINTS),
            ("route_mode", &ROUTE_MODE),
            ("pause_seconds", &F_2),
        ])),
    },
    Variant {
        name: "Schedule",
        payload: Payload::Value(&Shape::Struct(&[("entries", &SCHEDULE)])),
    },
]);
static PERCEPTION: Shape = Shape::Struct(&[
    ("sight_range_m", &F_12),
    ("sight_fov_deg", &F_110),
    ("hearing_range_m", &F_6),
    ("perception_modifier", &I32),
]);
static OPT_PERCEPTION: Shape = Shape::Optional(&PERCEPTION);
static AI_PROFILE: Shape =
    Shape::Struct(&[("behavior", &BEHAVIOR), ("perception", &OPT_PERCEPTION)]);
static ACTOR_KIND: Shape = Shape::Choice(&["Npc", "Monster"]);
static ACTOR: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("kind", &ACTOR_KIND),
    ("model_id", &MODEL),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
    ("snap_to_terrain", &YES),
    ("initial_animation", &ANIMATION),
    ("equipment", &EQUIPMENT_MODELS),
    ("ai_profile", &AI_PROFILE),
    ("waypoints", &WAYPOINTS),
    ("triggers", &TRIGGERS),
    // A monster or NPC id, chosen by `kind`.
    ("definition_id", &Shape::Optional(&Shape::Text(UNSET_ID))),
]);
static ACTORS: Shape = Shape::List(&ACTOR);
static PROP_KIND: Shape = Shape::Choice(&["Door", "Container", "GroundItem"]);
static OPT_RADIUS: Shape = Shape::Optional(&F_2);
static INTERACTABLE: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("kind", &PROP_KIND),
    ("model_id", &MODEL),
    ("position", &VEC3),
    ("yaw_deg", &ZERO),
    ("snap_to_terrain", &YES),
    ("interaction_radius_m", &OPT_RADIUS),
    ("locked", &NO),
    ("starts_open", &NO),
    ("contents", &ITEMS),
    ("scripts", &BINDINGS),
]);
static INTERACTABLES: Shape = Shape::List(&INTERACTABLE);

/// `AreaDefinition` (`data/areas/*.ron`).
pub static AREA_RECORD: Shape = Shape::Struct(&[
    ("id", &ID),
    ("name", &NAME),
    ("is_outdoor", &YES),
    ("ambient_light_lux", &F_450),
    ("generator", &GENERATOR),
    ("placed_structures", &STRUCTURES),
    ("lights", &LIGHTS),
    ("triggers", &TRIGGER_LIST),
    ("waypoints", &WAYPOINT_LIST),
    ("actors", &ACTORS),
    ("interactables", &INTERACTABLES),
    ("music", &OPT_AUDIO),
    ("ambience", &OPT_AUDIO),
    ("scripts", &BINDINGS),
]);
