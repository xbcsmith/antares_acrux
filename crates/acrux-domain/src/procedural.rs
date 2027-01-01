// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Genre-agnostic procedural 3D object specifications stored in `models.ron`.
//!
//! Defines structural categories ([`ProceduralModelSpec`]) with setting-neutral
//! geometric, anatomical, and PBR material traits for trees, shrubs, boulders,
//! buildings, and articulated actors (characters, NPCs, and monsters).
//!
//! # Examples
//!
//! ```
//! use acrux_domain::models::ColliderSpec;
//! use acrux_domain::procedural::{ProceduralModelSpec, ProceduralTreeSpec};
//!
//! let spec = ProceduralModelSpec::Tree(ProceduralTreeSpec::default());
//! assert!(spec.validate().is_ok());
//! assert!(matches!(spec.recommended_collider(), ColliderSpec::Cylinder { .. }));
//! ```

use crate::models::{ColliderSpec, ModelSockets};
use serde::{Deserialize, Serialize};

/// Semantic surface role emitted by procedural generators for material binding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum ProceduralSurfaceKind {
    /// Primary solid structural body (bark, stems, rock).
    #[default]
    PrimaryBody,
    /// Alpha-cutout foliage cards or sculpted canopy blobs.
    Foliage,
    /// Primary building wall masonry, plaster, or paneling.
    StructuralWall,
    /// Architectural trim, frames, quoins, and ribs.
    Trim,
    /// Building roof planes and parapets.
    Roof,
    /// Building plinth and subterranean foundation skirt.
    Foundation,
    /// Metallic fixtures, chimneys, vents, and hardware.
    Metal,
    /// Window panes and emissive glazing.
    Glazing,
    /// Actor primary anatomical material slot.
    ActorPrimary,
    /// Actor secondary garment or armor material slot.
    ActorSecondary,
    /// Actor trim, crest, or accent material slot.
    ActorTrim,
}

/// Tree branching growth grammar.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum BranchingStyle {
    /// Broad forked hardwood crown.
    #[default]
    Spreading,
    /// Conical conifer with tiered lateral whorls.
    TieredConical,
    /// Tall narrow upright crown.
    Columnar,
    /// Arching pendulous limbs drooping toward the ground.
    Weeping,
    /// Leafless dead or winter skeleton with broken stubs.
    BareSkeletal,
}

/// Foliage card atlas cell or blob pattern.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum LeafCardPattern {
    /// Rounded broadleaf twig cluster.
    #[default]
    BroadCluster,
    /// Radiating conifer needle spray.
    NeedleSpray,
    /// Serrated birch/fern-like sprig.
    SerratedSprig,
    /// Long trailing hanging curtain.
    HangingCurtain,
    /// Clustered desert/alien seed pods.
    PodCluster,
    /// Displaced low-poly sculpted icosphere canopy volume.
    SculptedBlob,
    /// No foliage geometry emitted.
    None,
}

/// Groundcover blade or frond geometry shape for GPU-instanced grass layers.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum GroundcoverShape {
    /// Classic arched tapering grass blade.
    #[default]
    CurvedBlade,
    /// Wider arching fern or broadleaf frond.
    BroadFrond,
    /// Stiff spiky desert or scrub tuft.
    SpikyTuft,
    /// Thin stalk crowned with a small seed bulb.
    StalkBulb,
    /// Tall slender waterside reed.
    TallReed,
}

/// Overall architectural massing archetype for procedural buildings.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum BuildingMassing {
    /// Single rectangular hall volume.
    #[default]
    Rectilinear,
    /// Primary hall with perpendicular stepped wing.
    LShape,
    /// Vertically stacked narrow shaft with overhanging gallery.
    Tower,
    /// Central hall flanked by raised corner bastions.
    Compound,
    /// Open perimeter columned pavilion or standalone pillar.
    Colonnade,
}

/// Roof silhouette style for procedural buildings.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum RoofStyle {
    /// Double-pitched triangular gable roof.
    #[default]
    Gabled,
    /// Four-sided sloped hip roof.
    Hipped,
    /// Flat roof bordered by a low parapet wall.
    FlatParapet,
    /// Flat roof topped with defensive crenellations.
    Crenellated,
    /// Stepped western/frontier false front facade with porch.
    FalseFront,
    /// Rounded hemisphere or ribbed dome.
    Dome,
    /// Unroofed open top.
    Open,
}

/// Facade trim detailing style for procedural buildings.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum WallTrimStyle {
    /// No raised trim geometry.
    #[default]
    None,
    /// Half-timbered framing posts and crossbeams with jetty overhang.
    TimberFrame,
    /// Alternating stone corner quoins and belt courses.
    CornerQuoins,
    /// Vertical ribbed industrial or sci-fi bulkhead panels.
    RibbedPanels,
    /// Horizontal clapboard or plank siding courses.
    HorizontalSiding,
}

/// Locomotion gait pattern for multi-legged procedural actors.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum QuadrupedGait {
    /// Diagonal limb pairs moving in opposition.
    #[default]
    Trot,
    /// Bounding front/rear pair gallop.
    Gallop,
    /// Alternating three-leg insect tripod gait.
    TripodInsect,
    /// Rippling metachronal arachnid wave gait.
    WaveArachnid,
}

/// Locomotion style for serpentine procedural actors.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum SerpentineLocomotion {
    /// Horizontal traveling S-curve wave.
    #[default]
    LateralUndulation,
    /// Diagonal lifted sidewinding coil advance.
    Sidewind,
    /// Elevated hovering coil sway.
    CoiledHover,
}

/// Headgear attachment silhouette for procedural actors.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum HeadgearStyle {
    /// Rounded domed combat helmet with brow rim.
    #[default]
    Helmet,
    /// Draped pointed fabric hood.
    Hood,
    /// Tall conical brimmed hat.
    PointedHat,
    /// Broad flat sun or frontier brim hat.
    WideBrim,
    /// Ringed crown with vertical points.
    Crown,
    /// Sleek wrap-around sci-fi visor band.
    Visor,
}

/// Material slot reference used by [`ActorAttachment`] entries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum MaterialSlot {
    /// Maps to [`ProceduralSurfaceKind::ActorPrimary`].
    #[default]
    Primary,
    /// Maps to [`ProceduralSurfaceKind::ActorSecondary`].
    Secondary,
    /// Maps to [`ProceduralSurfaceKind::ActorTrim`].
    Trim,
}

/// Built-in base body mesh template for [`BipedSpec`] procedural actors.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum HumanoidTemplate {
    /// Pure procedural elliptical-loft mannequin skeleton.
    #[default]
    ProceduralLoft,
    /// Decimated, canonically rigged regular-build female skinned humanoid template.
    FemaleRegular,
    /// Decimated, canonically rigged slender female skinned humanoid template.
    FemaleThin,
    /// Decimated, canonically rigged muscular female skinned humanoid template.
    FemaleBrute,
    /// Decimated, canonically rigged compact/short female skinned humanoid template.
    FemaleShort,
    /// Decimated, canonically rigged short/stout female skinned humanoid template.
    FemaleStout,
    /// Decimated, canonically rigged regular-build male skinned humanoid template.
    MaleRegular,
    /// Decimated, canonically rigged slender male skinned humanoid template.
    MaleThin,
    /// Decimated, canonically rigged muscular male skinned humanoid template.
    MaleBrute,
    /// Decimated, canonically rigged compact/short male skinned humanoid template.
    MaleShort,
    /// Decimated, canonically rigged short/stout male skinned humanoid template.
    MaleStout,
}

impl HumanoidTemplate {
    /// All ten baked-in skinned humanoid `.ahmt` templates.
    pub const BAKED_IN: [Self; 10] = [
        Self::FemaleRegular,
        Self::FemaleThin,
        Self::FemaleBrute,
        Self::FemaleShort,
        Self::FemaleStout,
        Self::MaleRegular,
        Self::MaleThin,
        Self::MaleBrute,
        Self::MaleShort,
        Self::MaleStout,
    ];

    /// Every humanoid template variant, including [`Self::ProceduralLoft`].
    pub const ALL: [Self; 11] = [
        Self::ProceduralLoft,
        Self::FemaleRegular,
        Self::FemaleThin,
        Self::FemaleBrute,
        Self::FemaleShort,
        Self::FemaleStout,
        Self::MaleRegular,
        Self::MaleThin,
        Self::MaleBrute,
        Self::MaleShort,
        Self::MaleStout,
    ];

    /// Human-readable label for UI selectors.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::HumanoidTemplate;
    ///
    /// assert_eq!(HumanoidTemplate::FemaleRegular.label(), "Female Regular");
    /// assert_eq!(HumanoidTemplate::MaleBrute.label(), "Male Brute");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ProceduralLoft => "Procedural Loft",
            Self::FemaleRegular => "Female Regular",
            Self::FemaleThin => "Female Thin",
            Self::FemaleBrute => "Female Brute",
            Self::FemaleShort => "Female Short",
            Self::FemaleStout => "Female Stout",
            Self::MaleRegular => "Male Regular",
            Self::MaleThin => "Male Thin",
            Self::MaleBrute => "Male Brute",
            Self::MaleShort => "Male Short",
            Self::MaleStout => "Male Stout",
        }
    }

    /// Lowercase `snake_case` content-id slug for this template.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::HumanoidTemplate;
    ///
    /// assert_eq!(HumanoidTemplate::FemaleShort.slug(), "female_short");
    /// ```
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ProceduralLoft => "procedural_loft",
            Self::FemaleRegular => "female_regular",
            Self::FemaleThin => "female_thin",
            Self::FemaleBrute => "female_brute",
            Self::FemaleShort => "female_short",
            Self::FemaleStout => "female_stout",
            Self::MaleRegular => "male_regular",
            Self::MaleThin => "male_thin",
            Self::MaleBrute => "male_brute",
            Self::MaleShort => "male_short",
            Self::MaleStout => "male_stout",
        }
    }

    /// Serialized enum variant name.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::HumanoidTemplate;
    ///
    /// assert_eq!(HumanoidTemplate::MaleThin.variant_name(), "MaleThin");
    /// ```
    #[must_use]
    pub const fn variant_name(self) -> &'static str {
        match self {
            Self::ProceduralLoft => "ProceduralLoft",
            Self::FemaleRegular => "FemaleRegular",
            Self::FemaleThin => "FemaleThin",
            Self::FemaleBrute => "FemaleBrute",
            Self::FemaleShort => "FemaleShort",
            Self::FemaleStout => "FemaleStout",
            Self::MaleRegular => "MaleRegular",
            Self::MaleThin => "MaleThin",
            Self::MaleBrute => "MaleBrute",
            Self::MaleShort => "MaleShort",
            Self::MaleStout => "MaleStout",
        }
    }
}

/// Specification for a procedural tree with branching skeleton and leaf canopy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralTreeSpec {
    /// Branching growth grammar.
    pub branching: BranchingStyle,
    /// Leaf card atlas pattern or sculpted blob mode.
    pub leaf_pattern: LeafCardPattern,
    /// Base deterministic seed.
    pub seed: u64,
    /// Number of deterministic variants (`1..=16`).
    pub variant_count: u8,
    /// Nominal total height in meters (`1.0..=30.0`).
    pub height_m: f32,
    /// Trunk radius at chest height in meters (`0.05..=3.0`).
    pub trunk_radius_m: f32,
    /// Nominal canopy horizontal radius in meters (`0.4..=15.0`).
    pub crown_radius_m: f32,
    /// Normalized trunk height where primary branches begin (`0.15..=0.85`).
    pub branch_start_ratio: f32,
    /// Primary outward branch fork angle in degrees (`10.0..=85.0`).
    pub branch_angle_deg: f32,
    /// Recursive branching depth (`1..=4`).
    pub branch_levels: u8,
    /// Spiral twist perturbation along trunk and limbs (`0.0..=1.0`).
    pub trunk_twist: f32,
    /// Basal 5-lobe root flare intensity (`0.0..=1.0`).
    pub root_flare: f32,
    /// Upward phototropism bias per branch step (`-0.5..=1.0`).
    pub phototropism: f32,
    /// Downward gravity droop bias along outer branches (`0.0..=1.0`).
    pub gravity_droop: f32,
    /// Relative canopy cluster density multiplier (`0.0..=2.0`).
    pub foliage_density: f32,
    /// Primary bark/body RGBA color (`0.0..=1.0`).
    pub body_color: [f32; 4],
    /// Secondary bark furrow/accent RGBA color (`0.0..=1.0`).
    pub body_accent_color: [f32; 4],
    /// Base foliage RGBA color (`0.0..=1.0`).
    pub foliage_color: [f32; 4],
    /// Sunlit outer foliage tip RGBA color (`0.0..=1.0`).
    pub foliage_tip_color: [f32; 4],
    /// Linear HDR foliage emissive RGBA color (`>= 0.0`).
    pub foliage_emissive: [f32; 4],
    /// Bark PBR perceptual roughness (`0.04..=1.0`).
    pub body_roughness: f32,
    /// Bark PBR metallic factor (`0.0..=1.0`).
    pub body_metallic: f32,
}

impl Default for ProceduralTreeSpec {
    fn default() -> Self {
        Self {
            branching: BranchingStyle::Spreading,
            leaf_pattern: LeafCardPattern::BroadCluster,
            seed: 1,
            variant_count: 4,
            height_m: 7.5,
            trunk_radius_m: 0.38,
            crown_radius_m: 3.2,
            branch_start_ratio: 0.38,
            branch_angle_deg: 42.0,
            branch_levels: 3,
            trunk_twist: 0.20,
            root_flare: 0.45,
            phototropism: 0.22,
            gravity_droop: 0.18,
            foliage_density: 1.0,
            body_color: [0.34, 0.25, 0.17, 1.0],
            body_accent_color: [0.24, 0.18, 0.13, 1.0],
            foliage_color: [0.20, 0.44, 0.16, 1.0],
            foliage_tip_color: [0.34, 0.58, 0.22, 1.0],
            foliage_emissive: [0.0, 0.0, 0.0, 0.0],
            body_roughness: 0.90,
            body_metallic: 0.0,
        }
    }
}

impl ProceduralTreeSpec {
    /// Validates all numeric ranges and color invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any field is out of range or non-finite.
    pub fn validate(&self) -> Result<(), String> {
        check_u8_range("variant_count", self.variant_count, 1, 16)?;
        check_f32_range("height_m", self.height_m, 1.0, 30.0)?;
        check_f32_range("trunk_radius_m", self.trunk_radius_m, 0.05, 3.0)?;
        check_f32_range("crown_radius_m", self.crown_radius_m, 0.4, 15.0)?;
        check_f32_range("branch_start_ratio", self.branch_start_ratio, 0.15, 0.85)?;
        check_f32_range("branch_angle_deg", self.branch_angle_deg, 10.0, 85.0)?;
        check_u8_range("branch_levels", self.branch_levels, 1, 4)?;
        check_f32_range("trunk_twist", self.trunk_twist, 0.0, 1.0)?;
        check_f32_range("root_flare", self.root_flare, 0.0, 1.0)?;
        check_f32_range("phototropism", self.phototropism, -0.5, 1.0)?;
        check_f32_range("gravity_droop", self.gravity_droop, 0.0, 1.0)?;
        check_f32_range("foliage_density", self.foliage_density, 0.0, 2.0)?;
        check_rgba("body_color", self.body_color)?;
        check_rgba("body_accent_color", self.body_accent_color)?;
        check_rgba("foliage_color", self.foliage_color)?;
        check_rgba("foliage_tip_color", self.foliage_tip_color)?;
        check_emissive("foliage_emissive", self.foliage_emissive)?;
        check_f32_range("body_roughness", self.body_roughness, 0.04, 1.0)?;
        check_f32_range("body_metallic", self.body_metallic, 0.0, 1.0)?;
        Ok(())
    }
}

/// Specification for a low procedural shrub with branching stems and foliage clusters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralShrubSpec {
    /// Leaf card atlas pattern (must not be [`LeafCardPattern::None`]).
    pub leaf_pattern: LeafCardPattern,
    /// Base deterministic seed.
    pub seed: u64,
    /// Number of deterministic variants (`1..=16`).
    pub variant_count: u8,
    /// Horizontal radius in meters (`0.2..=4.0`).
    pub radius_m: f32,
    /// Height in meters (`0.2..=4.0`).
    pub height_m: f32,
    /// Number of radiating stems (`1..=12`).
    pub stem_count: u8,
    /// Base foliage RGBA color (`0.0..=1.0`).
    pub foliage_color: [f32; 4],
    /// Woody stem RGBA color (`0.0..=1.0`).
    pub stem_color: [f32; 4],
    /// Emissive RGBA color (`>= 0.0`).
    pub emissive_color: [f32; 4],
}

impl Default for ProceduralShrubSpec {
    fn default() -> Self {
        Self {
            leaf_pattern: LeafCardPattern::BroadCluster,
            seed: 1,
            variant_count: 4,
            radius_m: 0.75,
            height_m: 0.85,
            stem_count: 5,
            foliage_color: [0.22, 0.48, 0.18, 1.0],
            stem_color: [0.30, 0.22, 0.15, 1.0],
            emissive_color: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl ProceduralShrubSpec {
    /// Validates all shrub invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when `leaf_pattern` is `None` or a numeric field is out of range.
    pub fn validate(&self) -> Result<(), String> {
        if self.leaf_pattern == LeafCardPattern::None {
            return Err("shrub leaf_pattern must not be None".to_string());
        }
        check_u8_range("variant_count", self.variant_count, 1, 16)?;
        check_f32_range("radius_m", self.radius_m, 0.2, 4.0)?;
        check_f32_range("height_m", self.height_m, 0.2, 4.0)?;
        check_u8_range("stem_count", self.stem_count, 1, 12)?;
        check_rgba("foliage_color", self.foliage_color)?;
        check_rgba("stem_color", self.stem_color)?;
        check_emissive("emissive_color", self.emissive_color)?;
        Ok(())
    }
}

/// Specification for a displaced procedural boulder or rock outcrop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralBoulderSpec {
    /// Base deterministic seed.
    pub seed: u64,
    /// Number of deterministic variants (`1..=16`).
    pub variant_count: u8,
    /// Nominal boulder radius in meters (`0.15..=12.0`).
    pub radius_m: f32,
    /// Vertical height squash multiplier (`0.25..=2.5`).
    pub vertical_squash: f32,
    /// 3D noise vertex displacement strength (`0.0..=0.65`).
    pub jaggedness: f32,
    /// Blend between smooth (`0.0`) and flat-faceted (`1.0`) normals (`0.0..=1.0`).
    pub facet_sharpness: f32,
    /// Base rock RGBA color (`0.0..=1.0`).
    pub base_color: [f32; 4],
    /// Upward-facing accent (moss, sand, dust) RGBA color (`0.0..=1.0`).
    pub top_accent_color: [f32; 4],
    /// Coverage factor for upward accent (`0.0..=1.0`).
    pub top_accent_coverage: f32,
    /// PBR perceptual roughness (`0.04..=1.0`).
    pub roughness: f32,
    /// PBR metallic factor (`0.0..=1.0`).
    pub metallic: f32,
    /// Emissive RGBA color (`>= 0.0`).
    pub emissive_color: [f32; 4],
}

impl Default for ProceduralBoulderSpec {
    fn default() -> Self {
        Self {
            seed: 1,
            variant_count: 4,
            radius_m: 0.85,
            vertical_squash: 0.72,
            jaggedness: 0.22,
            facet_sharpness: 0.45,
            base_color: [0.46, 0.45, 0.43, 1.0],
            top_accent_color: [0.28, 0.44, 0.22, 1.0],
            top_accent_coverage: 0.35,
            roughness: 0.88,
            metallic: 0.0,
            emissive_color: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl ProceduralBoulderSpec {
    /// Validates all boulder invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any field is out of range or non-finite.
    pub fn validate(&self) -> Result<(), String> {
        check_u8_range("variant_count", self.variant_count, 1, 16)?;
        check_f32_range("radius_m", self.radius_m, 0.15, 12.0)?;
        check_f32_range("vertical_squash", self.vertical_squash, 0.25, 2.5)?;
        check_f32_range("jaggedness", self.jaggedness, 0.0, 0.65)?;
        check_f32_range("facet_sharpness", self.facet_sharpness, 0.0, 1.0)?;
        check_rgba("base_color", self.base_color)?;
        check_rgba("top_accent_color", self.top_accent_color)?;
        check_f32_range("top_accent_coverage", self.top_accent_coverage, 0.0, 1.0)?;
        check_f32_range("roughness", self.roughness, 0.04, 1.0)?;
        check_f32_range("metallic", self.metallic, 0.0, 1.0)?;
        check_emissive("emissive_color", self.emissive_color)?;
        Ok(())
    }
}

/// Specification for a split-grammar modular procedural building.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralBuildingSpec {
    /// Overall massing archetype.
    pub massing: BuildingMassing,
    /// Roof geometry style.
    pub roof_style: RoofStyle,
    /// Facade trim detailing style.
    pub wall_trim: WallTrimStyle,
    /// Base deterministic seed.
    pub seed: u64,
    /// Outer ground footprint `[width_x, depth_z]` in meters (`0.5..=40.0`).
    pub footprint_m: [f32; 2],
    /// Target modular facade bay width in meters (`1.0..=8.0`).
    pub bay_width_m: f32,
    /// Above-foundation wall height in meters (`0.4..=30.0`).
    pub wall_height_m: f32,
    /// Roof peak height above wall eave in meters (`0.0..=15.0`).
    pub roof_height_m: f32,
    /// Number of vertical stories (`1..=6`).
    pub stories: u8,
    /// Exposed plinth height above `Y = 0` in meters (`0.0..=3.0`).
    pub foundation_height_m: f32,
    /// Subterranean skirt depth below `Y = 0` in meters (`0.2..=4.0`).
    pub foundation_skirt_m: f32,
    /// Continuous 3D-noise ruin collapse factor (`0.0..=1.0`).
    pub ruin_factor: f32,
    /// Horizontal roof eave overhang in meters (`0.0..=1.5`).
    pub eave_overhang_m: f32,
    /// Whether a recessed `+Z` ground-floor entrance door is emitted.
    pub has_door: bool,
    /// Window rows per facade (`0..=6`).
    pub window_rows: u8,
    /// Window columns per facade (`0..=8`).
    pub window_cols: u8,
    /// Whether a roof chimney or mechanical vent is emitted.
    pub has_chimney_or_vent: bool,
    /// Whether window glazing emits warm/tinted light.
    pub window_glow: bool,
    /// Primary wall RGBA color (`0.0..=1.0`).
    pub wall_color: [f32; 4],
    /// Trim and framing RGBA color (`0.0..=1.0`).
    pub trim_color: [f32; 4],
    /// Roof surface RGBA color (`0.0..=1.0`).
    pub roof_color: [f32; 4],
    /// Foundation plinth RGBA color (`0.0..=1.0`).
    pub foundation_color: [f32; 4],
    /// Metallic fixture RGBA color (`0.0..=1.0`).
    pub metal_color: [f32; 4],
    /// Linear HDR window emissive RGBA color (`>= 0.0`).
    pub window_emissive: [f32; 4],
    /// Wall PBR perceptual roughness (`0.04..=1.0`).
    pub wall_roughness: f32,
    /// Wall PBR metallic factor (`0.0..=1.0`).
    pub wall_metallic: f32,
    /// Roof PBR perceptual roughness (`0.04..=1.0`).
    pub roof_roughness: f32,
    /// Roof PBR metallic factor (`0.0..=1.0`).
    pub roof_metallic: f32,
}

impl Default for ProceduralBuildingSpec {
    fn default() -> Self {
        Self {
            massing: BuildingMassing::Rectilinear,
            roof_style: RoofStyle::Gabled,
            wall_trim: WallTrimStyle::TimberFrame,
            seed: 1,
            footprint_m: [4.0, 4.0],
            bay_width_m: 2.5,
            wall_height_m: 3.0,
            roof_height_m: 1.4,
            stories: 1,
            foundation_height_m: 0.30,
            foundation_skirt_m: 1.20,
            ruin_factor: 0.0,
            eave_overhang_m: 0.25,
            has_door: true,
            window_rows: 1,
            window_cols: 2,
            has_chimney_or_vent: false,
            window_glow: false,
            wall_color: [0.62, 0.56, 0.46, 1.0],
            trim_color: [0.32, 0.23, 0.15, 1.0],
            roof_color: [0.38, 0.24, 0.18, 1.0],
            foundation_color: [0.44, 0.43, 0.41, 1.0],
            metal_color: [0.30, 0.31, 0.33, 1.0],
            window_emissive: [0.95, 0.72, 0.34, 1.0],
            wall_roughness: 0.86,
            wall_metallic: 0.0,
            roof_roughness: 0.80,
            roof_metallic: 0.0,
        }
    }
}

impl ProceduralBuildingSpec {
    /// Validates all building invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any field is out of range or non-finite.
    pub fn validate(&self) -> Result<(), String> {
        check_f32_range("footprint_m[0]", self.footprint_m[0], 0.5, 40.0)?;
        check_f32_range("footprint_m[1]", self.footprint_m[1], 0.5, 40.0)?;
        check_f32_range("bay_width_m", self.bay_width_m, 1.0, 8.0)?;
        check_f32_range("wall_height_m", self.wall_height_m, 0.4, 30.0)?;
        check_f32_range("roof_height_m", self.roof_height_m, 0.0, 15.0)?;
        check_u8_range("stories", self.stories, 1, 6)?;
        check_f32_range("foundation_height_m", self.foundation_height_m, 0.0, 3.0)?;
        check_f32_range("foundation_skirt_m", self.foundation_skirt_m, 0.2, 4.0)?;
        check_f32_range("ruin_factor", self.ruin_factor, 0.0, 1.0)?;
        check_f32_range("eave_overhang_m", self.eave_overhang_m, 0.0, 1.5)?;
        check_u8_range("window_rows", self.window_rows, 0, 6)?;
        check_u8_range("window_cols", self.window_cols, 0, 8)?;
        check_rgba("wall_color", self.wall_color)?;
        check_rgba("trim_color", self.trim_color)?;
        check_rgba("roof_color", self.roof_color)?;
        check_rgba("foundation_color", self.foundation_color)?;
        check_rgba("metal_color", self.metal_color)?;
        check_emissive("window_emissive", self.window_emissive)?;
        check_f32_range("wall_roughness", self.wall_roughness, 0.04, 1.0)?;
        check_f32_range("wall_metallic", self.wall_metallic, 0.0, 1.0)?;
        check_f32_range("roof_roughness", self.roof_roughness, 0.04, 1.0)?;
        check_f32_range("roof_metallic", self.roof_metallic, 0.0, 1.0)?;
        Ok(())
    }
}

/// PBR material specification for one procedural actor surface slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActorMaterialSpec {
    /// Base RGBA albedo (`0.0..=1.0`).
    pub base_color: [f32; 4],
    /// PBR perceptual roughness (`0.04..=1.0`).
    pub roughness: f32,
    /// PBR metallic factor (`0.0..=1.0`).
    pub metallic: f32,
    /// Linear HDR emissive RGBA (`>= 0.0`).
    pub emissive: [f32; 4],
}

impl Default for ActorMaterialSpec {
    fn default() -> Self {
        Self {
            base_color: [0.55, 0.50, 0.45, 1.0],
            roughness: 0.78,
            metallic: 0.0,
            emissive: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl ActorMaterialSpec {
    /// Validates color, roughness, metallic, and emissive ranges.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any field is out of range or non-finite.
    pub fn validate(&self, prefix: &str) -> Result<(), String> {
        check_rgba(&format!("{prefix}.base_color"), self.base_color)?;
        check_f32_range(&format!("{prefix}.roughness"), self.roughness, 0.04, 1.0)?;
        check_f32_range(&format!("{prefix}.metallic"), self.metallic, 0.0, 1.0)?;
        check_emissive(&format!("{prefix}.emissive"), self.emissive)?;
        Ok(())
    }
}

/// Parametric proportions for a bipedal humanoid or monster skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BipedSpec {
    /// Built-in skinned base mesh template (defaults to [`HumanoidTemplate::ProceduralLoft`]).
    #[serde(default)]
    pub template: HumanoidTemplate,
    /// Optional campaign-relative `.ahmt` base body template path overriding `template`.
    #[serde(default)]
    pub template_path: Option<String>,
    /// Total standing height in meters (`0.40..=4.50`).
    pub height_m: f32,
    /// Head height fraction (`0.08..=0.25`).
    pub head_ratio: f32,
    /// Torso height fraction (`0.22..=0.45`).
    pub torso_ratio: f32,
    /// Leg height fraction (`0.30..=0.58`; `head + torso + leg <= 1.15`).
    pub leg_ratio: f32,
    /// Shoulder span fraction of `height_m` (`0.14..=0.45`).
    pub shoulder_width_ratio: f32,
    /// Hip span fraction of `height_m` (`0.10..=0.35`).
    pub hip_width_ratio: f32,
    /// Arm length fraction of `height_m` (`0.25..=0.55`).
    pub arm_length_ratio: f32,
    /// Cross-sectional limb and torso bulk multiplier (`0.50..=2.20`).
    pub build_bulk: f32,
    /// Forward spine hunch angle in degrees (`-15.0..=45.0`).
    pub posture_hunch_deg: f32,
    /// Optional tail length fraction of `height_m` (`0.0..=1.20`).
    pub tail_length_ratio: f32,
}

impl Default for BipedSpec {
    fn default() -> Self {
        Self {
            template: HumanoidTemplate::default(),
            template_path: None,
            height_m: 1.80,
            head_ratio: 0.13,
            torso_ratio: 0.32,
            leg_ratio: 0.48,
            shoulder_width_ratio: 0.25,
            hip_width_ratio: 0.17,
            arm_length_ratio: 0.42,
            build_bulk: 1.0,
            posture_hunch_deg: 0.0,
            tail_length_ratio: 0.0,
        }
    }
}

impl BipedSpec {
    /// Validates biped proportion invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any proportion is invalid.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(ref path) = self.template_path {
            let trimmed = path.trim();
            if trimmed.is_empty() || !trimmed.to_ascii_lowercase().ends_with(".ahmt") {
                return Err(format!(
                    "biped template_path '{path}' must be a non-empty path ending with .ahmt"
                ));
            }
        }
        check_f32_range("height_m", self.height_m, 0.40, 4.50)?;
        check_f32_range("head_ratio", self.head_ratio, 0.08, 0.25)?;
        check_f32_range("torso_ratio", self.torso_ratio, 0.22, 0.45)?;
        check_f32_range("leg_ratio", self.leg_ratio, 0.30, 0.58)?;
        if self.head_ratio + self.torso_ratio + self.leg_ratio > 1.15 {
            return Err("head_ratio + torso_ratio + leg_ratio must be <= 1.15".to_string());
        }
        check_f32_range(
            "shoulder_width_ratio",
            self.shoulder_width_ratio,
            0.14,
            0.45,
        )?;
        check_f32_range("hip_width_ratio", self.hip_width_ratio, 0.10, 0.35)?;
        check_f32_range("arm_length_ratio", self.arm_length_ratio, 0.25, 0.55)?;
        check_f32_range("build_bulk", self.build_bulk, 0.50, 2.20)?;
        check_f32_range("posture_hunch_deg", self.posture_hunch_deg, -15.0, 45.0)?;
        check_f32_range("tail_length_ratio", self.tail_length_ratio, 0.0, 1.20)?;
        Ok(())
    }
}

/// Parametric proportions for quadruped, insectoid, or arachnid skeletons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiLeggedSpec {
    /// Horizontal torso length in meters (`0.30..=6.0`).
    pub body_length_m: f32,
    /// Ground-to-shoulder height in meters (`0.15..=3.5`).
    pub shoulder_height_m: f32,
    /// Nominal torso radius in meters (`0.08..=1.5`).
    pub body_radius_m: f32,
    /// Number of left/right leg pairs (`2..=4`).
    pub leg_pairs: u8,
    /// Neck length relative to `body_length_m` (`0.05..=0.80`).
    pub neck_length_ratio: f32,
    /// Head scale multiplier (`0.40..=2.0`).
    pub head_scale: f32,
    /// Tail length relative to `body_length_m` (`0.0..=1.50`).
    pub tail_length_ratio: f32,
    /// Locomotion gait table selector.
    pub gait: QuadrupedGait,
}

impl Default for MultiLeggedSpec {
    fn default() -> Self {
        Self {
            body_length_m: 1.35,
            shoulder_height_m: 0.85,
            body_radius_m: 0.26,
            leg_pairs: 2,
            neck_length_ratio: 0.28,
            head_scale: 1.0,
            tail_length_ratio: 0.45,
            gait: QuadrupedGait::Trot,
        }
    }
}

impl MultiLeggedSpec {
    /// Validates multi-legged proportion invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any proportion is invalid.
    pub fn validate(&self) -> Result<(), String> {
        check_f32_range("body_length_m", self.body_length_m, 0.30, 6.0)?;
        check_f32_range("shoulder_height_m", self.shoulder_height_m, 0.15, 3.5)?;
        check_f32_range("body_radius_m", self.body_radius_m, 0.08, 1.5)?;
        check_u8_range("leg_pairs", self.leg_pairs, 2, 4)?;
        check_f32_range("neck_length_ratio", self.neck_length_ratio, 0.05, 0.80)?;
        check_f32_range("head_scale", self.head_scale, 0.40, 2.0)?;
        check_f32_range("tail_length_ratio", self.tail_length_ratio, 0.0, 1.50)?;
        Ok(())
    }
}

/// Parametric proportions for segmented serpentine skeletons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SerpentineSpec {
    /// Total nose-to-tail length in meters (`0.60..=14.0`).
    pub total_length_m: f32,
    /// Peak body radius behind the head in meters (`0.05..=1.20`).
    pub body_radius_m: f32,
    /// Power-law radius taper exponent toward tail (`0.30..=2.50`).
    pub taper_power: f32,
    /// Number of articulated body segments (`12..=24`).
    pub segment_count: u8,
    /// Head scale multiplier (`0.60..=2.50`).
    pub head_scale: f32,
    /// Undulation locomotion pattern.
    pub locomotion: SerpentineLocomotion,
}

impl Default for SerpentineSpec {
    fn default() -> Self {
        Self {
            total_length_m: 3.60,
            body_radius_m: 0.22,
            taper_power: 1.10,
            segment_count: 16,
            head_scale: 1.25,
            locomotion: SerpentineLocomotion::LateralUndulation,
        }
    }
}

impl SerpentineSpec {
    /// Validates serpentine proportion invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any proportion is invalid.
    pub fn validate(&self) -> Result<(), String> {
        check_f32_range("total_length_m", self.total_length_m, 0.60, 14.0)?;
        check_f32_range("body_radius_m", self.body_radius_m, 0.05, 1.20)?;
        check_f32_range("taper_power", self.taper_power, 0.30, 2.50)?;
        check_u8_range("segment_count", self.segment_count, 12, 24)?;
        check_f32_range("head_scale", self.head_scale, 0.60, 2.50)?;
        Ok(())
    }
}

/// Parametric proportions for amorphous oozes, wisps, and elementals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmorphousSpec {
    /// Nominal core blob radius in meters (`0.20..=3.0`).
    pub core_radius_m: f32,
    /// Vertical squash factor (`0.35..=2.0`).
    pub vertical_squash: f32,
    /// Organic surface displacement amplitude (`0.0..=0.50`).
    pub noise_amplitude: f32,
    /// Number of articulated trailing tendrils (`0..=8`).
    pub tendril_count: u8,
    /// Whether an internal glowing eye/core bone `"head"` is emitted.
    pub has_eye_core: bool,
    /// Vertical hover clearance above `Y = 0` in meters (`0.0..=2.0`).
    pub hover_height_m: f32,
}

impl Default for AmorphousSpec {
    fn default() -> Self {
        Self {
            core_radius_m: 0.65,
            vertical_squash: 0.80,
            noise_amplitude: 0.18,
            tendril_count: 4,
            has_eye_core: true,
            hover_height_m: 0.0,
        }
    }
}

impl AmorphousSpec {
    /// Validates amorphous actor invariants.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any field is invalid.
    pub fn validate(&self) -> Result<(), String> {
        check_f32_range("core_radius_m", self.core_radius_m, 0.20, 3.0)?;
        check_f32_range("vertical_squash", self.vertical_squash, 0.35, 2.0)?;
        check_f32_range("noise_amplitude", self.noise_amplitude, 0.0, 0.50)?;
        check_u8_range("tendril_count", self.tendril_count, 0, 8)?;
        check_f32_range("hover_height_m", self.hover_height_m, 0.0, 2.0)?;
        Ok(())
    }
}

/// Skeletal archetype for a procedural actor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BodyPlan {
    /// Upright two-legged humanoid or creature.
    Biped(BipedSpec),
    /// Quadruped, insectoid, or arachnid with 2 to 4 leg pairs.
    MultiLegged(MultiLeggedSpec),
    /// Segmented serpentine creature.
    Serpentine(SerpentineSpec),
    /// Blobby or hovering amorphous creature with optional tendrils.
    Amorphous(AmorphousSpec),
}

impl Default for BodyPlan {
    fn default() -> Self {
        Self::Biped(BipedSpec::default())
    }
}

impl BodyPlan {
    /// Validates the active body plan specification.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any sub-field is invalid.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Biped(spec) => spec.validate(),
            Self::MultiLegged(spec) => spec.validate(),
            Self::Serpentine(spec) => spec.validate(),
            Self::Amorphous(spec) => spec.validate(),
        }
    }
}

/// Parametric garment, armor, horn, or crest attachment mounted to actor bones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ActorAttachment {
    /// Draped tunic, coat, or robe lofted along the torso and hips.
    TorsoGarment {
        /// Length relative to torso+leg height (`0.30..=1.25`).
        length_ratio: f32,
        /// Lower hem flare expansion (`0.0..=1.0`).
        flare: f32,
        /// Material slot (`Primary`, `Secondary`, `Trim`).
        material: MaterialSlot,
    },
    /// Layered beveled shoulder guards mounted to upper arms.
    Pauldrons {
        /// Scale factor relative to shoulder width (`0.30..=2.50`).
        scale: f32,
        /// Material slot.
        material: MaterialSlot,
    },
    /// Wind-animated cloth cloak draped from the `"back"` bone.
    Cloak {
        /// Length relative to body height (`0.25..=1.30`).
        length_ratio: f32,
        /// Width relative to shoulder width (`0.40..=1.60`).
        width_ratio: f32,
        /// Hem tatter/jaggedness (`0.0..=1.0`).
        tatter: f32,
        /// Material slot.
        material: MaterialSlot,
    },
    /// Stylized headgear mounted to the `"head"` bone.
    Headgear {
        /// Geometric headgear style.
        style: HeadgearStyle,
        /// Material slot.
        material: MaterialSlot,
    },
    /// Curved tapered horns mounted to the `"head"` bone.
    Horns {
        /// Horn count (`1..=4`).
        count: u8,
        /// Arc length in meters (`0.05..=1.50`).
        length_m: f32,
        /// Curvature (`-1.0..=1.0`).
        curve: f32,
        /// Material slot.
        material: MaterialSlot,
    },
    /// Spine spikes, crest, or dorsal fins along the torso or serpentine body.
    DorsalRidge {
        /// Spike/fin count (`2..=12`).
        count: u8,
        /// Peak height in meters (`0.04..=1.00`).
        height_m: f32,
        /// Material slot.
        material: MaterialSlot,
    },
}

impl ActorAttachment {
    /// Validates attachment numeric ranges.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any sub-field is invalid.
    pub fn validate(&self, index: usize) -> Result<(), String> {
        let prefix = format!("attachments[{index}]");
        match *self {
            Self::TorsoGarment {
                length_ratio,
                flare,
                ..
            } => {
                check_f32_range(&format!("{prefix}.length_ratio"), length_ratio, 0.30, 1.25)?;
                check_f32_range(&format!("{prefix}.flare"), flare, 0.0, 1.0)?;
            }
            Self::Pauldrons { scale, .. } => {
                check_f32_range(&format!("{prefix}.scale"), scale, 0.30, 2.50)?;
            }
            Self::Cloak {
                length_ratio,
                width_ratio,
                tatter,
                ..
            } => {
                check_f32_range(&format!("{prefix}.length_ratio"), length_ratio, 0.25, 1.30)?;
                check_f32_range(&format!("{prefix}.width_ratio"), width_ratio, 0.40, 1.60)?;
                check_f32_range(&format!("{prefix}.tatter"), tatter, 0.0, 1.0)?;
            }
            Self::Headgear { .. } => {}
            Self::Horns {
                count,
                length_m,
                curve,
                ..
            } => {
                check_u8_range(&format!("{prefix}.count"), count, 1, 4)?;
                check_f32_range(&format!("{prefix}.length_m"), length_m, 0.05, 1.50)?;
                check_f32_range(&format!("{prefix}.curve"), curve, -1.0, 1.0)?;
            }
            Self::DorsalRidge {
                count, height_m, ..
            } => {
                check_u8_range(&format!("{prefix}.count"), count, 2, 12)?;
                check_f32_range(&format!("{prefix}.height_m"), height_m, 0.04, 1.00)?;
            }
        }
        Ok(())
    }
}

/// Complete specification for an articulated procedural character, NPC, or monster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralActorSpec {
    /// Parametric skeletal archetype.
    pub body_plan: BodyPlan,
    /// Base deterministic seed.
    pub seed: u64,
    /// Number of deterministic variants (`1..=16`).
    pub variant_count: u8,
    /// Primary anatomical material slot.
    pub primary: ActorMaterialSpec,
    /// Secondary garment/armor material slot.
    pub secondary: ActorMaterialSpec,
    /// Trim/accent material slot.
    pub trim: ActorMaterialSpec,
    /// Modular attachments mounted to skeleton bones (at most 8).
    pub attachments: Vec<ActorAttachment>,
    /// Lower-boot/hem ground weathering blend strength (`0.0..=1.0`).
    pub ground_weathering: f32,
}

impl Default for ProceduralActorSpec {
    fn default() -> Self {
        Self {
            body_plan: BodyPlan::Biped(BipedSpec::default()),
            seed: 1,
            variant_count: 4,
            primary: ActorMaterialSpec {
                base_color: [0.68, 0.56, 0.46, 1.0],
                roughness: 0.78,
                metallic: 0.0,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
            secondary: ActorMaterialSpec {
                base_color: [0.32, 0.38, 0.46, 1.0],
                roughness: 0.85,
                metallic: 0.0,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
            trim: ActorMaterialSpec {
                base_color: [0.58, 0.48, 0.30, 1.0],
                roughness: 0.45,
                metallic: 0.35,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
            attachments: Vec::new(),
            ground_weathering: 0.25,
        }
    }
}

impl ProceduralActorSpec {
    /// Validates actor body plan, material slots, attachment count, and sub-fields.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any invariant is violated.
    pub fn validate(&self) -> Result<(), String> {
        self.body_plan.validate()?;
        check_u8_range("variant_count", self.variant_count, 1, 16)?;
        self.primary.validate("primary")?;
        self.secondary.validate("secondary")?;
        self.trim.validate("trim")?;
        if self.attachments.len() > 8 {
            return Err(format!(
                "attachments length must be <= 8, got {}",
                self.attachments.len()
            ));
        }
        for (idx, attachment) in self.attachments.iter().enumerate() {
            attachment.validate(idx)?;
        }
        check_f32_range("ground_weathering", self.ground_weathering, 0.0, 1.0)?;
        Ok(())
    }
}

/// Built-in embedded neutral-clay silhouette template for [`ProceduralGearSpec`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum GearTemplate {
    /// Straight double-edged one-handed blade.
    #[default]
    StraightSword,
    /// Long two-handed blade.
    GreatSword,
    /// Compact short blade or dagger.
    Dagger,
    /// Long polearm with axe head and spike.
    Halberd,
    /// Straight hardwood staff or pole.
    Staff,
    /// Recurved ranged bow.
    ShortBow,
    /// Tapered kite shield.
    KiteShield,
    /// Circular buckler or round shield.
    RoundShield,
    /// Open-faced domed helmet with cheek guards.
    OpenHelm,
    /// Full closed visored helmet.
    ClosedHelm,
    /// Draped cloth hood and shoulder cowl.
    DrapedHood,
    /// Fitted leather hood and collar.
    LeatherHood,
    /// Wide-brimmed pointed caster hat.
    PointedHat,
    /// Sculpted metal circlet crown.
    CrownCirclet,
    /// Full-length GPU-skinned cloth robe (chest to ankles).
    MageRobe,
    /// GPU-skinned belted leather tunic.
    LeatherTunic,
    /// GPU-skinned sleeved fitted female leather tunic.
    FemaleLeatherTunic,
    /// GPU-skinned fitted female leather pants.
    FemaleLeatherPants,
    /// GPU-skinned wide traveling cloak / cape.
    TravelingCloak,
    /// GPU-skinned sleek draped cloak / cape.
    DrapedCloak,
    /// GPU-skinned adventurer boots.
    LeatherBoots,
    /// GPU-skinned thigh-high leather boots.
    ThighHighBoots,
    /// GPU-skinned articulated steel plate pauldrons.
    PlatePauldrons,
    /// GPU-skinned fitted leather gloves / gauntlets.
    LeatherGloves,
    /// GPU-skinned adventurer waist belt with buckle and pouch.
    LeatherBelt,
}

impl GearTemplate {
    /// Returns every built-in gear template in deterministic display order.
    pub const ALL: [Self; 25] = [
        Self::StraightSword,
        Self::GreatSword,
        Self::Dagger,
        Self::Halberd,
        Self::Staff,
        Self::ShortBow,
        Self::KiteShield,
        Self::RoundShield,
        Self::OpenHelm,
        Self::ClosedHelm,
        Self::DrapedHood,
        Self::LeatherHood,
        Self::PointedHat,
        Self::CrownCirclet,
        Self::MageRobe,
        Self::LeatherTunic,
        Self::FemaleLeatherTunic,
        Self::FemaleLeatherPants,
        Self::TravelingCloak,
        Self::DrapedCloak,
        Self::LeatherBoots,
        Self::ThighHighBoots,
        Self::PlatePauldrons,
        Self::LeatherGloves,
        Self::LeatherBelt,
    ];

    /// Returns `true` when this template is a 19-bone GPU-skinned body garment
    /// that deforms to the wearer's [`BipedSpec`] rather than a rigid socket prop.
    #[must_use]
    pub const fn is_skinned(self) -> bool {
        matches!(
            self,
            Self::MageRobe
                | Self::LeatherTunic
                | Self::FemaleLeatherTunic
                | Self::FemaleLeatherPants
                | Self::TravelingCloak
                | Self::DrapedCloak
                | Self::LeatherBoots
                | Self::ThighHighBoots
                | Self::PlatePauldrons
                | Self::LeatherGloves
                | Self::LeatherBelt
        )
    }
}

/// Genre-agnostic procedural equipment and prop specification.
///
/// Uses a baked neutral-clay `.ahmt` silhouette template (built-in via
/// [`Self::template`] or campaign-supplied via [`Self::template_path`]) and
/// applies parametric scale, per-axis proportions, and PBR materials at runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProceduralGearSpec {
    /// Built-in embedded silhouette template.
    pub template: GearTemplate,
    /// Optional campaign-relative `.ahmt` file overriding [`Self::template`].
    pub template_path: Option<String>,
    /// Deterministic variant seed.
    pub seed: u64,
    /// Number of cached visual variants (`1..=16`).
    pub variant_count: u8,
    /// Uniform scale multiplier (`0.10..=5.0`).
    pub scale: f32,
    /// Per-axis scale multiplier (`0.20..=4.0` per axis).
    pub axis_scale: [f32; 3],
    /// Primary surface material (blade, shield face, helmet shell).
    pub primary: ActorMaterialSpec,
    /// Secondary surface material (grip, shaft, backing).
    pub secondary: ActorMaterialSpec,
    /// Accent/trim surface material (crossguard, rim, hardware).
    pub trim: ActorMaterialSpec,
}

impl Default for ProceduralGearSpec {
    fn default() -> Self {
        Self {
            template: GearTemplate::StraightSword,
            template_path: None,
            seed: 1,
            variant_count: 1,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            primary: ActorMaterialSpec {
                base_color: [0.62, 0.64, 0.68, 1.0],
                roughness: 0.36,
                metallic: 0.78,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
            secondary: ActorMaterialSpec {
                base_color: [0.34, 0.24, 0.16, 1.0],
                roughness: 0.80,
                metallic: 0.05,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
            trim: ActorMaterialSpec {
                base_color: [0.74, 0.62, 0.34, 1.0],
                roughness: 0.38,
                metallic: 0.70,
                emissive: [0.0, 0.0, 0.0, 0.0],
            },
        }
    }
}

impl ProceduralGearSpec {
    /// Validates gear template path, scale bounds, and material slots.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string when any invariant is violated.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(ref path) = self.template_path {
            let trimmed = path.trim();
            if trimmed.is_empty() || !trimmed.to_ascii_lowercase().ends_with(".ahmt") {
                return Err(format!(
                    "gear template_path '{path}' must be a non-empty path ending with .ahmt"
                ));
            }
        }
        check_u8_range("variant_count", self.variant_count, 1, 16)?;
        check_f32_range("scale", self.scale, 0.10, 5.0)?;
        for (idx, axis) in self.axis_scale.iter().enumerate() {
            check_f32_range(&format!("axis_scale[{idx}]"), *axis, 0.20, 4.0)?;
        }
        self.primary.validate("primary")?;
        self.secondary.validate("secondary")?;
        self.trim.validate("trim")?;
        Ok(())
    }
}

/// Unified procedural 3D model specification embedded in `ModelAssetDef`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProceduralModelSpec {
    /// Branching procedural tree with optional leaf-card or sculpted canopy.
    Tree(ProceduralTreeSpec),
    /// Multi-stem procedural shrub with foliage clusters.
    Shrub(ProceduralShrubSpec),
    /// Displaced procedural boulder or rock outcrop.
    Boulder(ProceduralBoulderSpec),
    /// Split-grammar modular building with subterranean foundation skirt.
    Building(ProceduralBuildingSpec),
    /// Articulated procedural character, NPC, or monster.
    Actor(ProceduralActorSpec),
    /// Socketed or ground procedural weapon, shield, headgear, or prop.
    Gear(ProceduralGearSpec),
}

impl ProceduralModelSpec {
    /// Serialized variant names of every procedural model kind.
    pub const KIND_NAMES: [&'static str; 6] =
        ["Actor", "Gear", "Tree", "Shrub", "Boulder", "Building"];

    /// Returns the serialized variant name of this procedural specification.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::{HumanoidTemplate, ProceduralModelSpec};
    ///
    /// let spec = ProceduralModelSpec::humanoid_template(HumanoidTemplate::FemaleRegular);
    /// assert_eq!(spec.kind_name(), "Actor");
    /// ```
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Tree(_) => "Tree",
            Self::Shrub(_) => "Shrub",
            Self::Boulder(_) => "Boulder",
            Self::Building(_) => "Building",
            Self::Actor(_) => "Actor",
            Self::Gear(_) => "Gear",
        }
    }

    /// Creates a biped procedural actor spec using `template`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::{BodyPlan, HumanoidTemplate, ProceduralModelSpec};
    ///
    /// let spec = ProceduralModelSpec::humanoid_template(HumanoidTemplate::MaleBrute);
    /// assert!(matches!(
    ///     spec,
    ///     ProceduralModelSpec::Actor(ref actor)
    ///         if matches!(actor.body_plan, BodyPlan::Biped(ref b) if b.template == HumanoidTemplate::MaleBrute)
    /// ));
    /// ```
    #[must_use]
    pub fn humanoid_template(template: HumanoidTemplate) -> Self {
        Self::Actor(ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                template,
                ..BipedSpec::default()
            }),
            ..ProceduralActorSpec::default()
        })
    }

    /// Creates a default specification for a procedural kind name (`"Actor"`,
    /// `"Tree"`, `"Shrub"`, `"Boulder"`, or `"Building"`).
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::procedural::ProceduralModelSpec;
    ///
    /// assert_eq!(ProceduralModelSpec::default_for_kind("Boulder").map(|s| s.kind_name()), Some("Boulder"));
    /// assert!(ProceduralModelSpec::default_for_kind("Unknown").is_none());
    /// ```
    #[must_use]
    pub fn default_for_kind(kind: &str) -> Option<Self> {
        match kind {
            "Actor" => Some(Self::humanoid_template(HumanoidTemplate::MaleRegular)),
            "Gear" => Some(Self::Gear(ProceduralGearSpec::default())),
            "Tree" => Some(Self::Tree(ProceduralTreeSpec::default())),
            "Shrub" => Some(Self::Shrub(ProceduralShrubSpec::default())),
            "Boulder" => Some(Self::Boulder(ProceduralBoulderSpec::default())),
            "Building" => Some(Self::Building(ProceduralBuildingSpec::default())),
            _ => None,
        }
    }

    /// Validates all fields of the procedural specification.
    ///
    /// # Errors
    ///
    /// Returns a descriptive error string if any parameter is out of range or invalid.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Tree(spec) => spec.validate(),
            Self::Shrub(spec) => spec.validate(),
            Self::Boulder(spec) => spec.validate(),
            Self::Building(spec) => spec.validate(),
            Self::Actor(spec) => spec.validate(),
            Self::Gear(spec) => spec.validate(),
        }
    }

    /// Returns the number of deterministic visual variants (`1` for buildings).
    #[must_use]
    pub const fn variant_count(&self) -> u8 {
        match self {
            Self::Tree(s) => s.variant_count,
            Self::Shrub(s) => s.variant_count,
            Self::Boulder(s) => s.variant_count,
            Self::Building(_) => 1,
            Self::Actor(s) => s.variant_count,
            Self::Gear(s) => s.variant_count,
        }
    }

    /// Returns the base deterministic seed of this specification.
    #[must_use]
    pub const fn base_seed(&self) -> u64 {
        match self {
            Self::Tree(s) => s.seed,
            Self::Shrub(s) => s.seed,
            Self::Boulder(s) => s.seed,
            Self::Building(s) => s.seed,
            Self::Actor(s) => s.seed,
            Self::Gear(s) => s.seed,
        }
    }

    /// Returns the canonical Acrux lowercase `snake_case` bone names for `Actor`
    /// specs, and an empty vector for non-actor specs.
    #[must_use]
    pub fn expected_bone_names(&self) -> Vec<String> {
        let Self::Actor(actor) = self else {
            return Vec::new();
        };
        let mut names = Vec::new();
        match &actor.body_plan {
            BodyPlan::Biped(b) => {
                for name in [
                    "root",
                    "hips",
                    "spine",
                    "chest",
                    "neck",
                    "head",
                    "back",
                    "upper_arm_l",
                    "forearm_l",
                    "hand_l",
                    "upper_arm_r",
                    "forearm_r",
                    "hand_r",
                    "thigh_l",
                    "shin_l",
                    "foot_l",
                    "thigh_r",
                    "shin_r",
                    "foot_r",
                ] {
                    names.push(name.to_string());
                }
                if b.tail_length_ratio > 0.01 {
                    for name in ["tail_01", "tail_02", "tail_03"] {
                        names.push(name.to_string());
                    }
                }
            }
            BodyPlan::MultiLegged(q) => {
                for name in ["root", "hips", "spine", "chest", "neck", "head", "back"] {
                    names.push(name.to_string());
                }
                if q.tail_length_ratio > 0.01 {
                    for name in ["tail_01", "tail_02", "tail_03"] {
                        names.push(name.to_string());
                    }
                }
                for i in 0..q.leg_pairs {
                    for side in ["l", "r"] {
                        names.push(format!("leg_hip_{i}_{side}"));
                        names.push(format!("leg_knee_{i}_{side}"));
                        names.push(format!("leg_foot_{i}_{side}"));
                    }
                }
            }
            BodyPlan::Serpentine(s) => {
                names.push("root".to_string());
                names.push("head".to_string());
                names.push("mouth".to_string());
                for i in 1..=s.segment_count {
                    names.push(format!("body_{i:02}"));
                }
            }
            BodyPlan::Amorphous(a) => {
                names.push("root".to_string());
                names.push("center_mass".to_string());
                if a.has_eye_core {
                    names.push("head".to_string());
                }
                for i in 0..a.tendril_count {
                    names.push(format!("tendril_{i:02}"));
                }
            }
        }
        names
    }

    /// Returns the default equipment socket-to-bone mapping for `Actor` specs,
    /// and an empty [`ModelSockets`] for non-actor specs.
    #[must_use]
    pub fn default_sockets(&self) -> ModelSockets {
        let Self::Actor(actor) = self else {
            return ModelSockets::default();
        };
        match &actor.body_plan {
            BodyPlan::Biped(_) => ModelSockets {
                hand_r: Some("hand_r".to_string()),
                hand_l: Some("hand_l".to_string()),
                head: Some("head".to_string()),
                back: Some("back".to_string()),
                chest: Some("chest".to_string()),
                extra: std::collections::BTreeMap::from([
                    ("back_weapon".to_string(), "back".to_string()),
                    ("shoulders".to_string(), "chest".to_string()),
                    ("hands".to_string(), "hand_r".to_string()),
                    ("waist".to_string(), "hips".to_string()),
                    ("legs".to_string(), "hips".to_string()),
                    ("boots".to_string(), "foot_l".to_string()),
                ]),
            },
            BodyPlan::MultiLegged(_) => ModelSockets {
                hand_r: None,
                hand_l: None,
                head: Some("head".to_string()),
                back: Some("back".to_string()),
                chest: Some("chest".to_string()),
                extra: Default::default(),
            },
            BodyPlan::Serpentine(_) => ModelSockets {
                hand_r: None,
                hand_l: None,
                head: Some("head".to_string()),
                back: Some("body_02".to_string()),
                chest: Some("body_01".to_string()),
                extra: Default::default(),
            },
            BodyPlan::Amorphous(_) => ModelSockets {
                hand_r: None,
                hand_l: None,
                head: Some("center_mass".to_string()),
                back: Some("center_mass".to_string()),
                chest: Some("center_mass".to_string()),
                extra: Default::default(),
            },
        }
    }

    /// Computes the recommended authoritative [`ColliderSpec`] for this model.
    #[must_use]
    pub fn recommended_collider(&self) -> ColliderSpec {
        match self {
            Self::Tree(t) => ColliderSpec::Cylinder {
                radius: t.trunk_radius_m,
                height: (t.height_m * t.branch_start_ratio.max(0.45)).max(1.5),
            },
            Self::Shrub(_) | Self::Gear(_) => ColliderSpec::None,
            Self::Boulder(b) => ColliderSpec::Sphere { radius: b.radius_m },
            Self::Building(b) => ColliderSpec::Cuboid {
                half_extents: [
                    b.footprint_m[0] * 0.5,
                    (b.foundation_height_m + b.wall_height_m + b.roof_height_m) * 0.5,
                    b.footprint_m[1] * 0.5,
                ],
            },
            Self::Actor(actor) => match &actor.body_plan {
                BodyPlan::Biped(b) => {
                    let r = (b.height_m * b.shoulder_width_ratio * 0.78 * b.build_bulk)
                        .clamp(0.22, 0.90);
                    ColliderSpec::Capsule {
                        radius: r,
                        height: (b.height_m - 2.0 * r).max(0.20),
                    }
                }
                BodyPlan::MultiLegged(q) => {
                    let r = (q.body_length_m * 0.35).clamp(0.25, 2.0);
                    ColliderSpec::Capsule {
                        radius: r,
                        height: (q.shoulder_height_m * 1.15 - 2.0 * r).max(0.20),
                    }
                }
                BodyPlan::Serpentine(s) => {
                    let r = (s.body_radius_m * 2.2).clamp(0.25, 2.0);
                    ColliderSpec::Capsule {
                        radius: r,
                        height: (s.body_radius_m * 3.5 - 2.0 * r).max(0.20),
                    }
                }
                BodyPlan::Amorphous(a) => {
                    let r = a.core_radius_m.clamp(0.25, 2.5);
                    ColliderSpec::Capsule {
                        radius: r,
                        height: (a.core_radius_m * a.vertical_squash * 2.0 - 2.0 * r).max(0.20),
                    }
                }
            },
        }
    }

    /// Checks whether an explicit `collider` drifts significantly from
    /// [`Self::recommended_collider`] for procedural `Actor` models.
    ///
    /// Returns `Some(reason)` when an `Actor` capsule drifts more than `35%` in
    /// total height or `45%` in radius, or uses a non-`Capsule` non-`None` shape.
    /// Returns `None` for non-`Actor` models or `ColliderSpec::None`.
    #[must_use]
    pub fn validate_collider(&self, collider: &ColliderSpec) -> Option<String> {
        if !matches!(self, Self::Actor(_)) || matches!(collider, ColliderSpec::None) {
            return None;
        }
        let ColliderSpec::Capsule {
            radius: rec_r,
            height: rec_h,
        } = self.recommended_collider()
        else {
            return None;
        };
        let ColliderSpec::Capsule { radius, height } = *collider else {
            return Some(
                "procedural actor collider should be a Capsule matching the body plan".to_string(),
            );
        };
        let rec_total = rec_h + 2.0 * rec_r;
        let actual_total = height + 2.0 * radius;
        let height_drift = (actual_total - rec_total).abs() / rec_total;
        let radius_drift = (radius - rec_r).abs() / rec_r;
        if height_drift > 0.35 || radius_drift > 0.45 {
            return Some(format!(
                "actor capsule (r={radius:.2}, h={height:.2}, total={actual_total:.2}) drifts from recommended (r={rec_r:.2}, h={rec_h:.2}, total={rec_total:.2})"
            ));
        }
        None
    }
}

fn check_f32_range(name: &str, value: f32, min: f32, max: f32) -> Result<(), String> {
    if !value.is_finite() || value < min || value > max {
        return Err(format!(
            "{name} must be finite and within [{min}, {max}], got {value}"
        ));
    }
    Ok(())
}

fn check_u8_range(name: &str, value: u8, min: u8, max: u8) -> Result<(), String> {
    if value < min || value > max {
        return Err(format!("{name} must be within [{min}, {max}], got {value}"));
    }
    Ok(())
}

fn check_rgba(name: &str, color: [f32; 4]) -> Result<(), String> {
    for (idx, ch) in color.iter().enumerate() {
        if !ch.is_finite() || *ch < 0.0 || *ch > 1.0 {
            return Err(format!(
                "{name}[{idx}] must be finite and within [0.0, 1.0], got {ch}"
            ));
        }
    }
    Ok(())
}

fn check_emissive(name: &str, color: [f32; 4]) -> Result<(), String> {
    for (idx, ch) in color.iter().enumerate() {
        if !ch.is_finite() || *ch < 0.0 {
            return Err(format!("{name}[{idx}] must be finite and >= 0.0, got {ch}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_procedural_model_spec_ron_roundtrip_and_validation_returns_expected() {
        let desert_tree = ProceduralTreeSpec {
            branching: BranchingStyle::Columnar,
            leaf_pattern: LeafCardPattern::PodCluster,
            phototropism: 0.4,
            ..ProceduralTreeSpec::default()
        };

        let scifi_building = ProceduralBuildingSpec {
            massing: BuildingMassing::Compound,
            roof_style: RoofStyle::FlatParapet,
            wall_trim: WallTrimStyle::RibbedPanels,
            window_glow: true,
            ..ProceduralBuildingSpec::default()
        };

        let western_building = ProceduralBuildingSpec {
            massing: BuildingMassing::Rectilinear,
            roof_style: RoofStyle::FalseFront,
            wall_trim: WallTrimStyle::HorizontalSiding,
            ..ProceduralBuildingSpec::default()
        };

        let biped_actor = ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                tail_length_ratio: 0.45,
                ..BipedSpec::default()
            }),
            attachments: vec![
                ActorAttachment::TorsoGarment {
                    length_ratio: 0.7,
                    flare: 0.3,
                    material: MaterialSlot::Secondary,
                },
                ActorAttachment::Pauldrons {
                    scale: 1.2,
                    material: MaterialSlot::Trim,
                },
                ActorAttachment::Cloak {
                    length_ratio: 0.85,
                    width_ratio: 1.0,
                    tatter: 0.2,
                    material: MaterialSlot::Secondary,
                },
                ActorAttachment::Headgear {
                    style: HeadgearStyle::WideBrim,
                    material: MaterialSlot::Trim,
                },
                ActorAttachment::Horns {
                    count: 2,
                    length_m: 0.3,
                    curve: 0.4,
                    material: MaterialSlot::Trim,
                },
                ActorAttachment::DorsalRidge {
                    count: 4,
                    height_m: 0.12,
                    material: MaterialSlot::Trim,
                },
            ],
            ..ProceduralActorSpec::default()
        };

        let multi_actor = ProceduralActorSpec {
            body_plan: BodyPlan::MultiLegged(MultiLeggedSpec {
                leg_pairs: 3,
                gait: QuadrupedGait::TripodInsect,
                ..MultiLeggedSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };

        let serpent_actor = ProceduralActorSpec {
            body_plan: BodyPlan::Serpentine(SerpentineSpec {
                segment_count: 14,
                locomotion: SerpentineLocomotion::Sidewind,
                ..SerpentineSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };

        let amorphous_actor = ProceduralActorSpec {
            body_plan: BodyPlan::Amorphous(AmorphousSpec {
                tendril_count: 5,
                has_eye_core: true,
                hover_height_m: 0.6,
                ..AmorphousSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };

        let bad_tree = ProceduralTreeSpec {
            height_m: 40.0,
            ..ProceduralTreeSpec::default()
        };

        let bad_shrub = ProceduralShrubSpec {
            leaf_pattern: LeafCardPattern::None,
            ..ProceduralShrubSpec::default()
        };

        let bad_boulder = ProceduralBoulderSpec {
            jaggedness: 0.9,
            ..ProceduralBoulderSpec::default()
        };

        let bad_building = ProceduralBuildingSpec {
            stories: 0,
            ..ProceduralBuildingSpec::default()
        };

        let bad_actor = ProceduralActorSpec {
            attachments: vec![
                ActorAttachment::Headgear {
                    style: HeadgearStyle::Helmet,
                    material: MaterialSlot::Primary,
                };
                9
            ],
            ..ProceduralActorSpec::default()
        };

        let bad_biped = ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                head_ratio: 0.25,
                torso_ratio: 0.45,
                leg_ratio: 0.55,
                ..BipedSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };

        let cases = [
            (
                "fantasy_tree",
                ProceduralModelSpec::Tree(ProceduralTreeSpec::default()),
                true,
                0usize,
            ),
            (
                "desert_tree",
                ProceduralModelSpec::Tree(desert_tree),
                true,
                0,
            ),
            (
                "shrub",
                ProceduralModelSpec::Shrub(ProceduralShrubSpec::default()),
                true,
                0,
            ),
            (
                "boulder",
                ProceduralModelSpec::Boulder(ProceduralBoulderSpec::default()),
                true,
                0,
            ),
            (
                "scifi_building",
                ProceduralModelSpec::Building(scifi_building),
                true,
                0,
            ),
            (
                "western_building",
                ProceduralModelSpec::Building(western_building),
                true,
                0,
            ),
            (
                "biped_tailed",
                ProceduralModelSpec::Actor(biped_actor),
                true,
                22,
            ),
            (
                "multi_insect",
                ProceduralModelSpec::Actor(multi_actor),
                true,
                28,
            ),
            (
                "serpent",
                ProceduralModelSpec::Actor(serpent_actor),
                true,
                17,
            ),
            (
                "amorphous",
                ProceduralModelSpec::Actor(amorphous_actor),
                true,
                8,
            ),
            ("bad_tree", ProceduralModelSpec::Tree(bad_tree), false, 0),
            ("bad_shrub", ProceduralModelSpec::Shrub(bad_shrub), false, 0),
            (
                "bad_boulder",
                ProceduralModelSpec::Boulder(bad_boulder),
                false,
                0,
            ),
            (
                "bad_building",
                ProceduralModelSpec::Building(bad_building),
                false,
                0,
            ),
            (
                "bad_actor_attachments",
                ProceduralModelSpec::Actor(bad_actor),
                false,
                0,
            ),
            (
                "bad_biped_ratios",
                ProceduralModelSpec::Actor(bad_biped),
                false,
                0,
            ),
        ];

        for (label, spec, expect_ok, expected_bones) in cases {
            assert_eq!(spec.validate().is_ok(), expect_ok, "case {label}");
            let Ok(encoded) = ron::to_string(&spec) else {
                panic!("RON encode failed for {label}");
            };
            let Ok(decoded) = ron::from_str::<ProceduralModelSpec>(&encoded) else {
                panic!("RON decode failed for {label}");
            };
            assert_eq!(decoded, spec, "RON roundtrip mismatch for {label}");
            if expect_ok {
                assert_eq!(
                    spec.expected_bone_names().len(),
                    expected_bones,
                    "bone count mismatch for {label}"
                );
                assert!(
                    spec.recommended_collider().has_valid_dimensions(),
                    "invalid recommended collider for {label}"
                );
            }
        }

        // Verify default biped recommended collider and drift checks.
        let default_actor = ProceduralModelSpec::Actor(ProceduralActorSpec::default());
        let rec = default_actor.recommended_collider();
        assert!(default_actor.validate_collider(&rec).is_none());
        assert!(
            default_actor
                .validate_collider(&ColliderSpec::None)
                .is_none()
        );
        assert!(
            default_actor
                .validate_collider(&ColliderSpec::Capsule {
                    radius: 0.35,
                    height: 2.8,
                })
                .is_some()
        );
        assert!(
            default_actor
                .validate_collider(&ColliderSpec::Capsule {
                    radius: 0.85,
                    height: 1.1,
                })
                .is_some()
        );
        assert!(
            default_actor
                .validate_collider(&ColliderSpec::Sphere { radius: 0.5 })
                .is_some()
        );
        assert_eq!(
            ProceduralModelSpec::Shrub(ProceduralShrubSpec::default()).recommended_collider(),
            ColliderSpec::None
        );
    }
}
