// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shapes for procedural 3D model specifications and weighted scatter variants.
//!
//! Mirrors the serde layout of [`acrux_domain::procedural`] and
//! [`acrux_domain::areas::ScatterVariant`] so the editor forms can author every
//! variant, field, and attachment without hiding data.

use super::content::{ID, MODEL, NO, ONE, U64, YES, ZERO};
use super::{Payload, Shape, Variant};

macro_rules! floats {
    ($($name:ident = $value:expr;)*) => {$(
        static $name: Shape = Shape::Float($value);
    )*};
}

macro_rules! ints {
    ($($name:ident = $default:expr, $min:expr, $max:expr;)*) => {$(
        static $name: Shape = Shape::Int {
            default: $default,
            min: $min,
            max: $max,
        };
    )*};
}

floats! {
    F_0_045 = 0.045;
    F_0_08 = 0.08;
    F_0_10 = 0.10;
    F_0_12 = 0.12;
    F_0_13 = 0.13;
    F_0_16 = 0.16;
    F_0_17 = 0.17;
    F_0_18 = 0.18;
    F_0_20 = 0.20;
    F_0_22 = 0.22;
    F_0_24 = 0.24;
    F_0_25 = 0.25;
    F_0_26 = 0.26;
    F_0_27 = 0.27;
    F_0_28 = 0.28;
    F_0_30 = 0.30;
    F_0_32 = 0.32;
    F_0_34 = 0.34;
    F_0_35 = 0.35;
    F_0_36 = 0.36;
    F_0_38 = 0.38;
    F_0_40 = 0.40;
    F_0_42 = 0.42;
    F_0_45 = 0.45;
    F_0_48 = 0.48;
    F_0_60 = 0.60;
    F_0_64 = 0.64;
    F_0_65 = 0.65;
    F_0_70 = 0.70;
    F_0_72 = 0.72;
    F_0_75 = 0.75;
    F_0_78 = 0.78;
    F_0_80 = 0.80;
    F_0_85 = 0.85;
    F_0_86 = 0.86;
    F_0_88 = 0.88;
    F_0_90 = 0.90;
    F_0_95 = 0.95;
    F_1_10 = 1.10;
    F_1_20 = 1.20;
    F_1_25 = 1.25;
    F_1_35 = 1.35;
    F_1_40 = 1.40;
    F_1_50 = 1.50;
    F_1_80 = 1.80;
    F_2_50 = 2.50;
    F_3_00 = 3.00;
    F_3_20 = 3.20;
    F_3_60 = 3.60;
    F_4_00 = 4.00;
    F_7_50 = 7.50;
    F_18_0 = 18.0;
    F_34_0 = 34.0;
    F_42_0 = 42.0;
}

ints! {
    VARIANT_COUNT = 4, 1, 16;
    BRANCH_LEVELS = 3, 1, 4;
    STEM_COUNT = 5, 1, 12;
    STORIES = 1, 1, 6;
    WINDOW_ROWS = 1, 0, 6;
    WINDOW_COLS = 2, 0, 8;
    LEG_PAIRS = 2, 2, 4;
    SEGMENT_COUNT = 16, 12, 24;
    TENDRIL_COUNT = 4, 0, 8;
    HORN_COUNT = 2, 1, 4;
    RIDGE_COUNT = 4, 2, 12;
    BLADES_PER_CHUNK = 2400, 0, 20_000;
    BLADES_PER_PATCH = 15, 1, 64;
    LOD1_DISTANCE_CHUNKS = 2, 1, 8;
}

static ZERO_RGBA: Shape = Shape::Tuple(&[&ZERO, &ZERO, &ZERO, &ZERO]);
static AXIS_SCALE_ONE: Shape = Shape::Tuple(&[&ONE, &ONE, &ONE]);
static FOOTPRINT_M: Shape = Shape::Tuple(&[&F_4_00, &F_4_00]);

static WINDOW_EMISSIVE: Shape = Shape::Tuple(&[&F_0_95, &F_0_72, &F_0_34, &ONE]);

static BRANCHING_STYLE: Shape = Shape::Choice(&[
    "Spreading",
    "TieredConical",
    "Columnar",
    "Weeping",
    "BareSkeletal",
]);

static LEAF_CARD_PATTERN: Shape = Shape::Choice(&[
    "BroadCluster",
    "NeedleSpray",
    "SerratedSprig",
    "HangingCurtain",
    "PodCluster",
    "SculptedBlob",
    "None",
]);

static BUILDING_MASSING: Shape =
    Shape::Choice(&["Rectilinear", "LShape", "Tower", "Compound", "Colonnade"]);

static ROOF_STYLE: Shape = Shape::Choice(&[
    "Gabled",
    "Hipped",
    "FlatParapet",
    "Crenellated",
    "FalseFront",
    "Dome",
    "Open",
]);

static WALL_TRIM_STYLE: Shape = Shape::Choice(&[
    "None",
    "TimberFrame",
    "CornerQuoins",
    "RibbedPanels",
    "HorizontalSiding",
]);

static QUADRUPED_GAIT: Shape = Shape::Choice(&["Trot", "Gallop", "TripodInsect", "WaveArachnid"]);

static SERPENTINE_LOCOMOTION: Shape =
    Shape::Choice(&["LateralUndulation", "Sidewind", "CoiledHover"]);

static HEADGEAR_STYLE: Shape =
    Shape::Choice(&["Helmet", "Hood", "PointedHat", "WideBrim", "Crown", "Visor"]);

static MATERIAL_SLOT: Shape = Shape::Choice(&["Primary", "Secondary", "Trim"]);

static HUMANOID_TEMPLATE: Shape = Shape::Choice(&[
    "ProceduralLoft",
    "FemaleRegular",
    "FemaleThin",
    "FemaleBrute",
    "FemaleShort",
    "FemaleStout",
    "MaleRegular",
    "MaleThin",
    "MaleBrute",
    "MaleShort",
    "MaleStout",
]);

static TREE_SPEC: Shape = Shape::Struct(&[
    ("branching", &BRANCHING_STYLE),
    ("leaf_pattern", &LEAF_CARD_PATTERN),
    ("seed", &U64),
    ("variant_count", &VARIANT_COUNT),
    ("height_m", &F_7_50),
    ("trunk_radius_m", &F_0_38),
    ("crown_radius_m", &F_3_20),
    ("branch_start_ratio", &F_0_38),
    ("branch_angle_deg", &F_42_0),
    ("branch_levels", &BRANCH_LEVELS),
    ("trunk_twist", &F_0_20),
    ("root_flare", &F_0_45),
    ("phototropism", &F_0_22),
    ("gravity_droop", &F_0_18),
    ("foliage_density", &ONE),
    ("body_color", &super::content::RGBA),
    ("body_accent_color", &super::content::RGBA),
    ("foliage_color", &super::content::RGBA),
    ("foliage_tip_color", &super::content::RGBA),
    ("foliage_emissive", &ZERO_RGBA),
    ("body_roughness", &F_0_90),
    ("body_metallic", &ZERO),
]);

static SHRUB_SPEC: Shape = Shape::Struct(&[
    ("leaf_pattern", &LEAF_CARD_PATTERN),
    ("seed", &U64),
    ("variant_count", &VARIANT_COUNT),
    ("radius_m", &F_0_75),
    ("height_m", &F_0_85),
    ("stem_count", &STEM_COUNT),
    ("foliage_color", &super::content::RGBA),
    ("stem_color", &super::content::RGBA),
    ("emissive_color", &ZERO_RGBA),
]);

static BOULDER_SPEC: Shape = Shape::Struct(&[
    ("seed", &U64),
    ("variant_count", &VARIANT_COUNT),
    ("radius_m", &F_0_85),
    ("vertical_squash", &F_0_72),
    ("jaggedness", &F_0_22),
    ("facet_sharpness", &F_0_45),
    ("base_color", &super::content::RGBA),
    ("top_accent_color", &super::content::RGBA),
    ("top_accent_coverage", &F_0_35),
    ("roughness", &F_0_88),
    ("metallic", &ZERO),
    ("emissive_color", &ZERO_RGBA),
]);

static BUILDING_SPEC: Shape = Shape::Struct(&[
    ("massing", &BUILDING_MASSING),
    ("roof_style", &ROOF_STYLE),
    ("wall_trim", &WALL_TRIM_STYLE),
    ("seed", &U64),
    ("footprint_m", &FOOTPRINT_M),
    ("bay_width_m", &F_2_50),
    ("wall_height_m", &F_3_00),
    ("roof_height_m", &F_1_40),
    ("stories", &STORIES),
    ("foundation_height_m", &F_0_30),
    ("foundation_skirt_m", &F_1_20),
    ("ruin_factor", &ZERO),
    ("eave_overhang_m", &F_0_25),
    ("has_door", &YES),
    ("window_rows", &WINDOW_ROWS),
    ("window_cols", &WINDOW_COLS),
    ("has_chimney_or_vent", &NO),
    ("window_glow", &NO),
    ("wall_color", &super::content::RGBA),
    ("trim_color", &super::content::RGBA),
    ("roof_color", &super::content::RGBA),
    ("foundation_color", &super::content::RGBA),
    ("metal_color", &super::content::RGBA),
    ("window_emissive", &WINDOW_EMISSIVE),
    ("wall_roughness", &F_0_86),
    ("wall_metallic", &ZERO),
    ("roof_roughness", &F_0_80),
    ("roof_metallic", &ZERO),
]);

static ACTOR_MATERIAL: Shape = Shape::Struct(&[
    ("base_color", &super::content::RGBA),
    ("roughness", &F_0_78),
    ("metallic", &ZERO),
    ("emissive", &ZERO_RGBA),
]);

static BIPED_SPEC: Shape = Shape::Struct(&[
    ("template", &HUMANOID_TEMPLATE),
    ("template_path", &super::content::OPT_TEXT),
    ("height_m", &F_1_80),
    ("head_ratio", &F_0_13),
    ("torso_ratio", &F_0_32),
    ("leg_ratio", &F_0_48),
    ("shoulder_width_ratio", &F_0_25),
    ("hip_width_ratio", &F_0_17),
    ("arm_length_ratio", &F_0_42),
    ("build_bulk", &ONE),
    ("posture_hunch_deg", &ZERO),
    ("tail_length_ratio", &ZERO),
]);

static MULTI_LEGGED_SPEC: Shape = Shape::Struct(&[
    ("body_length_m", &F_1_35),
    ("shoulder_height_m", &F_0_85),
    ("body_radius_m", &F_0_26),
    ("leg_pairs", &LEG_PAIRS),
    ("neck_length_ratio", &F_0_28),
    ("head_scale", &ONE),
    ("tail_length_ratio", &F_0_45),
    ("gait", &QUADRUPED_GAIT),
]);

static SERPENTINE_SPEC: Shape = Shape::Struct(&[
    ("total_length_m", &F_3_60),
    ("body_radius_m", &F_0_22),
    ("taper_power", &F_1_10),
    ("segment_count", &SEGMENT_COUNT),
    ("head_scale", &F_1_25),
    ("locomotion", &SERPENTINE_LOCOMOTION),
]);

static AMORPHOUS_SPEC: Shape = Shape::Struct(&[
    ("core_radius_m", &F_0_65),
    ("vertical_squash", &F_0_80),
    ("noise_amplitude", &F_0_18),
    ("tendril_count", &TENDRIL_COUNT),
    ("has_eye_core", &YES),
    ("hover_height_m", &ZERO),
]);

static BODY_PLAN: Shape = Shape::Enum(&[
    Variant {
        name: "Biped",
        payload: Payload::Value(&BIPED_SPEC),
    },
    Variant {
        name: "MultiLegged",
        payload: Payload::Value(&MULTI_LEGGED_SPEC),
    },
    Variant {
        name: "Serpentine",
        payload: Payload::Value(&SERPENTINE_SPEC),
    },
    Variant {
        name: "Amorphous",
        payload: Payload::Value(&AMORPHOUS_SPEC),
    },
]);

static ACTOR_ATTACHMENT: Shape = Shape::Enum(&[
    Variant {
        name: "TorsoGarment",
        payload: Payload::Value(&Shape::Struct(&[
            ("length_ratio", &F_0_70),
            ("flare", &F_0_25),
            ("material", &MATERIAL_SLOT),
        ])),
    },
    Variant {
        name: "Pauldrons",
        payload: Payload::Value(&Shape::Struct(&[
            ("scale", &ONE),
            ("material", &MATERIAL_SLOT),
        ])),
    },
    Variant {
        name: "Cloak",
        payload: Payload::Value(&Shape::Struct(&[
            ("length_ratio", &F_0_85),
            ("width_ratio", &ONE),
            ("tatter", &ZERO),
            ("material", &MATERIAL_SLOT),
        ])),
    },
    Variant {
        name: "Headgear",
        payload: Payload::Value(&Shape::Struct(&[
            ("style", &HEADGEAR_STYLE),
            ("material", &MATERIAL_SLOT),
        ])),
    },
    Variant {
        name: "Horns",
        payload: Payload::Value(&Shape::Struct(&[
            ("count", &HORN_COUNT),
            ("length_m", &F_0_30),
            ("curve", &F_0_40),
            ("material", &MATERIAL_SLOT),
        ])),
    },
    Variant {
        name: "DorsalRidge",
        payload: Payload::Value(&Shape::Struct(&[
            ("count", &RIDGE_COUNT),
            ("height_m", &F_0_12),
            ("material", &MATERIAL_SLOT),
        ])),
    },
]);

static ACTOR_ATTACHMENTS: Shape = Shape::List(&ACTOR_ATTACHMENT);

static ACTOR_SPEC: Shape = Shape::Struct(&[
    ("body_plan", &BODY_PLAN),
    ("seed", &U64),
    ("variant_count", &VARIANT_COUNT),
    ("primary", &ACTOR_MATERIAL),
    ("secondary", &ACTOR_MATERIAL),
    ("trim", &ACTOR_MATERIAL),
    ("attachments", &ACTOR_ATTACHMENTS),
    ("ground_weathering", &F_0_25),
]);

static GEAR_TEMPLATE: Shape = Shape::Choice(&[
    "StraightSword",
    "GreatSword",
    "Dagger",
    "Halberd",
    "Staff",
    "ShortBow",
    "KiteShield",
    "RoundShield",
    "OpenHelm",
    "ClosedHelm",
    "DrapedHood",
    "LeatherHood",
    "PointedHat",
    "CrownCirclet",
    "MageRobe",
    "LeatherTunic",
    "FemaleLeatherTunic",
    "FemaleLeatherPants",
    "TravelingCloak",
    "DrapedCloak",
    "LeatherBoots",
    "ThighHighBoots",
    "PlatePauldrons",
    "LeatherGloves",
    "LeatherBelt",
]);

static GEAR_SPEC: Shape = Shape::Struct(&[
    ("template", &GEAR_TEMPLATE),
    ("template_path", &super::content::OPT_TEXT),
    ("seed", &U64),
    ("variant_count", &VARIANT_COUNT),
    ("scale", &ONE),
    ("axis_scale", &AXIS_SCALE_ONE),
    ("primary", &ACTOR_MATERIAL),
    ("secondary", &ACTOR_MATERIAL),
    ("trim", &ACTOR_MATERIAL),
]);

static PROCEDURAL_MODEL_SPEC: Shape = Shape::Enum(&[
    Variant {
        name: "Tree",
        payload: Payload::Value(&TREE_SPEC),
    },
    Variant {
        name: "Shrub",
        payload: Payload::Value(&SHRUB_SPEC),
    },
    Variant {
        name: "Boulder",
        payload: Payload::Value(&BOULDER_SPEC),
    },
    Variant {
        name: "Building",
        payload: Payload::Value(&BUILDING_SPEC),
    },
    Variant {
        name: "Actor",
        payload: Payload::Value(&ACTOR_SPEC),
    },
    Variant {
        name: "Gear",
        payload: Payload::Value(&GEAR_SPEC),
    },
]);

/// Optional [`acrux_domain::procedural::ProceduralModelSpec`] on `ModelAssetDef`.
pub static OPT_PROCEDURAL_MODEL_SPEC: Shape = Shape::Optional(&PROCEDURAL_MODEL_SPEC);

static SCATTER_VARIANT: Shape = Shape::Struct(&[("model_id", &MODEL), ("weight", &ONE)]);

/// List of weighted [`acrux_domain::areas::ScatterVariant`] entries on `ScatterRule`.
pub static SCATTER_VARIANTS: Shape = Shape::List(&SCATTER_VARIANT);

static GROUNDCOVER_SHAPE: Shape = Shape::Choice(&[
    "CurvedBlade",
    "BroadFrond",
    "SpikyTuft",
    "StalkBulb",
    "TallReed",
]);

static WIND_DIRECTION: Shape = Shape::Tuple(&[&F_0_80, &F_0_60]);
static GRASS_TINT_COLOR: Shape = Shape::Tuple(&[&F_0_27, &F_0_48, &F_0_18, &ONE]);
static GRASS_ROOT_COLOR: Shape = Shape::Tuple(&[&F_0_10, &F_0_20, &F_0_08, &ONE]);
static GRASS_TIP_COLOR: Shape = Shape::Tuple(&[&F_0_42, &F_0_64, &F_0_24, &ONE]);
static MOISTURE_RANGE: Shape = Shape::Tuple(&[&ZERO, &ONE]);
static GROUND_WEATHERING_COLOR: Shape = Shape::Tuple(&[&F_0_22, &F_0_36, &F_0_16, &ONE]);

/// [`acrux_domain::areas::WindConfig`] on `OutdoorGeneratorConfig`.
pub static WIND: Shape = Shape::Struct(&[
    ("enabled", &YES),
    ("direction", &WIND_DIRECTION),
    ("strength", &F_0_18),
    ("speed", &F_1_80),
    ("gust_strength", &F_0_35),
    ("gust_frequency", &F_0_24),
    ("turbulence", &F_0_30),
]);

/// [`acrux_domain::areas::GrassLayerConfig`] entry within [`GRASS`].
pub static GRASS_LAYER: Shape = Shape::Struct(&[
    ("id", &ID),
    ("shape", &GROUNDCOVER_SHAPE),
    ("blades_per_chunk", &BLADES_PER_CHUNK),
    ("blades_per_patch", &BLADES_PER_PATCH),
    ("patch_radius_m", &F_0_34),
    ("blade_height", &F_0_38),
    ("blade_width", &F_0_045),
    ("blade_arch", &F_0_30),
    ("tip_taper", &F_0_12),
    ("tint_color", &GRASS_TINT_COLOR),
    ("root_color", &GRASS_ROOT_COLOR),
    ("tip_color", &GRASS_TIP_COLOR),
    ("emissive_color", &ZERO_RGBA),
    ("ground_color_blend", &F_0_75),
    ("wind_stiffness", &ONE),
    ("min_elevation", &F_0_70),
    ("max_elevation", &F_18_0),
    ("max_slope_deg", &F_34_0),
    ("moisture_range", &MOISTURE_RANGE),
]);

static GRASS_LAYERS: Shape = Shape::List(&GRASS_LAYER);

/// [`acrux_domain::areas::GrassConfig`] on `OutdoorGeneratorConfig`.
pub static GRASS: Shape = Shape::Struct(&[("enabled", &YES), ("layers", &GRASS_LAYERS)]);

/// [`acrux_domain::areas::TreeConfig`] on `OutdoorGeneratorConfig`.
pub static TREES: Shape = Shape::Struct(&[
    ("enabled", &YES),
    ("trunk_sway_scale", &ONE),
    ("leaf_flutter_scale", &ONE),
    ("canopy_tint", &super::content::RGBA),
    ("sun_translucency", &F_0_35),
    ("crown_ao_strength", &F_0_65),
    ("lod1_distance_chunks", &LOD1_DISTANCE_CHUNKS),
    ("cast_shadows", &YES),
    ("alpha_cutoff", &F_0_45),
]);

/// [`acrux_domain::areas::BuildingConfig`] on `OutdoorGeneratorConfig`.
pub static BUILDINGS: Shape = Shape::Struct(&[
    ("enabled", &YES),
    ("wall_tint", &super::content::RGBA),
    ("roof_tint", &super::content::RGBA),
    ("weathering", &F_0_25),
    ("ground_weathering_color", &GROUND_WEATHERING_COLOR),
    ("ground_weathering_height_m", &F_0_85),
    ("snow_coverage", &ZERO),
    ("foundation_overgrowth", &ONE),
    ("window_glow_intensity", &F_1_50),
    ("lod1_distance_chunks", &LOD1_DISTANCE_CHUNKS),
    ("cast_shadows", &YES),
]);
