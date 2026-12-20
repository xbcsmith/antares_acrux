# Unified Procedural Object Engine and Shared WESL Wind Implementation Plan

## Overview

This plan specifies a six-phase implementation of a unified, genre-agnostic,
pure-Rust procedural 3D object engine (Pattern A) covering outdoor terrain,
grass, trees, shrubs, boulders, buildings, and articulated characters/monsters
(`Actor`), symmetrical `WindConfig`, `GrassConfig`, `TreeConfig`, and
`BuildingConfig` outdoor area sections, and a shared Bevy `0.20.1` WESL wind
library (`crates/acrux-client/assets/shaders/wind_common.wesl`) across
`acrux-domain`, `acrux-terrain`, `acrux-sim`, `acrux-client`, `acrux-sdk`,
`data/test_campaign`, and the Diataxis documentation tree in `docs/`.

| Architectural Decision                        | Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Generalized objects, campaign-authored traits | Engine defines structural categories (`Tree`, `Shrub`, `Boulder`, `Building`, `Actor`, `Grass`) with setting-neutral geometric, anatomical, and PBR traits in `data/models.ron` (`ProceduralModelSpec`) and `data/areas/*.ron` (`WindConfig`, `GrassConfig`, `TreeConfig`, `BuildingConfig`). Zero hardcoded genre/species/class enums and no separate `procedural_types.ron` catalog file.                                                                                                                                                                                                                                                                                                                                             |
| Minimal Stronghold customization              | Retain Stronghold mechanics and `StaffRole`; replace `StrongholdKind` enum with required `pub kind: ContentId` on `StrongholdDefinition` (for example `"keep"`, `"sietch"`, `"citadel"`, `"ranch"`). `StaffRole` customization is deferred.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Zero backward-compatibility shims             | Per `AGENTS.md` Rule 5, `OutdoorGeneratorConfig` requires explicit `wind`, `grass`, `trees`, `buildings`, and `sky` fields (removing `#[serde(default)]` from `grass` and `sky`); `GrassConfig` removes `wind_strength`, `wind_speed`, and `#[serde(default)]`; `ScatterRule::model_id` is replaced with required `variants: Vec<ScatterVariant>`; `StrongholdDefinition::kind` removes `#[serde(default)]`.                                                                                                                                                                                                                                                                                                                            |
| `.glb` overrides procedural per model         | `ModelAssetDef` declares `glb_path: String` (`#[serde(default)]`), `procedural: Option<ProceduralModelSpec>` (`#[serde(default)]`), or both. Non-empty `glb_path.trim()` always takes precedence over `procedural` without changing area, scatter, or stronghold references.                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Connected skeleton wind & world weathering    | Procedural `Tree` and `Shrub` surfaces (`PrimaryBody` + `Foliage`) bind `FoliageWindMaterial` (`foliage_wind.wesl` importing `acrux_client::wind_common`) for connected wind sway; `Building` surfaces bind `BuildingWeatheringMaterial` (`building_weathering.wesl`) for world-space ground moss/sand/grime and snow; `Actor` surfaces (`ActorPrimary`, `ActorSecondary`, `ActorTrim`) bind `ActorSurfaceMaterial` (`actor_surface.wesl` importing `acrux_client::wind_common`) for cloak/hem/tendril wind ripple and lower-boot/hem ground weathering; `Boulder` binds `StandardMaterial`.                                                                                                                                            |
| Anti-pitfall character & monster craft        | Eliminates floating boxes, cracked joints, and genre lock-in via 4 parametric `BodyPlan` skeletons (`Biped`, `MultiLegged`, `Serpentine`, `Amorphous`), elliptical `push_parallel_transport_loft` limbs with hemisphere joint caps, 6 `ActorAttachment` types (`TorsoGarment`, `Pauldrons`, `Cloak`, `Headgear`, `Horns`, `DorsalRidge`), Acrux lowercase `snake_case` bone names (`"root"`, `"hips"`, `"spine"`, `"chest"`, `"neck"`, `"head"`, `"back"`, `"hand_l"`, `"hand_r"`) compatible with `sync_avatar_equipment_sockets`, a pure-Rust `actor_pose` solver driving all 10 `AnimationAction`s from `AvatarAnimationState` in both client and SDK preview, grounded contact shadow discs, and exclusion from `Occluder` cutaway. |
| Anti-pitfall tree craft (`bevy_flora` rules)  | Eliminates stick-figure, lollipop, twisted-UV, floating-leaf, and black-underside artifacts via Da Vinci area conservation (`r_p^2 = sum r_c^2`) + sunken quadratic root flare + embedded branch collars, Parallel Transport (Bishop) spline frames, golden-angle phyllotaxis (`2.3999632 rad`) + iterative `phototropism`/`gravity_droop` growth, `18..=45` twig-anchored sub-clusters with 4-card dual-camera pitch (or `SculptedBlob` icospheres), 100% spherical sub-cluster/crown normals with `cull_mode: None` + `double_sided: false`, and RGB-dilated sprig atlas + sun translucency.                                                                                                                                          |
| Anti-pitfall building & site craft            | Eliminates monolithic boxes, floating downhill corners, Z-fighting roofs, and grass/trees clipping indoors via `bay_width_m` modular split-grammar bays (corners, story ledges, recessed doors/windows, per-bay variation), `LShape` + stepped wing ridges, continuous 3D-noise `ruin_factor` (`0.0..=1.0`) across all massings, subterranean `-foundation_skirt_m` slope plinths, world-space WESL ground weathering, and `BuildingSiteFootprint` interior clearing + `0.15..1.35 m` foundation-edge grass overgrowth (`foundation_overgrowth`).                                                                                                                                                                                       |
| Terrain & grass cohesion (`acrux-terrain`)    | Keeps our native Bevy-free `acrux-terrain` + `TerrainRenderPlugin` stack (zero external terrain crates) and adds `TerrainNoiseConfig::{terrace_steps, cliff_slope_deg}` (stepped mesas/canyons + authored cliff transitions), `site_pad_mask` building-footprint splat dirt painting, multi-layer `GrassConfig::layers: Vec<GrassLayerConfig>` (`moisture_range`, `ground_color_blend`, `wind_stiffness`), zero-overhead per-instance terrain albedo in `GrassInstanceGpu::ground_color` (`@location(13)`, replacing 12-byte `_pad` at the same `48`-byte stride) for bottom-35% root blending, and upward-bent grass normals with back-face normal inversion removed from `grass_instanced.wgsl`.                                      |
| Single procedural example & starter templates | `data/test_campaign` remains the sole example campaign (`39` model defs: `28` procedural outdoor/building/actor models + `11` `.glb` fixtures, with `hero_knight` keeping `hero_knight.glb` plus `procedural: Some(Actor(...))` as a live `.glb`-override actor showcase), and `acrux-sdk` starter campaign templates (`crates/acrux-sdk/templates/{models.ron,area.ron}` and `scaffold.rs`) are 100% procedural with zero generated `.glb` files (`hero` and `villager` as procedural `Actor(Biped)`, `boulder`, and `oak_tree` scatter); custom `.glb` override workflows are documented in `docs/how-to/author_procedural_objects_and_glb_overrides.md`.                                                                             |
| Authoritative explicit `ColliderSpec`         | `ModelAssetDef::collider` remains authoritative across physics, `Occluder`, and NavMesh baking (`ColliderSpec::None` always means no collider; no `Auto` variant). `acrux-sdk` provides an `"Apply Recommended Collider"` button in `models_tab.rs`, emits `Severity::Warning` (`MissingProceduralCollider`) when a procedural `Tree`, `Boulder`, `Building`, or `Actor` has `collider: None`, and emits `ProceduralColliderMismatch` (`Severity::Warning`) when an `Actor` capsule drifts `> 35%` in height or `> 45%` in radius from `recommended_collider()`.                                                                                                                                                                        |
| Headless, NavMesh, and Bevy ECS parity        | `acrux-terrain::procgen` is Bevy-free (`bevy_math` + `rand_chacha::ChaCha8Rng`). Client systems group resources into `#[derive(SystemParam)]` bundles (`OutdoorEnvironmentParams`, `ModelVisualParams`) staying within Bevy's 16-parameter system limit and short-circuiting cleanly when `RenderApp` resources (`Assets<StandardMaterial>`, `Assets<FoliageWindMaterial>`, `Assets<Image>`) are absent in `headless_app`.                                                                                                                                                                                                                                                                                                              |

## Current State Analysis

### Existing Infrastructure

| Subsystem                      | Location                                                                                                                                                                                                                                                                                                                                                   | Current Behavior                                                                                                                                                                                                                                                                                  |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Model registry                 | [models.rs](../../crates/acrux-domain/src/models.rs#L309-L466)                                                                                                                                                                                                                                                                                             | `ModelAssetDef` requires non-empty `.glb` `glb_path`; defines `ColliderSpec`, normalization (`scale`, `axis_scale`, `y_offset`, `yaw_offset_deg`), `sockets`, and `animations`.                                                                                                                   |
| Area outdoor config            | [areas.rs](../../crates/acrux-domain/src/areas.rs#L184-L319)                                                                                                                                                                                                                                                                                               | `ScatterRule` maps single `model_id`; `GrassConfig` owns `wind_strength` and `wind_speed`; `OutdoorGeneratorConfig` marks `grass` and `sky` with `#[serde(default)]` and lacks `wind`, `trees`, and `buildings`.                                                                                  |
| Stronghold definition          | [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs#L36-L45), [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs#L403-L406)                                                                                                                                                                                                               | Hardcoded `StrongholdKind { Keep, Guildhall, Bastion }` with `#[serde(default)]`; test RON fixtures in `acrux-domain`, `acrux-sdk`, and `acrux-sim` omit `kind`.                                                                                                                                  |
| Poisson scatter engine         | [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L19-L162)                                                                                                                                                                                                                                                                                           | Deterministic Bridson sampling per `ChunkCoord` via `ChaCha8Rng` respecting `TerrainStamp` exclusions; emits single `rule.model_id` without `variant_seed`.                                                                                                                                       |
| Outdoor chunk streaming        | [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L67-L123), [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L276-L425)                                                                                                                                                                                              | `stream_terrain_chunks` (9 system params) spawns `TerrainChunkEntity`, `TerrainGrassEntity`, and `TerrainScatterProp` via `glb_cache.load_scene` + `attach_glb_model`.                                                                                                                            |
| Area & stronghold spawners     | [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L166-L213), [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L286-L590), [stronghold.rs](../../crates/acrux-client/src/stronghold.rs#L47-L218)                                                                                                                                  | `sync_active_area` (12 system params), `spawn_area_actor`, and `sync_buildings` attach `.glb` scenes directly; `DungeonWfc` disables `grass_wind.enabled`.                                                                                                                                        |
| Avatar rigs & animation clips  | [gltf_avatar.rs](../../crates/acrux-client/src/gltf_avatar.rs#L174-L250), [systems.rs](../../crates/acrux-client/src/gltf_avatar/systems.rs#L48-L249), [party.rs](../../crates/acrux-client/src/party.rs#L110-L190), [actors.rs](../../crates/acrux-client/src/actors.rs#L69-L119), [combat_anim.rs](../../crates/acrux-client/src/combat_anim.rs#L1-L180) | `AvatarAnimationState` already drives all 10 `AnimationAction`s across party, ambient actors, and combat poses; `AvatarRig` assumes a `.glb` `AnimationPlayer`; `sync_avatar_equipment_sockets` matches lowercase `snake_case` bone `Name`s (`hand_r`, `hand_l`, `head`, `back`, `chest`).        |
| Isometric occluder cutaway     | [cutaway.rs](../../crates/acrux-client/src/camera/cutaway.rs#L113-L226)                                                                                                                                                                                                                                                                                    | `update_cutaway` fades `MeshMaterial3d<StandardMaterial>` descendants of `Occluder` entities between camera and party in `CameraMode::Isometric`.                                                                                                                                                 |
| Pause freeze state             | [state.rs](../../crates/acrux-client/src/screens/state.rs#L447-L450), [party.rs](../../crates/acrux-client/src/party.rs#L663-L672)                                                                                                                                                                                                                         | `ScreenState::time_frozen()` freezes world simulation when `Screen::Pause` or `Screen::Title` is in the screen stack.                                                                                                                                                                             |
| Instanced grass & WESL shaders | [grass.rs](../../crates/acrux-client/src/grass.rs#L38-L307), [pipeline.rs](../../crates/acrux-client/src/grass/pipeline.rs#L56-L309), [grass_instanced.wgsl](../../crates/acrux-client/assets/shaders/grass_instanced.wgsl#L10-L194), [terrain_material.rs](../../crates/acrux-client/src/terrain_material.rs#L18-L242)                                    | `Shader::from_wesl` registers `"embedded://acrux_client/<name>.wesl"`; `GrassInstanceGpu` has 12 unused `_pad` bytes; `grass_instanced.wgsl#L153` flips back-facing normals (`select(-in.world_normal, ...)`) and reads `globals.time`; `TerrainSplatUniform` hardcodes `36 deg` cliff threshold. |
| Headless & NavMesh             | [headless.rs](../../crates/acrux-client/src/headless.rs#L90-L115), [validation_nav_geometry.rs](../../crates/acrux-sdk/src/validation_nav_geometry.rs#L41-L144)                                                                                                                                                                                            | `headless_app` includes `AssetPlugin` and `MeshPlugin` (`AssetServer` and `Assets<Mesh>` exist) without `RenderApp` (`Assets<Image>` and `Assets<*Material>` are absent). NavMesh bakes strictly from `ColliderSpec`.                                                                             |
| SDK schema, preview & builder  | [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L372-L705), [mod.rs](../../crates/acrux-sdk/src/editor/schema/mod.rs#L276-L368), [preview.rs](../../crates/acrux-sdk/src/editor/preview.rs#L102-L355), [models_tab.rs](../../crates/acrux-sdk/src/gui/models_tab.rs#L27-L190), [area.ron](../../crates/acrux-sdk/templates/area.ron#L5-L26)   | `world.rs` is `925` lines; `assert_covered` enforces 100% form-field parity for every struct field on `ModelAssetDef` and `AreaDefinition`; `MeshLibrary` caches solely by `glb_path`; `templates/area.ron` omits `grass` and `sky`.                                                              |
| Test campaign & `.glb` builder | [models.ron](../../data/test_campaign/data/models.ron#L320-L499), [outdoor_meadow.ron](../../data/test_campaign/data/areas/outdoor_meadow.ron#L72-L180), [glb_builder.rs](../../crates/acrux-sdk/src/glb_builder.rs#L312-L523), [glb_builder_tests.rs](../../crates/acrux-sdk/tests/glb_builder_tests.rs#L92-L106)                                         | `33` `.glb` fixtures (`10` rigged + `23` static); outdoor trees, boulders, shrubs, ruin pillars, and `9` stronghold keep tiers are flat-colored `.glb` boxes.                                                                                                                                     |

### Identified Issues

1. **Genre-locked types and single grass geometry**: `StrongholdKind` and the
   fixed 15-blade curved grass patch prevent authoring Sci-Fi, Desert/Dune, Wild
   West, or Modern campaigns directly in RON.
2. **Mandatory `.glb` files per model**: `ModelDatabase::validate_definition`,
   `Validator::validate_models`, `models_tab.rs`, and `MeshLibrary` reject empty
   `glb_path` entries and cannot synthesize or preview procedural meshes.
3. **Asymmetrical outdoor configs and unpaused wind clock**:
   `OutdoorGeneratorConfig` lacks `WindConfig`, `TreeConfig`, and
   `BuildingConfig`, `GrassConfig` owns wind parameters, and
   `grass_instanced.wgsl` uses `globals.time` (ignoring
   `ScreenState::time_frozen()`).
4. **Single-model scatter rules**: `ScatterRule` cannot select weighted model
   variants or emit deterministic per-instance `variant_seed` values.
5. **Duplicated `.glb` visual attachment and ECS parameter pressure**:
   `terrain_render.rs`, `area_loader.rs` (already 12 system params), and
   `stronghold.rs` duplicate `.glb` attachment without a unified `SystemParam`
   visual spawner.
6. **Documentation gaps**: `docs/reference/` and procedural authoring
   `docs/how-to/` guides do not yet exist for RON procedural object and wind
   schemas.

## Implementation Phases

### Phase 1: Generalized Procedural Model Specs, Model Source, Shared Mesh Core, and Weighted Scatter

#### 1.1 Foundation Work

1. Create `crates/acrux-domain/src/procedural.rs` and export
   `pub mod procedural;` from [lib.rs](../../crates/acrux-domain/src/lib.rs)
   with `///` doc comments and runnable doctests on every public item:

   | Unit Enum               | Variants (`#[default]` first; derives `Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize`)          |
   | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
   | `ProceduralSurfaceKind` | `PrimaryBody`, `Foliage`, `StructuralWall`, `Trim`, `Roof`, `Foundation`, `Metal`, `Glazing`, `ActorPrimary`, `ActorSecondary`, `ActorTrim` |
   | `BranchingStyle`        | `Spreading`, `TieredConical`, `Columnar`, `Weeping`, `BareSkeletal`                                                                         |
   | `LeafCardPattern`       | `BroadCluster`, `NeedleSpray`, `SerratedSprig`, `HangingCurtain`, `PodCluster`, `SculptedBlob`, `None`                                      |
   | `GroundcoverShape`      | `CurvedBlade`, `BroadFrond`, `SpikyTuft`, `StalkBulb`, `TallReed`                                                                           |
   | `BuildingMassing`       | `Rectilinear`, `LShape`, `Tower`, `Compound`, `Colonnade`                                                                                   |
   | `RoofStyle`             | `Gabled`, `Hipped`, `FlatParapet`, `Crenellated`, `FalseFront`, `Dome`, `Open`                                                              |
   | `WallTrimStyle`         | `None`, `TimberFrame`, `CornerQuoins`, `RibbedPanels`, `HorizontalSiding`                                                                   |
   | `QuadrupedGait`         | `Trot`, `Gallop`, `TripodInsect`, `WaveArachnid`                                                                                            |
   | `SerpentineLocomotion`  | `LateralUndulation`, `Sidewind`, `CoiledHover`                                                                                              |
   | `HeadgearStyle`         | `Helmet`, `Hood`, `PointedHat`, `WideBrim`, `Crown`, `Visor`                                                                                |
   | `MaterialSlot`          | `Primary`, `Secondary`, `Trim`                                                                                                              |

   - Define spec structs deriving `Debug`, `Clone`, `PartialEq`, `Serialize`,
     and `Deserialize` and implementing `Default` with zero `#[serde(default)]`
     field attributes:

   | Struct                   | Field                                                 | Type                                | Valid Range / Invariant                                                                                 | `Default` Value                                         |
   | ------------------------ | ----------------------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
   | `ProceduralTreeSpec`     | `branching`                                           | `BranchingStyle`                    | Any variant                                                                                             | `BranchingStyle::Spreading`                             |
   | `ProceduralTreeSpec`     | `leaf_pattern`                                        | `LeafCardPattern`                   | Any variant                                                                                             | `LeafCardPattern::BroadCluster`                         |
   | `ProceduralTreeSpec`     | `seed`                                                | `u64`                               | Any `u64`                                                                                               | `1`                                                     |
   | `ProceduralTreeSpec`     | `variant_count`                                       | `u8`                                | `1..=16`                                                                                                | `4`                                                     |
   | `ProceduralTreeSpec`     | `height_m`                                            | `f32`                               | Finite, `1.0..=30.0`                                                                                    | `7.5`                                                   |
   | `ProceduralTreeSpec`     | `trunk_radius_m`                                      | `f32`                               | Finite, `0.05..=3.0`                                                                                    | `0.38`                                                  |
   | `ProceduralTreeSpec`     | `crown_radius_m`                                      | `f32`                               | Finite, `0.4..=15.0`                                                                                    | `3.2`                                                   |
   | `ProceduralTreeSpec`     | `branch_start_ratio`                                  | `f32`                               | Finite, `0.15..=0.85`                                                                                   | `0.38`                                                  |
   | `ProceduralTreeSpec`     | `branch_angle_deg`                                    | `f32`                               | Finite, `10.0..=85.0`                                                                                   | `42.0`                                                  |
   | `ProceduralTreeSpec`     | `branch_levels`                                       | `u8`                                | `1..=4`                                                                                                 | `3`                                                     |
   | `ProceduralTreeSpec`     | `trunk_twist`                                         | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.20`                                                  |
   | `ProceduralTreeSpec`     | `root_flare`                                          | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.45`                                                  |
   | `ProceduralTreeSpec`     | `phototropism`                                        | `f32`                               | Finite, `-0.5..=1.0`                                                                                    | `0.22`                                                  |
   | `ProceduralTreeSpec`     | `gravity_droop`                                       | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.18`                                                  |
   | `ProceduralTreeSpec`     | `foliage_density`                                     | `f32`                               | Finite, `0.0..=2.0`                                                                                     | `1.0`                                                   |
   | `ProceduralTreeSpec`     | `body_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.34, 0.25, 0.17, 1.0]`                               |
   | `ProceduralTreeSpec`     | `body_accent_color`                                   | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.24, 0.18, 0.13, 1.0]`                               |
   | `ProceduralTreeSpec`     | `foliage_color`                                       | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.20, 0.44, 0.16, 1.0]`                               |
   | `ProceduralTreeSpec`     | `foliage_tip_color`                                   | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.34, 0.58, 0.22, 1.0]`                               |
   | `ProceduralTreeSpec`     | `foliage_emissive`                                    | `[f32; 4]`                          | Finite `>= 0.0` channels                                                                                | `[0.0, 0.0, 0.0, 0.0]`                                  |
   | `ProceduralTreeSpec`     | `body_roughness`                                      | `f32`                               | Finite, `0.04..=1.0`                                                                                    | `0.90`                                                  |
   | `ProceduralTreeSpec`     | `body_metallic`                                       | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ProceduralShrubSpec`    | `leaf_pattern`                                        | `LeafCardPattern`                   | Not `LeafCardPattern::None`                                                                             | `LeafCardPattern::BroadCluster`                         |
   | `ProceduralShrubSpec`    | `seed`                                                | `u64`                               | Any `u64`                                                                                               | `1`                                                     |
   | `ProceduralShrubSpec`    | `variant_count`                                       | `u8`                                | `1..=16`                                                                                                | `4`                                                     |
   | `ProceduralShrubSpec`    | `radius_m`                                            | `f32`                               | Finite, `0.2..=4.0`                                                                                     | `0.75`                                                  |
   | `ProceduralShrubSpec`    | `height_m`                                            | `f32`                               | Finite, `0.2..=4.0`                                                                                     | `0.85`                                                  |
   | `ProceduralShrubSpec`    | `stem_count`                                          | `u8`                                | `1..=12`                                                                                                | `5`                                                     |
   | `ProceduralShrubSpec`    | `foliage_color`                                       | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.22, 0.48, 0.18, 1.0]`                               |
   | `ProceduralShrubSpec`    | `stem_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.30, 0.22, 0.15, 1.0]`                               |
   | `ProceduralShrubSpec`    | `emissive_color`                                      | `[f32; 4]`                          | Finite `>= 0.0` channels                                                                                | `[0.0, 0.0, 0.0, 0.0]`                                  |
   | `ProceduralBoulderSpec`  | `seed`                                                | `u64`                               | Any `u64`                                                                                               | `1`                                                     |
   | `ProceduralBoulderSpec`  | `variant_count`                                       | `u8`                                | `1..=16`                                                                                                | `4`                                                     |
   | `ProceduralBoulderSpec`  | `radius_m`                                            | `f32`                               | Finite, `0.15..=12.0`                                                                                   | `0.85`                                                  |
   | `ProceduralBoulderSpec`  | `vertical_squash`                                     | `f32`                               | Finite, `0.25..=2.5`                                                                                    | `0.72`                                                  |
   | `ProceduralBoulderSpec`  | `jaggedness`                                          | `f32`                               | Finite, `0.0..=0.65`                                                                                    | `0.22`                                                  |
   | `ProceduralBoulderSpec`  | `facet_sharpness`                                     | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.45`                                                  |
   | `ProceduralBoulderSpec`  | `base_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.46, 0.45, 0.43, 1.0]`                               |
   | `ProceduralBoulderSpec`  | `top_accent_color`                                    | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.28, 0.44, 0.22, 1.0]`                               |
   | `ProceduralBoulderSpec`  | `top_accent_coverage`                                 | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.35`                                                  |
   | `ProceduralBoulderSpec`  | `roughness`                                           | `f32`                               | Finite, `0.04..=1.0`                                                                                    | `0.88`                                                  |
   | `ProceduralBoulderSpec`  | `metallic`                                            | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ProceduralBoulderSpec`  | `emissive_color`                                      | `[f32; 4]`                          | Finite `>= 0.0` channels                                                                                | `[0.0, 0.0, 0.0, 0.0]`                                  |
   | `ProceduralBuildingSpec` | `massing`                                             | `BuildingMassing`                   | Any variant                                                                                             | `BuildingMassing::Rectilinear`                          |
   | `ProceduralBuildingSpec` | `roof_style`                                          | `RoofStyle`                         | Any variant                                                                                             | `RoofStyle::Gabled`                                     |
   | `ProceduralBuildingSpec` | `wall_trim`                                           | `WallTrimStyle`                     | Any variant                                                                                             | `WallTrimStyle::TimberFrame`                            |
   | `ProceduralBuildingSpec` | `seed`                                                | `u64`                               | Any `u64`                                                                                               | `1`                                                     |
   | `ProceduralBuildingSpec` | `footprint_m`                                         | `[f32; 2]`                          | Both finite, `0.5..=40.0`                                                                               | `[4.0, 4.0]`                                            |
   | `ProceduralBuildingSpec` | `bay_width_m`                                         | `f32`                               | Finite, `1.0..=8.0`                                                                                     | `2.5`                                                   |
   | `ProceduralBuildingSpec` | `wall_height_m`                                       | `f32`                               | Finite, `0.4..=30.0`                                                                                    | `3.0`                                                   |
   | `ProceduralBuildingSpec` | `roof_height_m`                                       | `f32`                               | Finite, `0.0..=15.0`                                                                                    | `1.4`                                                   |
   | `ProceduralBuildingSpec` | `stories`                                             | `u8`                                | `1..=6`                                                                                                 | `1`                                                     |
   | `ProceduralBuildingSpec` | `foundation_height_m`                                 | `f32`                               | Finite, `0.0..=3.0`                                                                                     | `0.30`                                                  |
   | `ProceduralBuildingSpec` | `foundation_skirt_m`                                  | `f32`                               | Finite, `0.2..=4.0`                                                                                     | `1.20`                                                  |
   | `ProceduralBuildingSpec` | `ruin_factor`                                         | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ProceduralBuildingSpec` | `eave_overhang_m`                                     | `f32`                               | Finite, `0.0..=1.5`                                                                                     | `0.25`                                                  |
   | `ProceduralBuildingSpec` | `has_door`                                            | `bool`                              | Any `bool`                                                                                              | `true`                                                  |
   | `ProceduralBuildingSpec` | `window_rows`                                         | `u8`                                | `0..=6`                                                                                                 | `1`                                                     |
   | `ProceduralBuildingSpec` | `window_cols`                                         | `u8`                                | `0..=8`                                                                                                 | `2`                                                     |
   | `ProceduralBuildingSpec` | `has_chimney_or_vent`                                 | `bool`                              | Any `bool`                                                                                              | `false`                                                 |
   | `ProceduralBuildingSpec` | `window_glow`                                         | `bool`                              | Any `bool`                                                                                              | `false`                                                 |
   | `ProceduralBuildingSpec` | `wall_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.62, 0.56, 0.46, 1.0]`                               |
   | `ProceduralBuildingSpec` | `trim_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.32, 0.23, 0.15, 1.0]`                               |
   | `ProceduralBuildingSpec` | `roof_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.38, 0.24, 0.18, 1.0]`                               |
   | `ProceduralBuildingSpec` | `foundation_color`                                    | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.44, 0.43, 0.41, 1.0]`                               |
   | `ProceduralBuildingSpec` | `metal_color`                                         | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.30, 0.31, 0.33, 1.0]`                               |
   | `ProceduralBuildingSpec` | `window_emissive`                                     | `[f32; 4]`                          | Finite `>= 0.0` channels                                                                                | `[0.95, 0.72, 0.34, 1.0]`                               |
   | `ProceduralBuildingSpec` | `wall_roughness`                                      | `f32`                               | Finite, `0.04..=1.0`                                                                                    | `0.86`                                                  |
   | `ProceduralBuildingSpec` | `wall_metallic`                                       | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ProceduralBuildingSpec` | `roof_roughness`                                      | `f32`                               | Finite, `0.04..=1.0`                                                                                    | `0.80`                                                  |
   | `ProceduralBuildingSpec` | `roof_metallic`                                       | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ActorMaterialSpec`      | `base_color`                                          | `[f32; 4]`                          | Finite `0.0..=1.0` channels                                                                             | `[0.55, 0.50, 0.45, 1.0]`                               |
   | `ActorMaterialSpec`      | `roughness`                                           | `f32`                               | Finite, `0.04..=1.0`                                                                                    | `0.78`                                                  |
   | `ActorMaterialSpec`      | `metallic`                                            | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.0`                                                   |
   | `ActorMaterialSpec`      | `emissive`                                            | `[f32; 4]`                          | Finite `>= 0.0` channels                                                                                | `[0.0, 0.0, 0.0, 0.0]`                                  |
   | `BipedSpec`              | `height_m`                                            | `f32`                               | Finite, `0.40..=4.50`                                                                                   | `1.80`                                                  |
   | `BipedSpec`              | `head_ratio`, `torso_ratio`, `leg_ratio`              | `f32` x 3                           | `0.08..=0.25`, `0.22..=0.45`, `0.30..=0.58`; sum `<= 1.15`                                              | `0.13`, `0.32`, `0.48`                                  |
   | `BipedSpec`              | `shoulder_width_ratio`, `hip_width_ratio`             | `f32` x 2                           | `0.14..=0.45`, `0.10..=0.35`                                                                            | `0.25`, `0.17`                                          |
   | `BipedSpec`              | `arm_length_ratio`, `build_bulk`                      | `f32` x 2                           | `0.25..=0.55`, `0.50..=2.20`                                                                            | `0.42`, `1.0`                                           |
   | `BipedSpec`              | `posture_hunch_deg`, `tail_length_ratio`              | `f32` x 2                           | `-15.0..=45.0`, `0.0..=1.20`                                                                            | `0.0`, `0.0`                                            |
   | `MultiLeggedSpec`        | `body_length_m`, `shoulder_height_m`, `body_radius_m` | `f32` x 3                           | `0.30..=6.0`, `0.15..=3.5`, `0.08..=1.5`                                                                | `1.35`, `0.85`, `0.26`                                  |
   | `MultiLeggedSpec`        | `leg_pairs`, `neck_length_ratio`, `head_scale`        | `u8`, `f32`, `f32`                  | `2..=4`, `0.05..=0.80`, `0.40..=2.0`                                                                    | `2`, `0.28`, `1.0`                                      |
   | `MultiLeggedSpec`        | `tail_length_ratio`, `gait`                           | `f32`, `QuadrupedGait`              | `0.0..=1.50`, any variant                                                                               | `0.45`, `QuadrupedGait::Trot`                           |
   | `SerpentineSpec`         | `total_length_m`, `body_radius_m`, `taper_power`      | `f32` x 3                           | `0.60..=14.0`, `0.05..=1.20`, `0.30..=2.50`                                                             | `3.60`, `0.22`, `1.10`                                  |
   | `SerpentineSpec`         | `segment_count`, `head_scale`, `locomotion`           | `u8`, `f32`, `SerpentineLocomotion` | `12..=24`, `0.60..=2.50`, any variant                                                                   | `16`, `1.25`, `SerpentineLocomotion::LateralUndulation` |
   | `AmorphousSpec`          | `core_radius_m`, `vertical_squash`, `noise_amplitude` | `f32` x 3                           | `0.20..=3.0`, `0.35..=2.0`, `0.0..=0.50`                                                                | `0.65`, `0.80`, `0.18`                                  |
   | `AmorphousSpec`          | `tendril_count`, `has_eye_core`, `hover_height_m`     | `u8`, `bool`, `f32`                 | `0..=8`, any `bool`, `0.0..=2.0`                                                                        | `4`, `true`, `0.0`                                      |
   | `ProceduralActorSpec`    | `body_plan`                                           | `BodyPlan`                          | `Biped` / `MultiLegged` / `Serpentine` / `Amorphous`                                                    | `BodyPlan::Biped(BipedSpec::default())`                 |
   | `ProceduralActorSpec`    | `seed`, `variant_count`                               | `u64`, `u8`                         | Any `u64`, `1..=16`                                                                                     | `1`, `4`                                                |
   | `ProceduralActorSpec`    | `primary`, `secondary`, `trim`                        | `ActorMaterialSpec` x 3             | Valid `ActorMaterialSpec`                                                                               | Skin/cloth/accent defaults                              |
   | `ProceduralActorSpec`    | `attachments`                                         | `Vec<ActorAttachment>`              | `len <= 8`; valid sub-fields (`TorsoGarment`, `Pauldrons`, `Cloak`, `Headgear`, `Horns`, `DorsalRidge`) | `Vec::new()`                                            |
   | `ProceduralActorSpec`    | `ground_weathering`                                   | `f32`                               | Finite, `0.0..=1.0`                                                                                     | `0.25`                                                  |

   - Define `ProceduralModelSpec` (`Tree(ProceduralTreeSpec)`,
     `Shrub(ProceduralShrubSpec)`, `Boulder(ProceduralBoulderSpec)`,
     `Building(ProceduralBuildingSpec)`, `Actor(ProceduralActorSpec)`) exposing
     `validate(&self) -> Result<(), String>`, `variant_count(&self) -> u8` (`1`
     for `Building`), `base_seed(&self) -> u64`,
     `expected_bone_names(&self) -> Vec<String>` (empty for non-`Actor`; Acrux
     lowercase `snake_case` bone names for `Actor`),
     `default_sockets(&self) -> ModelSockets`,
     `validate_collider(&self, collider: &ColliderSpec) -> Option<String>`
     (warns when an `Actor` `Capsule` drifts `> 35%` in total height or `> 45%`
     in radius from `recommended_collider()`), and
     `recommended_collider(&self) -> ColliderSpec`:

   | Variant              | `recommended_collider(&self)` Formula                                                                                                                        | Rationale                                                                                         |
   | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
   | `Tree(t)`            | `ColliderSpec::Cylinder { radius: t.trunk_radius_m, height: (t.height_m * t.branch_start_ratio.max(0.45)).max(1.5) }`                                        | Collides with physical trunk only (never `crown_radius_m`), preserving walkable canopy clearance. |
   | `Shrub(_)`           | `ColliderSpec::None`                                                                                                                                         | Low foliage shrubs never block actor navigation.                                                  |
   | `Boulder(b)`         | `ColliderSpec::Sphere { radius: b.radius_m }`                                                                                                                | Matches boulder radius on sloped and flat terrain.                                                |
   | `Building(b)`        | `ColliderSpec::Cuboid { half_extents: [b.footprint_m[0] * 0.5, (b.foundation_height_m + b.wall_height_m + b.roof_height_m) * 0.5, b.footprint_m[1] * 0.5] }` | Matches full exterior footprint and elevation envelope.                                           |
   | `Actor(Biped)`       | `r = (b.height_m * b.shoulder_width_ratio * 0.78 * b.build_bulk).clamp(0.22, 0.90)`; `Capsule { radius: r, height: (b.height_m - 2.0 * r).max(0.20) }`       | Matches Acrux shaft-height capsule (`1.80 m` default -> `r = 0.35, h = 1.10`).                    |
   | `Actor(MultiLegged)` | `r = (q.body_length_m * 0.35).clamp(0.25, 2.0)`; `Capsule { radius: r, height: (q.shoulder_height_m * 1.15 - 2.0 * r).max(0.20) }`                           | Encloses body length and shoulder clearance for quadrupeds, insects, and arachnids.               |
   | `Actor(Serpentine)`  | `r = (s.body_radius_m * 2.2).clamp(0.25, 2.0)`; `Capsule { radius: r, height: (s.body_radius_m * 3.5 - 2.0 * r).max(0.20) }`                                 | Encloses coiled strike core without blocking narrow corridors.                                    |
   | `Actor(Amorphous)`   | `r = a.core_radius_m.clamp(0.25, 2.5)`; `Capsule { radius: r, height: (a.core_radius_m * a.vertical_squash * 2.0 - 2.0 * r).max(0.20) }`                     | Encloses squashed core envelope for slimes, wisps, and elementals.                                |

2. Remove `StrongholdKind` in
   [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs#L35-L45) and
   change `StrongholdDefinition::kind` at
   [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs#L403-L406) to
   required `pub kind: ContentId` (no `#[serde(default)]`). Update all 7 RON
   stronghold fixtures:

   | File                                                                                               | Lines            | Required Change                                           |
   | -------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------- |
   | [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs#L520)                                  | `520`, `664`     | Add `kind: "keep"` to doctest and unit-test RON strings.  |
   | [state.rs](../../crates/acrux-domain/src/stronghold/state.rs#L182)                                 | `182`, `538-541` | Add `kind: "keep"` to doctest and `fn keep()` RON helper. |
   | [stronghold_validation_tests.rs](../../crates/acrux-sdk/tests/stronghold_validation_tests.rs#L197) | `197`            | Add `kind: "bastion"` to `data/bastion.ron` test string.  |
   | [scripting/tests.rs](../../crates/acrux-sim/src/scripting/tests.rs#L519)                           | `519`            | Add `kind: "keep"` to stronghold test RON string.         |
   | [stronghold/tests.rs](../../crates/acrux-sim/src/stronghold/tests.rs#L19)                          | `19`             | Add `kind: "keep"` to `KEEP` constant RON string.         |
   | [stronghold.ron](../../data/test_campaign/data/stronghold.ron#L4)                                  | `4`              | Change `kind: Keep` to `kind: "keep"`.                    |

3. Extend `ModelAssetDef` and `ModelDatabase` in
   [models.rs](../../crates/acrux-domain/src/models.rs#L309-L466):
   - Add `#[serde(default)]` to `pub glb_path: String` and add
     `#[serde(default)] pub procedural: Option<ProceduralModelSpec>`.
   - Add `ModelVisualSource<'a>` (`Glb { path: &'a str, scene_index: usize }`,
     `Procedural(&'a ProceduralModelSpec)`),
     `ModelAssetDef::visual_source(&self) -> Option<ModelVisualSource<'_>>`
     where non-empty `glb_path.trim()` always overrides `procedural`, and
     `ModelAssetDef::resolved_sockets(&self) -> ModelSockets` (overlaying any
     explicit `Some(...)` fields in `self.sockets` onto `spec.default_sockets()`
     when `visual_source()` is `Procedural(Actor(spec))`, and returning
     `self.sockets.clone()` otherwise) so `acrux-client` and `acrux-sdk` share
     one authoritative socket resolver.
   - Update `ModelDatabase::validate_definition` to require `.glb` extension
     when `!def.glb_path.trim().is_empty()`, require `def.procedural.is_some()`
     when `def.glb_path.trim().is_empty()`, and run `spec.validate()` whenever
     `def.procedural` is `Some(spec)`. Keep `def.collider` explicit and
     authoritative (`ColliderSpec::None` always disables collision; no
     `ColliderSpec::Auto` variant).
4. Replace `ScatterRule::model_id` in
   [areas.rs](../../crates/acrux-domain/src/areas.rs#L184-L212) with
   `pub struct ScatterVariant { pub model_id: ContentId, pub weight: f32 }` and
   required `pub variants: Vec<ScatterVariant>` (no `#[serde(default)]`).

#### 1.2 Add Foundation Functionality

| Module                                                                                                                                                                                                         | Symbols & Foundation Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/acrux-terrain/src/procgen/{mod.rs,builder.rs}` (re-exported in [lib.rs](../../crates/acrux-terrain/src/lib.rs))                                                                                        | `ProcLod` (`Lod0`, `Lod1`); `ProcSubMesh` (`surface`, `positions`, `normals`, `uvs`, `wind_weights` for `ATTRIBUTE_UV_1`, `colors`, `indices`, `base_color`, `roughness`, `metallic`, `emissive`); `ProcObjectMesh` (`submeshes`, `bounds_min`, `bounds_max`, `triangle_count`, `is_empty`); `LoftStation { pos, rx, rz, cloth_weight, ao }`; `BoneNodeSpec { name, parent, rest_translation, rest_rotation, mesh }` and `GeneratedActorRig { bones, sockets }`; `MeshBuilder` (`push_parallel_transport_tube` via Bishop frames `Quat::from_rotation_arc(T[i-1], T[i]) * N[i-1]` + Gram-Schmidt re-orthogonalization and arc-length `V` UVs, `push_parallel_transport_loft` with elliptical `(rx, rz)` radii + hemisphere joint caps, `push_quad`, `push_pitched_cluster_cards` for `cull_mode: None, double_sided: false`, `push_icosphere_blob`, `push_box_beveled`, `push_prism_roof`, `push_dome`, `derive_variant_seed`, `finish`); and `generate_procedural_object(spec, variant_index, lod) -> ProcObjectMesh` (with `build_actor_rig` wired in Phase 5). |
| [stamps.rs](../../crates/acrux-terrain/src/stamps.rs#L194-L246), [heightmap.rs](../../crates/acrux-terrain/src/heightmap.rs#L120-L215) & [chunk_mesh.rs](../../crates/acrux-terrain/src/chunk_mesh.rs#L1-L260) | `BuildingSiteFootprint { pub center: [f32; 2], pub half_extents: [f32; 2], pub yaw_deg: f32 }` and `TerrainSampler::with_building_sites`; `site_pad_mask(x, z, sites, 0.85)` combined with `road_mask` in `chunk_mesh.rs` so roads and building footprints paint dirt/cobble splat weights directly; `site_excludes_scatter(x, z, sites, clearing_margin_m)` excluding `[hx + 1.5 m, hz + 1.5 m]` and a `2.2 m` `+Z` doorway approach; `site_grass_scale_multiplier(x, z, sites, foundation_overgrowth) -> Option<f32>` returning `None` inside footprints (`dist <= 0.15 m`) and `+Z` thresholds and `Some(1.0 + 0.35 * foundation_overgrowth * (1.0 - (dist - 0.15) / 1.20))` in the `0.15..=1.35 m` edge-overgrowth band (`Some(1.0)` beyond `1.35 m`).                                                                                                                                                                                                                                                                                                        |

#### 1.3 Integrate Foundation Work

1. Add `pub variant_seed: u64` to `ScatterInstance` and update
   `generate_chunk_scatter` in
   [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L19-L162) to skip
   rules with non-positive finite total weight, pick `model_id` via weighted
   `ChaCha8Rng` roll, and assign `variant_seed = rng.random::<u64>()`. Update
   [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L44-L82),
   [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L303-L325), and
   [phase1_integration.rs](../../crates/acrux-client/tests/phase1_integration.rs#L335-L341).
2. Create `crates/acrux-sdk/src/editor/schema/procedural.rs` (exported from
   [schema/mod.rs](../../crates/acrux-sdk/src/editor/schema/mod.rs#L12-L16))
   defining `OPT_PROCEDURAL_MODEL_SPEC` (including all `Tree`, `Shrub`,
   `Boulder`, `Building`, and `Actor` sub-shapes: `BodyPlan`, `BipedSpec`,
   `MultiLeggedSpec`, `SerpentineSpec`, `AmorphousSpec`, `ActorMaterialSpec`,
   and `ActorAttachment`) and `SCATTER_VARIANTS` so `world.rs` stays modular and
   `assert_covered` in
   [schema/mod.rs](../../crates/acrux-sdk/src/editor/schema/mod.rs#L276-L359)
   passes in Phase 1. Wire `("procedural", &OPT_PROCEDURAL_MODEL_SPEC)` into
   `MODEL_RECORD` in
   [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L373-L384),
   replace `&STRONGHOLD_KIND` with `&ID` in `STRONGHOLD_SETTINGS` and
   `STRONGHOLD` in
   [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L420) and
   [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L557-L569), and
   replace `("model_id", &MODEL)` with `("variants", &SCATTER_VARIANTS)` in
   `SCATTER_RULE` in
   [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L617-L630).
3. Update `ScatterRule` validation and RON fixtures in
   [validation_areas.rs](../../crates/acrux-sdk/src/validation_areas.rs#L141-L162),
   [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs#L276-L286),
   and
   [outdoor_meadow.ron](../../data/test_campaign/data/areas/outdoor_meadow.ron#L72-L112).

#### 1.4 Testing Requirements

- `crates/acrux-domain/src/procedural.rs`: table-driven
  `test_procedural_model_spec_ron_roundtrip_and_validation_returns_expected`
  covering Fantasy, Desert/Dune, Sci-Fi, and Western specs across `Tree`,
  `Shrub`, `Boulder`, `Building`, and all 4 `Actor` `BodyPlan`s,
  `recommended_collider`, `expected_bone_names`, `validate_collider`, and
  out-of-range rejection.
- [models.rs](../../crates/acrux-domain/src/models.rs): table-driven
  `test_model_database_validate_definition_modes_returns_expected`.
- [stronghold.rs](../../crates/acrux-domain/src/stronghold.rs): verify arbitrary
  `ContentId` `kind` slugs (`"keep"`, `"sietch"`, `"ranch"`) and missing-`kind`
  rejection.
- `crates/acrux-terrain/src/procgen/builder.rs` and
  [scatter.rs](../../crates/acrux-terrain/src/scatter.rs): table-driven
  `test_mesh_builder_primitives_produce_valid_indices_and_bounds` and
  `test_generate_chunk_scatter_weighted_variants_deterministic`.

#### 1.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] `crates/acrux-domain/src/procedural.rs` exported with all procedural spec
      structs, enums, validators, and `recommended_collider` formulas. (completed)
- [x] `StrongholdDefinition::kind` converted to required `ContentId` across all
      7 domain, sim, SDK, and campaign RON sites. (completed)
- [x] `ModelAssetDef` and `ModelDatabase` updated with `ModelVisualSource`
      (`.glb` overrides `procedural`). (completed)
- [x] `ScatterRule::variants`, `ScatterInstance::variant_seed`, and
      `crates/acrux-sdk/src/editor/schema/procedural.rs` wired across domain,
      terrain, SDK schema/validation, and `outdoor_meadow.ron`. (completed)
- [x] Pure-Rust `crates/acrux-terrain/src/procgen/{mod.rs,builder.rs}` core and
      Phase 1 unit tests passing. (completed)

#### 1.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo nextest run --all-features` and `cargo test --workspace --doc` exit
  `0`.
- `make validate` and `acrux-cli campaign validate --deny-warnings` on
  `data/test_campaign` exit `0`.

---

### Phase 2: Symmetrical Outdoor Configs, Shared `wind_common.wesl`, and Foliage Materials

#### 2.1 Feature Work

1. Extend `TerrainNoiseConfig` in
   [areas.rs](../../crates/acrux-domain/src/areas.rs#L64-L100) and define
   symmetrical required outdoor configs in
   [areas.rs](../../crates/acrux-domain/src/areas.rs#L214-L319) with `Default`
   impls for Rust construction and **zero** `#[serde(default)]` attributes on
   their fields or on `OutdoorGeneratorConfig` (`wind`, `grass`, `trees`,
   `buildings`, `sky`):

   | Struct               | Field                                             | Type                    | Valid Range                               | `Default` Value                                                  |
   | -------------------- | ------------------------------------------------- | ----------------------- | ----------------------------------------- | ---------------------------------------------------------------- |
   | `TerrainNoiseConfig` | `terrace_steps` (new)                             | `f32`                   | Finite, `0.0..=24.0` (`0.0` = smooth)     | `0.0`                                                            |
   | `TerrainNoiseConfig` | `cliff_slope_deg` (new)                           | `f32`                   | Finite, `10.0..=85.0`                     | `36.0`                                                           |
   | `WindConfig`         | `enabled`                                         | `bool`                  | Any `bool`                                | `true`                                                           |
   | `WindConfig`         | `direction`                                       | `[f32; 2]`              | Finite; non-zero when `enabled`           | `[0.80, 0.60]`                                                   |
   | `WindConfig`         | `strength`                                        | `f32`                   | Finite, `0.0..=2.0`                       | `0.18`                                                           |
   | `WindConfig`         | `speed`                                           | `f32`                   | Finite, `0.0..=10.0`                      | `1.80`                                                           |
   | `WindConfig`         | `gust_strength`                                   | `f32`                   | Finite, `0.0..=2.0`                       | `0.35`                                                           |
   | `WindConfig`         | `gust_frequency`                                  | `f32`                   | Finite, `0.01..=5.0`                      | `0.24`                                                           |
   | `WindConfig`         | `turbulence`                                      | `f32`                   | Finite, `0.0..=2.0`                       | `0.30`                                                           |
   | `GrassConfig`        | `enabled`                                         | `bool`                  | Any `bool`                                | `true`                                                           |
   | `GrassConfig`        | `layers`                                          | `Vec<GrassLayerConfig>` | Non-empty when `enabled`; unique `id`     | `vec![GrassLayerConfig::default()]`                              |
   | `GrassLayerConfig`   | `id`                                              | `ContentId`             | Valid slug                                | `"meadow_turf"`                                                  |
   | `GrassLayerConfig`   | `shape`                                           | `GroundcoverShape`      | Any variant                               | `GroundcoverShape::CurvedBlade`                                  |
   | `GrassLayerConfig`   | `blades_per_chunk`, `blades_per_patch`            | `u32`, `u32`            | `0..=20_000`, `1..=64`                    | `2400`, `15`                                                     |
   | `GrassLayerConfig`   | `patch_radius_m`, `blade_height`, `blade_width`   | `f32`, `f32`, `f32`     | `0.05..=2.0`, `0.05..=4.0`, `0.005..=1.0` | `0.34`, `0.38`, `0.045`                                          |
   | `GrassLayerConfig`   | `blade_arch`, `tip_taper`                         | `f32`, `f32`            | `0.0..=1.5`, `0.0..=1.0`                  | `0.30`, `0.12`                                                   |
   | `GrassLayerConfig`   | `tint_color`, `root_color`, `tip_color`           | `[f32; 4]` x 3          | Finite `0.0..=1.0` channels               | `[0.27,0.48,0.18,1]`, `[0.10,0.20,0.08,1]`, `[0.42,0.64,0.24,1]` |
   | `GrassLayerConfig`   | `emissive_color`                                  | `[f32; 4]`              | Finite `>= 0.0` channels                  | `[0.0, 0.0, 0.0, 0.0]`                                           |
   | `GrassLayerConfig`   | `ground_color_blend`, `wind_stiffness`            | `f32`, `f32`            | `0.0..=1.0`, `0.1..=3.0`                  | `0.75`, `1.0`                                                    |
   | `GrassLayerConfig`   | `min_elevation`, `max_elevation`, `max_slope_deg` | `f32` x 3               | `min <= max`, `0.0..=90.0`                | `0.7`, `18.0`, `34.0`                                            |
   | `GrassLayerConfig`   | `moisture_range`                                  | `(f32, f32)`            | `0.0 <= min <= max <= 1.0`                | `(0.0, 1.0)`                                                     |
   | `TreeConfig`         | `enabled`                                         | `bool`                  | Any `bool`                                | `true`                                                           |
   | `TreeConfig`         | `trunk_sway_scale`                                | `f32`                   | Finite, `0.0..=3.0`                       | `1.0`                                                            |
   | `TreeConfig`         | `leaf_flutter_scale`                              | `f32`                   | Finite, `0.0..=3.0`                       | `1.0`                                                            |
   | `TreeConfig`         | `canopy_tint`                                     | `[f32; 4]`              | Finite `0.0..=1.0` channels               | `[1.0, 1.0, 1.0, 1.0]`                                           |
   | `TreeConfig`         | `sun_translucency`                                | `f32`                   | Finite, `0.0..=1.0`                       | `0.35`                                                           |
   | `TreeConfig`         | `crown_ao_strength`                               | `f32`                   | Finite, `0.0..=1.0`                       | `0.65`                                                           |
   | `TreeConfig`         | `lod1_distance_chunks`                            | `u32`                   | `1..=8`                                   | `2`                                                              |
   | `TreeConfig`         | `cast_shadows`                                    | `bool`                  | Any `bool`                                | `true`                                                           |
   | `TreeConfig`         | `alpha_cutoff`                                    | `f32`                   | Finite, `0.05..=0.95`                     | `0.45`                                                           |
   | `BuildingConfig`     | `enabled`                                         | `bool`                  | Any `bool`                                | `true`                                                           |
   | `BuildingConfig`     | `wall_tint`                                       | `[f32; 4]`              | Finite `0.0..=1.0` channels               | `[1.0, 1.0, 1.0, 1.0]`                                           |
   | `BuildingConfig`     | `roof_tint`                                       | `[f32; 4]`              | Finite `0.0..=1.0` channels               | `[1.0, 1.0, 1.0, 1.0]`                                           |
   | `BuildingConfig`     | `weathering`                                      | `f32`                   | Finite, `0.0..=1.0`                       | `0.25`                                                           |
   | `BuildingConfig`     | `ground_weathering_color`                         | `[f32; 4]`              | Finite `0.0..=1.0` channels               | `[0.22, 0.36, 0.16, 1.0]`                                        |
   | `BuildingConfig`     | `ground_weathering_height_m`                      | `f32`                   | Finite, `0.0..=4.0`                       | `0.85`                                                           |
   | `BuildingConfig`     | `snow_coverage`                                   | `f32`                   | Finite, `0.0..=1.0`                       | `0.0`                                                            |
   | `BuildingConfig`     | `foundation_overgrowth`                           | `f32`                   | Finite, `0.0..=2.0`                       | `1.0`                                                            |
   | `BuildingConfig`     | `window_glow_intensity`                           | `f32`                   | Finite, `0.0..=10.0`                      | `1.5`                                                            |
   | `BuildingConfig`     | `lod1_distance_chunks`                            | `u32`                   | `1..=8`                                   | `2`                                                              |
   | `BuildingConfig`     | `cast_shadows`                                    | `bool`                  | Any `bool`                                | `true`                                                           |

2. Implement WESL shaders and GPU uniform layouts across `wind_common.wesl`,
   `wind.rs`, `grass.rs`, `grass/pipeline.rs`, `grass_instanced.wgsl`,
   `foliage_wind.wesl`, `foliage_material.rs`, `building_weathering.wesl`, and
   `building_material.rs` (exported from
   [lib.rs](../../crates/acrux-client/src/lib.rs)):

   | Artifact / Uniform                                                    | Constants, Binding & Exact Byte Layout                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
   | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `wind_common.wesl` & `WindFieldUniform` (`32` bytes)                  | `WIND_COMMON_SHADER_HANDLE = uuid_handle!("7c81e3a4-52b9-4e18-9d04-6a17c92f5b10")`, `WIND_COMMON_SHADER_PATH = "embedded://acrux_client/wind_common.wesl"` (`import acrux_client::wind_common::{...};`). Bytes `0..8`: `direction: [f32; 2]` (normalized XZ, `[1.0, 0.0]` fallback); `8..12`: `speed`; `12..16`: `strength` (`0.0` when `!enabled`); `16..20`: `gust_strength`; `20..24`: `gust_frequency`; `24..28`: `turbulence`; `28..32`: `elapsed_time`. Exports `wind_hash21`, `wind_value_noise`, `sample_gust_wave`, `sample_flutter`, `compute_grass_displacement`, and `compute_tree_displacement`.                                                                                                                                                                                                                                                                                                                                                                             |
   | `GrassInstanceGpu` (`48` bytes) & `GrassWindUniform` (`176` bytes)    | In [grass.rs](../../crates/acrux-client/src/grass.rs#L79-L92) and [pipeline.rs](../../crates/acrux-client/src/grass/pipeline.rs#L96-L126), replace `_pad: [f32; 3]` at bytes `36..48` with `pub ground_color: [f32; 3]` (`@location(13) i_ground_color: vec3<f32>`, linear terrain splat RGB sampled at `(wx, wz)`, keeping exact `48`-byte stride). `GrassWindUniform` (`@group(3) @binding(0)`): bytes `0..32` `wind: WindFieldUniform`; `32..48` `tint_color: [f32; 4]`; `48..64` `emissive_color: [f32; 4]`; `64..80` `fade_params: [f32; 4]`; `80..176` `interactors: [[f32; 4]; 6]`. In `grass_instanced.wgsl`: blend `out.world_normal = normalize(mix(instance.i_normal, blade_n, 0.30))`, **remove** `select(-in.world_normal, in.world_normal, is_front)` at `#L153` so backlit blades never invert pitch-black, blend bottom `35%` (`uv.y < 0.35`) into `i_ground_color` weighted by `in.color.a` (`ground_color_blend`), and divide wind sway by `wind_stiffness` (`UV_1.x`). |
   | `foliage_wind.wesl` & `FoliageWindUniform` (`80` bytes)               | `FOLIAGE_WIND_SHADER_HANDLE = uuid_handle!("b39e41d2-68c0-4a57-8e23-1d9054f7a8c1")`, `FOLIAGE_WIND_SHADER_PATH = "embedded://acrux_client/foliage_wind.wesl"`, `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`. Bytes `0..32`: `wind: WindFieldUniform`; `32..48`: `foliage_params: Vec4` (`trunk_sway_scale`, `leaf_flutter_scale`, `sun_translucency`, `crown_ao_strength`); `48..64`: `canopy_tint: Vec4`; `64..80`: `emissive_tint: Vec4`. `FoliageWindExtension` overrides `vertex_shader()`, `fragment_shader()`, `deferred_fragment_shader()`, and `prepass_vertex_shader()`. Fragment stage forces unflipped world spherical normal (`pbr_input.N = normalize(in.world_normal)`, preventing `@builtin(front_facing)` dark-underside flips), clamps foliage `perceptual_roughness >= 0.78` / `reflectance <= 0.25`, applies vertex AO to `diffuse_occlusion`, and adds warm backlit wrap `sun_translucency * wind_weights.y`.                                               |
   | Procedural leaf atlas (`512x256` RGBA8)                               | `build_leaf_atlas_image() -> Image` in `foliage_material.rs` (`LEAF_ATLAS_WIDTH = 512`, `LEAF_ATLAS_HEIGHT = 256`, `3x2` grid of `170x128` cells with `2.0`-texel UV inset): `(0,0)` `BroadCluster`, `(1,0)` `NeedleSpray`, `(2,0)` `SerratedSprig`, `(0,1)` `HangingCurtain`, `(1,1)` `PodCluster`, `(2,1)` opaque white cell for `SculptedBlob`. Each sprig cell rasterizes `12..=28` distinct radiating leaves/needles along a central twig petiole with midrib highlights, `+-12%` per-leaf value variation, signed-distance alpha edges, and nearest-opaque RGB dilation into `alpha == 0` texels to prevent dark mipmap fringes.                                                                                                                                                                                                                                                                                                                                                    |
   | `building_weathering.wesl` & `BuildingWeatheringUniform` (`48` bytes) | `BUILDING_WEATHERING_SHADER_HANDLE = uuid_handle!("e15c82b4-7a3d-4c91-8f20-3b64e9a15d72")`, `BUILDING_WEATHERING_SHADER_PATH = "embedded://acrux_client/building_weathering.wesl"`, `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`, importing `acrux_client::wind_common::wind_value_noise`. Bytes `0..16`: `ground_weathering_color: Vec4` (linear RGBA); `16..32`: `weather_params: Vec4` (`weathering`, `ground_weathering_height_m`, `snow_coverage`, `0.0`); `32..48`: `surface_tint: Vec4`. Blends world-space noisy ground moss/sand/grime over `UV_1.x` (`height_above_ground_m < ground_weathering_height_m`) and snow onto upward world normals (`world_normal.y > 0.45`); headless-safe `BuildingMaterialPlugin` in `building_material.rs`.                                                                                                                                                                                                                            |

3. In `crates/acrux-client/src/wind.rs`, define `WindSettings`
   (`ExtractResource`), `BuildingSettings` (mirroring `BuildingConfig` so Phase
   2 compiles symmetrically), `OutdoorEnvironmentParams<'w>`
   (`#[derive(SystemParam)]` bundling `wind`, `grass`, `trees`, `buildings`),
   `advance_wind_clock` (halting accumulation when `!wind.enabled` or
   `screens.as_ref().is_some_and(|s| s.time_frozen())`), and headless-safe
   `WindPlugin`.
4. Upgrade `build_grass_patch_mesh(layer: &GrassLayerConfig) -> Mesh` in
   [grass.rs](../../crates/acrux-client/src/grass.rs#L310-L430) to generate all
   5 `GroundcoverShape` variants (`CurvedBlade`, `BroadFrond`, `SpikyTuft`,
   `StalkBulb`, `TallReed`) with upward-bent blade normals (`y` in
   `0.78..=0.95`), linear `tint_color * mix(root_color, tip_color, t)` in
   `ATTRIBUTE_COLOR.rgb`, `layer.ground_color_blend` in `ATTRIBUTE_COLOR.a`, and
   `[1.0 / layer.wind_stiffness, emissive_boost]` in `ATTRIBUTE_UV_1`. Apply
   `terrace_steps` smooth-stepped quantization in
   `TerrainSampler::sample_raw_height`
   ([heightmap.rs](../../crates/acrux-terrain/src/heightmap.rs#L218-L260)) and
   pass `noise.cliff_slope_deg.to_radians().cos()` into
   `TerrainSplatUniform::from_layers`
   ([terrain_material.rs](../../crates/acrux-client/src/terrain_material.rs#L145-L172)).

#### 2.2 Integrate Feature

1. Update `sync_active_area` in
   [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L457-L535) to
   accept `mut env: OutdoorEnvironmentParams` (keeping parameter count at `12`),
   applying `wind`, `grass`, `trees`, and `buildings` in
   `AreaGenerator::Outdoor` and setting `enabled = false` on all four in
   `AreaGenerator::DungeonWfc`.
2. Update
   [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L80-L123)
   and
   [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L208-L385)
   to store `grass_layer_meshes: Vec<Handle<Mesh>>` per layer in
   `terrain.grass_config.layers`, sample linear terrain splat albedo at
   `(wx, wz)` into `GrassInstanceGpu::ground_color`, filter by
   `layer.moisture_range`, pass `noise.cliff_slope_deg` into
   `build_terrain_splat_material`, and register `WindPlugin`,
   `FoliageMaterialPlugin`, and `BuildingMaterialPlugin` in
   `TerrainRenderPlugin::build` at
   [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L433-L450)
   before `GrassInstancingPlugin`.
3. Update all Rust and RON `OutdoorGeneratorConfig` sites:

   | Kind                         | Files & Line Ranges                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
   | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | Rust struct literals         | [hud/tests.rs](../../crates/acrux-client/src/hud/tests.rs#L406-L418), [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L455-L475), [chunk_mesh.rs](../../crates/acrux-terrain/src/chunk_mesh.rs#L330-L347), [heightmap.rs](../../crates/acrux-terrain/src/heightmap.rs#L153-L165), [heightmap.rs](../../crates/acrux-terrain/src/heightmap.rs#L375-L388), [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L53-L77), [scatter.rs](../../crates/acrux-terrain/src/scatter.rs#L330-L342), [terrain_integration.rs](../../crates/acrux-terrain/tests/terrain_integration.rs#L45-L67) |
   | RON files, templates & tests | [areas.rs](../../crates/acrux-domain/src/areas.rs#L628-L631), [areas.rs](../../crates/acrux-domain/src/areas.rs#L664-L677), [templates/area.ron](../../crates/acrux-sdk/templates/area.ron#L5-L26), [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs#L75), [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs#L129), [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs#L259), [outdoor_meadow.ron](../../data/test_campaign/data/areas/outdoor_meadow.ron#L142-L162)                  |

#### 2.3 Configuration Updates

- Add `terrace_steps` and `cliff_slope_deg` to `NOISE` in
  [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L582-L592) and
  `terrain_sliders` in
  [area_panels.rs](../../crates/acrux-sdk/src/gui/area_panels.rs#L257-L269); add
  `WIND`, multi-layer `GRASS` (`GRASS_LAYER`), `TREES`, and `BUILDINGS` shapes
  in `crates/acrux-sdk/src/editor/schema/procedural.rs` wired into `OUTDOOR` in
  [world.rs](../../crates/acrux-sdk/src/editor/schema/world.rs#L674-L705); give
  [outdoor_meadow.ron](../../data/test_campaign/data/areas/outdoor_meadow.ron#L142-L162)
  two overlapping layers (`meadow_turf` `CurvedBlade` + moist `shore_reeds`
  `TallReed`).
- Validate all `TerrainNoiseConfig`, `WindConfig`,
  `GrassConfig`/`GrassLayerConfig`, `TreeConfig`, and `BuildingConfig`
  invariants in
  [validation_areas.rs](../../crates/acrux-sdk/src/validation_areas.rs#L77-L163).

#### 2.4 Testing Requirements

| Target File                                                                                                      | Test Function & Automated Assertions                                                                                                                                                                                                                                                                                                                                                                          |
| ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [areas.rs](../../crates/acrux-domain/src/areas.rs)                                                               | `test_outdoor_generator_config_requires_explicit_sections_and_roundtrips`: table-driven RON round-trip and missing-section rejection across `TerrainNoiseConfig`, `WindConfig`, `GrassConfig`/`GrassLayerConfig`, `TreeConfig`, `BuildingConfig`, and `SkyConfig`.                                                                                                                                            |
| `crates/acrux-client/src/wind.rs`                                                                                | `test_wind_field_uniform_size_normalization_and_pause_freeze` (`32` bytes, `ScreenState::time_frozen()` freeze) and `test_wind_common_shader_import_path_matches_consumers`.                                                                                                                                                                                                                                  |
| [heightmap.rs](../../crates/acrux-terrain/src/heightmap.rs) & [grass.rs](../../crates/acrux-client/src/grass.rs) | `test_sample_raw_height_terrace_steps_creates_flat_plateaus`; table-driven `test_build_grass_patch_mesh_all_groundcover_shapes_valid` (`48`-byte `GrassInstanceGpu` with `ground_color` at offset `36`, `176`-byte `GrassWindUniform`, upward-bent blade normals `n.y >= 0.75`, no back-face `select(-in.world_normal` flip in `grass_instanced.wgsl`, 5 `GroundcoverShape` variants, and WESL import check). |
| `crates/acrux-client/src/{foliage_material.rs,building_material.rs}`                                             | `test_leaf_atlas_cells_have_alpha_cutout_rgb_dilation_and_wesl_parses` and `test_building_weathering_uniform_size_and_wesl_parses` (`48` bytes, `acrux_client::wind_common` WESL import).                                                                                                                                                                                                                     |

#### 2.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] Required `WindConfig`, updated `GrassConfig`, `TreeConfig`, and
      `BuildingConfig` across `areas.rs`, SDK schema/validator,
      `templates/area.ron`, `outdoor_meadow.ron`, and all test literals. (completed)
- [x] `crates/acrux-client/assets/shaders/wind_common.wesl` and
      `crates/acrux-client/src/wind.rs` (`WindFieldUniform`, `WindSettings`,
      `BuildingSettings`, `OutdoorEnvironmentParams`, `WindPlugin`). (completed)
- [x] `grass.rs`, `grass/pipeline.rs`, and `grass_instanced.wgsl` migrated to
      176-byte `GrassWindUniform`, 5 `GroundcoverShape` meshes, and
      `wind_common.wesl`. (completed)
- [x] `foliage_wind.wesl`, `foliage_material.rs`, `building_weathering.wesl`,
      and `building_material.rs` (`TreeSettings`, `FoliageWindMaterial`,
      `512x256` RGB-dilated leaf atlas, `BuildingWeatheringMaterial`). (completed)
- [x] Phase 2 unit, doctest, SDK scaffold, and headless tests passing. (completed)

#### 2.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo nextest run --all-features` and `cargo test --workspace --doc` exit
  `0`.
- `acrux-cli campaign validate --deny-warnings` on `data/test_campaign` and
  `make verify-headless` exit `0`.

---

### Phase 3: Procedural Tree, Shrub, and Boulder Generators + Unified Client Spawner

#### 3.1 Feature Work

1. Implement `crates/acrux-terrain/src/procgen/{tree.rs,shrub.rs,boulder.rs}`
   and wire them into `generate_procedural_object`:

   | Module       | Geometry, Shading & `UV_1` Wind-Weight Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
   | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `tree.rs`    | (1) **Da Vinci area conservation & root flare**: splits obey `r_parent^2 = sum(r_child^2)` (`0.7071 * r` equal crown forks; `0.85 * r` leader + `0.5268 * r` lateral, scaled by `1/sqrt(k)` for `TieredConical` whorls); quadratic 5-lobe `root_flare` over `t = y/height_m < 0.15` (`1.0 + root_flare * (0.60 + 0.25 * cos(5*theta + phase)) * (1 - t/0.15)^2`) with basal skirt sunk to `y = -0.35 * trunk_radius_m` so sloped terrain never shows a gap; child limbs start `0.35 * r_parent` inside parent axis with a `1.18 * r_child` collar ring. (2) **Parallel Transport extrusion**: `push_parallel_transport_tube` (`Lod0`: `10` trunk sides, `6`-step limbs; `Lod1`: `6` trunk sides, `4`-step limbs) eliminating bark twist. (3) **Iterative organic growth**: golden-angle phyllotaxis (`GOLDEN_ANGLE_RAD = 2.399_963_2` + `+-0.18 rad` jitter) preventing clumping/ladders, nudging `dir = normalize(dir + Y * phototropism - Y * gravity_droop * step_t * len_ratio + twist_jitter)` per step across `Spreading`, `TieredConical`, `Columnar`, `Weeping`, and zero-foliage `BareSkeletal` (closed tapered broken stubs). (4) **Twig-anchored multi-cluster canopy (`18..=45` clusters, no lollipops/floating leaves)**: spawned strictly at terminal twig tips and outer `30%` of penultimate limbs; `Lod0` emits 4 curved cards per cluster (`2` shallow `+-25 deg` canopy cards for `50 deg` Isometric view + `2` steep `65 deg` crossed cards for Third-Person view; `Lod1`: `2` pitched cards at `0.40` count and `1.35x` radius), or noise-displaced squashed icospheres for `LeafCardPattern::SculptedBlob` (`None` / `BareSkeletal` emit 0 `Foliage`). (5) **100% spherical normals & dual AO**: overwrites every `Foliage` normal with `normalize(0.70 * (pos - cluster_center).normalize() + 0.30 * (pos - crown_center).normalize() + 0.15 * Y)` (0% flat quad face normal), bakes `local_cluster_ao * global_crown_ao` (`0.38..=1.05`) into vertex RGB, sets `wind_weights = [trunk_bend, 0.0]` on `PrimaryBody` (`0.0` at `y <= 0.0`), and `[tip_bend, card_flutter]` on `Foliage`. |
   | `shrub.rs`   | `stem_count` golden-angle curved stems extruded via `push_parallel_transport_tube` in `PrimaryBody` + `7..=16` overlapping twig-tip foliage sub-clusters in `Foliage` with 100% spherical dome normals, dual AO, and `0.0` wind weights at `y <= 0.0`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
   | `boulder.rs` | Subdivided icosphere (`Lod0` subdiv `2`, `Lod1` subdiv `1` via `push_icosphere_blob`), seeded 3D value-noise displacement `jaggedness`, `vertical_squash`, sunken basal skirt below `y = 0.0`, `facet_sharpness` lerp between flat face and smooth vertex normals, `top_accent_color` blend by `normal.y`, `wind_weights = [0.0, 0.0]`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

2. Create `crates/acrux-client/src/procedural_models.rs` (exported as
   `pub mod procedural_models;` from
   [lib.rs](../../crates/acrux-client/src/lib.rs)):

   | Symbol                  | Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
   | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `ProceduralModelCache`  | `Resource + Default` caching the `512x256` leaf atlas `Handle<Image>`, pooled `Handle<Mesh>` entries per `(ContentId, u8, ProcLod, ProceduralSurfaceKind)`, and area-tinted materials (`FoliageWindMaterial` on **both** `PrimaryBody` opaque bark/stems with `leaf_flutter_scale = 0.0` and `Foliage` leaf cards/blobs with `AlphaMode::Mask(alpha_cutoff)`, `cull_mode: None`, `double_sided: false`, `perceptual_roughness: 0.85`, `reflectance: 0.20` for `Tree`/`Shrub`; `BuildingWeatheringMaterial` for `Building` rigid surfaces; `StandardMaterial` for `Boulder` and emissive `Glazing`), plus `clear_area_materials(&mut self)`. |
   | `ModelVisualParams<'w>` | `#[derive(SystemParam)]` (`10` fields, below Bevy's `16`-param limit) bundling `Option<Res<'w, AssetServer>>`, `ResMut<'w, GlbHandleCache>`, `ResMut<'w, ProceduralModelCache>`, `Option<ResMut<'w, Assets<Mesh>>>`, `Option<ResMut<'w, Assets<Image>>>`, `Option<ResMut<'w, Assets<StandardMaterial>>>`, `Option<ResMut<'w, Assets<FoliageWindMaterial>>>`, `Option<ResMut<'w, Assets<BuildingWeatheringMaterial>>>`, `Res<'w, TreeSettings>`, and `Res<'w, BuildingSettings>`.                                                                                                                                                            |
   | `attach_model_visual`   | Honors `ModelAssetDef::visual_source()` (`.glb` overrides `procedural`), returns immediately without CPU mesh generation when `standard_materials.is_none()` (headless `MinimalPlugins` guard) or when the category's `enabled` flag is `false`, respects explicit `needs_normalization_node()` (`y_offset: 0.0` default; never auto-shifts `bounds_min.y` to `0.0` so subterranean tree/building skirts remain seated), and inserts `NotShadowCaster` when `cast_shadows` is `false`. |
   | `ProceduralModelPlugin` | Registered in `AcruxPhase1Plugin` ([lib.rs](../../crates/acrux-client/src/lib.rs#L82-L90)).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

#### 3.2 Integrate Feature

1. Add `pub tree_config: TreeConfig` and `pub building_config: BuildingConfig`
   to `ActiveTerrainState`, populate `TerrainSampler::with_building_sites` from
   `area.placed_structures` + `stronghold.building_slots`, apply
   `site_grass_scale_multiplier` (using `foundation_overgrowth`) inside
   `build_chunk_grass_batch`, and route scatter spawning in
   [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L67-L123)
   and
   [terrain_render.rs](../../crates/acrux-client/src/terrain_render.rs#L244-L425)
   through `ModelVisualParams` and `attach_model_visual`.
2. Invoke `proc_cache.clear_area_materials()` in `sync_active_area`
   ([area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L491)) on area
   switch.
3. Generalize
   [cutaway.rs](../../crates/acrux-client/src/camera/cutaway.rs#L113-L226) via a
   `CutawayMaterial` trait implemented for `StandardMaterial`,
   `FoliageWindMaterial`, and `BuildingWeatheringMaterial` so trees and
   buildings fade identically in `CameraMode::Isometric`.

#### 3.3 Configuration Updates

- Per-model tree, shrub, and boulder traits live in `data/models.ron`; per-area
  foliage shading, shadow casting, alpha cutoff, and LOD threshold live in
  `TreeConfig` and `WindConfig` in `data/areas/*.ron`.

#### 3.4 Testing Requirements

| Target File                                              | Test Function & Automated Assertions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/acrux-terrain/src/procgen/builder.rs`            | `test_parallel_transport_tube_has_zero_ring_twist_on_3d_curve`: adjacent ring normals satisfy `dot(N[i], N[i - 1]) > 0.85` and monotonic `V` UVs along a 90-degree curved 3D spline.                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `crates/acrux-terrain/src/procgen/tree.rs`               | `test_generate_tree_all_branching_styles_and_lods_invariants`: table-driven across all 5 `BranchingStyle` grammars (`SculptedBlob` and zero-foliage `BareSkeletal` included); verifies sunken root-flare skirt (`bounds_min[1] < -0.05 * trunk_radius_m` and base radius `> mid_trunk_radius`), `>= 15` twig-anchored clusters with every leaf vertex within `1.5 * card_radius` of a twig tip (no floating leaves or single lollipop sphere), outward spherical normals (`normal.dot((pos - crown_center).normalize()) > 0.25`), interior AO darker than exterior crown tips, `Lod1 < Lod0` triangles, and `0.0` base wind weight. |
| `crates/acrux-terrain/src/procgen/{shrub.rs,boulder.rs}` | `test_generate_shrub_and_boulder_invariants`: table-driven geometry, normal, AO, and grounded skirt assertions across `Lod0`/`Lod1`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `crates/acrux-client/src/procedural_models.rs`           | `test_attach_model_visual_glb_override_double_sided_off_and_headless_safety`: `.glb` override precedence, `Foliage` material `cull_mode == None` with `double_sided == false`, and headless safety.                                                                                                                                                                                                                                                                                                                                                                                                                                 |

#### 3.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] `crates/acrux-terrain/src/procgen/tree.rs` (5 `BranchingStyle` grammars
      including `BareSkeletal`, 5 `LeafCardPattern` UV cells, `Lod0`/`Lod1`). (completed)
- [x] `crates/acrux-terrain/src/procgen/shrub.rs` and
      `crates/acrux-terrain/src/procgen/boulder.rs`. (completed)
- [x] `crates/acrux-client/src/procedural_models.rs` (`ProceduralModelCache`,
      `ModelVisualParams`, `attach_model_visual`, `ProceduralModelPlugin`). (completed)
- [x] `terrain_render.rs`, `area_loader.rs`, and `camera/cutaway.rs` wired to
      `ModelVisualParams`, `TreeConfig`, and `FoliageWindMaterial` cutaway. (completed)
- [x] Phase 3 geometry invariant and headless client tests passing. (completed)

#### 3.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo nextest run --all-features` and `cargo test --workspace --doc` exit
  `0`.
- `make verify-headless` exits `0` on `outdoor_meadow` and `dungeon_crypt`.

---

### Phase 4: Genre-Agnostic Procedural Outdoor Buildings (Including Strongholds)

#### 4.1 Feature Work

1. Implement `crates/acrux-terrain/src/procgen/building.rs` driven by
   `ProceduralBuildingSpec` and wire it into `generate_procedural_object`:

   | Axis                                        | Anti-Pitfall Split-Grammar & Grounding Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
   | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | Subterranean foundation skirt               | `Foundation` plinth extends from `y = -foundation_skirt_m` (below `Y = 0`) up to `y = +foundation_height_m` so downhill corners on sloped terrain never float in mid-air, while `recommended_collider` stays rooted on `y >= 0.0`.                                                                                                                                                                                                                                                                                                     |
   | Modular bay split-grammar (`bay_width_m`)   | Subdivides every facade edge horizontally into `max(1, round(edge_len / bay_width_m))` standardized bottom-center `+Z`-outward bays per story (`0..stories`), emitting corner posts/quoins/ribs, inter-story stringcourse ledges (`+0.12 m` jetty overhang on `TimberFrame`; `-0.15 m` upper setback on `CornerQuoins`/`RibbedPanels` when `stories >= 2`), and `+-8%` per-bay `ATTRIBUTE_COLOR` variation (`UV_1 = [height_above_ground_m, bay_hash]`).                                                                               |
   | `BuildingMassing` & non-coplanar wing roofs | `Rectilinear` (plinth + bay-subdivided hall); `LShape` (primary wing + perpendicular ell wing whose roof eave/ridge steps down `max(0.15 m, 0.15 * roof_height_m)` to prevent coplanar gable Z-fighting); `Tower` (stepped plinth + tapered shaft + overhanging top gallery); `Compound` (`0.68 * footprint_m` hall + corner bastions at `0.34 * footprint_m` rising `+18%` above hall eave); `Colonnade` (stepped plinth + perimeter columns + entablature, or single pillar when `footprint_m <= [1.5, 1.5]` and `RoofStyle::Open`). |
   | `RoofStyle` & `WallTrimStyle`               | Roofs (`Lod0` eave fascias + ridge beams; `Lod1` omits minor ribs): `Gabled`, `Hipped`, `FlatParapet`, `Crenellated`, `FalseFront` (stepped facade parapet + front timber boardwalk deck), `Dome`, `Open`. Trim (`ProceduralSurfaceKind::Trim` at `Lod0`; vertex tint at `Lod1`): `None`, `TimberFrame`, `CornerQuoins`, `RibbedPanels`, `HorizontalSiding`.                                                                                                                                                                           |
   | 3D-noise `ruin_factor` (`0.0..=1.0`)        | Evaluates seeded 3D value noise per `(story, bay_index)` across **any** `BuildingMassing`: omits roof modules when `noise < ruin_factor * 1.15`, fractures upper wall bays into stepped jagged crests (`25%..85%` height) when `noise < ruin_factor`, disables `window_glow` on collapsed bays, and scatters `2..=8` fallen masonry/beam blocks inside the footprint.                                                                                                                                                                  |
   | Openings & AO                               | Recessed `+Z` ground-floor center-bay doorway + threshold step when `has_door`, bay-centered `window_rows x window_cols` frames + inset `Glazing` quads, optional roof chimney/vent (`Metal`/`Foundation`) when `has_chimney_or_vent`, and crevice/eave/ledge AO (`0.50..=1.0`).                                                                                                                                                                                                                                                       |

2. Complete `BuildingWeatheringMaterial` synthesis in `ProceduralModelCache`
   (`crates/acrux-client/src/procedural_models.rs`) wiring `wall_tint`,
   `roof_tint`, `weathering`, `ground_weathering_color`,
   `ground_weathering_height_m`, `snow_coverage`, `window_glow_intensity` (on
   `Glazing` when `spec.window_glow` is `true`), `cast_shadows`, and `spec`
   surface roughness/metallic values (plus live sync when `BuildingSettings`
   changes).

#### 4.2 Integrate Feature

1. Route `spawn_placed_structure`, `spawn_area_interactable`, and `DungeonWfc`
   piece visual attachment in
   [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L166-L213),
   [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L356-L403), and
   [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L562-L579)
   through `attach_model_visual` and `ModelVisualParams`.
2. Route `spawn_building` and `sync_buildings` in
   [stronghold.rs](../../crates/acrux-client/src/stronghold.rs#L47-L125) through
   `attach_model_visual` and `ModelVisualParams`, preserving collider
   replacement and dynamic NavMesh tile rebaking across tier upgrades.

#### 4.3 Configuration Updates

- Per-building geometry and PBR traits reside on `ModelAssetDef::procedural`
  (`data/models.ron`); area-level tints, weathering, window glow intensity,
  shadow casting, and LOD distance reside in `BuildingConfig`
  (`data/areas/*.ron`); `data/stronghold.ron` and `placed_structures` reference
  models solely by `model_id`.

#### 4.4 Testing Requirements

- `crates/acrux-terrain/src/procgen/building.rs`: table-driven
  `test_generate_building_split_grammars_skirt_and_ruin_invariants` across all 5
  `BuildingMassing` (`LShape` non-coplanar roof step included), 7 `RoofStyle`,
  and 5 `WallTrimStyle` variants verifying subterranean skirt
  (`bounds_min[1] <= -spec.foundation_skirt_m + 1e-4`), multi-bay subdivision
  (`bay_width_m`), `ruin_factor > 0.0` roof/wall collapse + interior rubble, and
  `UV_1.x` height encoding.
- [stamps.rs](../../crates/acrux-terrain/src/stamps.rs): table-driven
  `test_building_site_footprint_excludes_interior_and_boosts_edge_overgrowth`
  verifying interior + doorway exclusion and `0.15..=1.35 m` perimeter grass
  boost scaled by `foundation_overgrowth`.
- [stronghold.rs](../../crates/acrux-client/src/stronghold.rs) and
  [stronghold_integration.rs](../../crates/acrux-client/tests/stronghold_integration.rs):
  verify procedural stronghold tier upgrades swap colliders, rebake NavMesh
  tiles, and accept non-fantasy `kind` slugs (`"sietch"`, `"citadel"`).

#### 4.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] `crates/acrux-terrain/src/procgen/building.rs` implementing all
      `BuildingMassing`, `RoofStyle`, and `WallTrimStyle` grammars at `Lod0` and
      `Lod1`. (completed)
- [x] `ProceduralModelCache` multi-surface building PBR material synthesis. (completed)
- [x] `area_loader.rs` and `stronghold.rs` migrated to `attach_model_visual` and
      `ModelVisualParams`. (completed)
- [x] Phase 4 building grammar and stronghold upgrade/NavMesh tests passing. (completed)

#### 4.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo nextest run --all-features` and `cargo test --workspace --doc` exit
  `0`.
- `make verify-headless` exits `0` on `outdoor_meadow` and `dungeon_crypt`.

---

### Phase 5: Genre-Agnostic Procedural Actors (Characters, NPCs, and Monsters)

#### 5.1 Feature Work

1. Implement `crates/acrux-terrain/src/procgen/actor.rs` (`build_actor_rig`) and
   `crates/acrux-terrain/src/procgen/actor_pose.rs` (`evaluate_actor_pose`),
   re-exported from `crates/acrux-terrain/src/procgen/mod.rs` and wired into
   `generate_procedural_object` (merging rest-pose bones for static bounds):

   | Module / Component        | Anatomical Rig, Attachment & Pose Solver Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
   | ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `BodyPlan::Biped`         | Emits Acrux lowercase `snake_case` hierarchy: `"root"` -> `"hips"` -> `"spine"` -> `"chest"` -> (`"neck"` -> `"head"`, `"back"`, `"upper_arm_{l,r}"` -> `"forearm_{l,r}"` -> `"hand_{l,r}"`), `"hips"` -> (`"thigh_{l,r}"` -> `"shin_{l,r}"` -> `"foot_{l,r}"`), plus optional `"tail_01"`..`"tail_03"` when `tail_length_ratio > 0.01`. Every torso, limb, neck, and head mesh uses `push_parallel_transport_loft` (`Lod0`: `12` radial segments; `Lod1`: `6`) with anatomical elliptical `(rx, rz)` taper, hemisphere joint caps preventing cracked elbows/knees/hips, and crevice AO (`0.55..=1.0`). Default sockets: `hand_r`, `hand_l`, `head`, `back`, `chest`.                                                                                |
   | `BodyPlan::MultiLegged`   | Emits `"root"` -> `"hips"` -> `"spine"` -> `"chest"` -> (`"neck"` -> `"head"`, `"back"`), optional `"tail_01"`..`"tail_03"`, and `leg_pairs` (`2..=4`) articulated 3-segment legs `"leg_hip_{i}_{l,r}"` -> `"leg_knee_{i}_{l,r}"` -> `"leg_foot_{i}_{l,r}"` (front pairs parented to `"chest"`, middle/rear pairs to `"spine"`/`"hips"`). Supports quadrupeds (`leg_pairs: 2`), insects (`3`), and arachnids (`4`). Default sockets: `head`, `back`, `chest`.                                                                                                                                                                                                                                                                                        |
   | `BodyPlan::Serpentine`    | Emits `"root"` -> `"head"` -> `"body_01"`..`"body_{N:02}"` (`N = segment_count`, `12..=24`) plus `"mouth"` child socket on `"head"`. Smooth power-law taper `body_radius_m * (1.0 - t).powf(taper_power)` with hemisphere segment caps so sinusoidal bends never expose gaps. Default sockets: `head`, `back: "body_02"`, `chest: "body_01"`.                                                                                                                                                                                                                                                                                                                                                                                                        |
   | `BodyPlan::Amorphous`     | Emits `"root"` -> `"center_mass"` (noise-displaced squashed icosphere via `push_icosphere_blob` at `y = hover_height_m + core_radius_m * vertical_squash`), optional `"head"` eye core when `has_eye_core` is true, and `tendril_count` (`0..=8`) tapered `push_parallel_transport_loft` tendrils `"tendril_00"`..`"tendril_{k:02}"` with progressive `cloth_wind_weight = 0.0..=0.85` toward tips. Default sockets: `chest`, `head`, `back` on `"center_mass"`.                                                                                                                                                                                                                                                                                     |
   | `ActorAttachment` (all 6) | `TorsoGarment` (tunic/robe parallel-transport loft on `"chest"`/`"hips"` with `cloth_wind_weight = 0.0..=0.55` at hem); `Pauldrons` (layered beveled shoulder guards on `"upper_arm_{l,r}"`); `Cloak` (`6x4` `Lod0` / `3x2` `Lod1` draped cloth strip on `"back"` rendered with `cull_mode: None, double_sided: false` and `cloth_wind_weight = v^1.6`); `Headgear` (`Helmet`, `Hood`, `PointedHat`, `WideBrim`, `Crown`, `Visor` on `"head"`); `Horns` (`1..=4` curved tapered parallel-transport lofts on `"head"`); `DorsalRidge` (`2..=12` tapered spikes/fins along `"spine"`/`"chest"` or `"body_01..N"` with tip `cloth_wind_weight = 0.25`). All assign `MaterialSlot` (`ActorPrimary`, `ActorSecondary`, `ActorTrim`), and `actor.rs` bakes **rest-pose root-relative height above ground (`rest_root_y`, including `hover_height_m`)** into `ATTRIBUTE_UV_1.x` for every bone and attachment so upper bones and hovering `Amorphous`/`CoiledHover` actors never receive ground mud stains. |
   | `actor_pose.rs`           | Pure `bevy_math` solver `evaluate_actor_pose(plan: &BodyPlan, action: AnimationAction, phase: f32, speed_ratio: f32) -> BTreeMap<String, BonePoseDelta>` covering all 10 `AnimationAction`s (`Idle`, `Walk`, `Run`, `Interact`, `CombatIdle`, `AttackMelee`, `AttackRanged`, `Cast`, `Hit`, `Die`): contralateral biped stride + pelvis bob + shoulder twist, `MultiLegged` phase tables (`Trot`, `Gallop`, `TripodInsect`, `WaveArachnid`), `Serpentine` traveling sine waves (`LateralUndulation`, `Sidewind`, `CoiledHover`), `Amorphous` squash-and-stretch/bob/tendril sway, one-shot combat swings/recoil (`0.0..=1.0`), and `Die` grounded collapse held flat at `phase = 1.0`. Shared verbatim by `acrux-client` and `acrux-sdk` 3D preview. |

2. Implement `crates/acrux-client/assets/shaders/actor_surface.wesl`,
   `crates/acrux-client/src/actor_material.rs`, and
   `crates/acrux-client/src/actor_animator.rs` (exported from
   [lib.rs](../../crates/acrux-client/src/lib.rs)):

   | Artifact / Symbol                                         | Constants, Binding & Runtime Specification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
   | --------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `actor_surface.wesl` & `ActorSurfaceUniform` (`64` bytes) | `ACTOR_SURFACE_SHADER_HANDLE = uuid_handle!("c4a7f18e-91b2-4d63-8c15-2e7094a63f48")`, `ACTOR_SURFACE_SHADER_PATH = "embedded://acrux_client/actor_surface.wesl"`, `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`, importing `acrux_client::wind_common`. Bytes `0..32`: `wind: WindFieldUniform`; `32..48`: `ground_weathering_color: Vec4`; `48..64`: `surface_params: Vec4` (`ground_weathering_strength`, `ground_weathering_height_m`, `snow_coverage`, `0.0`). Vertex stage displaces cloth/hem/tendrils weighted by `ATTRIBUTE_UV_1.y` (`cloth_wind_weight`); fragment stage mirrors `foliage_wind.wesl` for open cloth sheets (`cull_mode: None, double_sided: false`, forcing unflipped `pbr_input.N = normalize(in.world_normal)` when `in.uv_b.y > 0.01` so cloak/robe interiors never flip black), blends lower-boot/hem weathering over `ATTRIBUTE_UV_1.x` (`rest_root_y`), and blends snow on upward world normals. Headless-safe `ActorMaterialPlugin` syncs uniforms from `WindSettings` and `BuildingSettings`. |
   | `BoundActorSkeleton` & `ActorLookTarget`                  | `Component` attached to procedural actor roots storing `body_plan: BodyPlan`, `bones: BTreeMap<String, (Entity, Transform)>`, `phase: f32`, `last_action: AnimationAction`, and `one_shot_t: f32`. Optional `ActorLookTarget { pub target_world: Vec3 }` adds clamped `"head"` look-at (`yaw +-55 deg`, `pitch +-25 deg`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
   | `animate_procedural_actors`                               | Runs in `Update` alongside `drive_avatar_animation_transitions`; freezes phase when `ScreenState::time_frozen()` is true; reads existing `AvatarAnimationState` (`desired`, `playback_rate`) driven by `sync_actors`, `party.rs`, and `combat_anim.rs`, invokes `evaluate_actor_pose`, and exponentially smooths (`1.0 - (-14.0 * dt).exp()`) each bone's `Transform` from its rest pose.                                                                                                                                                                                                                                                                                                                                                                                                                      |
   | `attach_actor_visual` & `AvatarRig::from_procedural`      | Extends `ModelVisualParams<'w>` to `11` fields (adding `Option<ResMut<'w, Assets<ActorSurfaceMaterial>>>`, well below Bevy's `16`-param limit). Never tags actors (neither `Glb` nor `Procedural`) with `Occluder` and spawns the grounded contact shadow disc (`y = 0.02`, `NotShadowCaster`) for **both** `.glb`-overridden actors (such as `hero_knight`) and procedural actors when render materials exist. For `ModelVisualSource::Procedural(ProceduralModelSpec::Actor(spec))`: inserts `AvatarRig::from_procedural(model_def, model_def.resolved_sockets())` (`graph_built: true`, skipping GLB `AnimationGraph` lookup while preserving `sync_avatar_equipment_sockets`), and spawns the `GeneratedActorRig` bone hierarchy (`Name`, rest `Transform`, `Mesh3d`, `MeshMaterial3d<ActorSurfaceMaterial>`; bone `Name` entities still spawn headlessly so socket attachment tests work). |

#### 5.2 Integrate Feature

1. Route actor visual spawning across all 3 client actor spawners through
   `attach_actor_visual` and `ModelVisualParams`:
   - [party.rs](../../crates/acrux-client/src/party.rs#L110-L190)
     (`spawn_avatar`, preserving `PartyAvatar`, `AvatarRig`,
     `AvatarAnimationState`, `AvatarEquipment`, and `Collider`).
   - [area_loader.rs](../../crates/acrux-client/src/area_loader.rs#L286-L354)
     (`spawn_area_actor`, used by area NPCs, monsters, and stronghold siege
     attackers in
     [stronghold.rs](../../crates/acrux-client/src/stronghold.rs#L171-L217)).
   - [gltf_avatar/systems.rs](../../crates/acrux-client/src/gltf_avatar/systems.rs#L170-L249)
     (`sync_avatar_equipment_sockets`, routing equipped item visual spawning
     through `attach_model_visual` so both `.glb` and procedural items attach
     cleanly to procedural actor sockets `"hand_r"`, `"hand_l"`, `"head"`,
     `"back"`, and `"chest"`).
2. Register `ActorMaterialPlugin` and `ActorAnimatorPlugin` in
   `AcruxPhase1Plugin` ([lib.rs](../../crates/acrux-client/src/lib.rs#L82-L90)).

#### 5.3 Configuration Updates

- Per-actor anatomy, body plan, attachments, PBR slots, and `ground_weathering`
  reside on `ModelAssetDef::procedural` (`ProceduralModelSpec::Actor`) in
  `data/models.ron`; `.glb` overrides procedural whenever `glb_path` is
  non-empty.

#### 5.4 Testing Requirements

| Target File                                      | Test Function & Automated Assertions                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/acrux-terrain/src/procgen/actor.rs`      | `test_build_actor_rig_all_body_plans_attachments_and_lods_invariants`: table-driven across `Biped`, `MultiLegged` (`2..=4` leg pairs), `Serpentine` (`12..=24` segments), and `Amorphous`, plus all 6 `ActorAttachment` types; verifies lowercase `snake_case` bone names match `expected_bone_names()`, hemisphere joint caps, `Cloak`/`TorsoGarment` `wind_weights.y > 0.0`, rest-pose root-space `wind_weights.x` (`head` / hovering `Amorphous` `>= hover_height_m` above ground), and `Lod1 < Lod0` triangles. |
| `crates/acrux-terrain/src/procgen/actor_pose.rs` | `test_evaluate_actor_pose_all_body_plans_and_actions_valid`: table-driven across all 4 `BodyPlan`s and all 10 `AnimationAction`s verifying finite transforms, contralateral `Biped` limb phase opposition during `Walk`/`Run`, distinct `MultiLegged` gait phase offsets, continuous `Serpentine` sine wave, and grounded `Die` collapse at `phase = 1.0`.                                                  |
| `crates/acrux-client/src/actor_material.rs`      | `test_actor_surface_uniform_size_and_wesl_parses` (`64` bytes, `acrux_client::wind_common` import).                                                                                                                                                                                                                                                                                                         |
| `crates/acrux-client/src/actor_animator.rs`      | `test_procedural_actor_equipment_socket_binding_animation_and_pause_freeze`: spawns a procedural `Biped` in `headless_app`, verifies `sync_avatar_equipment_sockets` parents an item under `"hand_r"`, verifies `animate_procedural_actors` advances bones on `Walk`/`AttackMelee`/`Die` and freezes when `ScreenState::time_frozen()` is true, and verifies `.glb` override precedence.                    |

#### 5.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] `crates/acrux-terrain/src/procgen/actor.rs` (`build_actor_rig` for all 4
      `BodyPlan`s and all 6 `ActorAttachment`s at `Lod0`/`Lod1`). (completed)
- [x] `crates/acrux-terrain/src/procgen/actor_pose.rs` (`evaluate_actor_pose`
      for all 4 `BodyPlan`s and all 10 `AnimationAction`s). (completed)
- [x] `crates/acrux-client/assets/shaders/actor_surface.wesl`,
      `crates/acrux-client/src/actor_material.rs`, and
      `crates/acrux-client/src/actor_animator.rs`. (completed)
- [x] `party.rs`, `area_loader.rs`, `stronghold.rs`, and
      `gltf_avatar/systems.rs` routed through `attach_actor_visual` /
      `attach_model_visual` with contact shadow disc and zero `Occluder` tags. (completed)
- [x] Phase 5 procedural actor rig, pose solver, equipment socket, and headless
      tests passing. (completed)

#### 5.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo nextest run --all-features` and `cargo test --workspace --doc` exit
  `0`.
- `make verify-headless` exits `0` on `outdoor_meadow` and `dungeon_crypt`.

---

### Phase 6: SDK Authoring, Live 3D Previews, `test_campaign` Migration, and Diataxis Documentation

#### 6.1 Feature Work

1. Update SDK model and party validation in
   [validation.rs](../../crates/acrux-sdk/src/validation.rs#L206-L270),
   [validation_session.rs](../../crates/acrux-sdk/src/validation_session.rs#L128-L146),
   and
   [validation_error.rs](../../crates/acrux-sdk/src/validation_error.rs#L40-L85)
   (and `CampaignValidationError::severity` at
   [validation_error.rs](../../crates/acrux-sdk/src/validation_error.rs#L481-L530)):

   | New `CampaignValidationError` Variant | Fields                                                               | `Severity`          | Trigger Condition                                                                                                                                                                                                                |
   | ------------------------------------- | -------------------------------------------------------------------- | ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `InvalidProceduralModel`              | `model_id: ContentId`, `reason: String`                              | `Severity::Error`   | `glb_path.trim().is_empty()` with `procedural: None`, or `spec.validate()` returns `Err(reason)`.                                                                                                                                |
   | `ProceduralModelHasRigBindings`       | `model_id: ContentId`                                                | `Severity::Error`   | `glb_path.trim().is_empty()` while `def.animations` has any entry (procedural actors animate via `actor_pose`), OR while `def.sockets` has any entry on a non-`Actor` procedural model (`Tree`, `Shrub`, `Boulder`, `Building`). |
   | `MissingProceduralSocketBone`         | `model_id: ContentId`, `socket: String`, `bone_name: String`         | `Severity::Error`   | `glb_path.trim().is_empty()`, `procedural` is `Some(Actor(spec))`, and `def.sockets` maps `socket` to `bone_name` not present in `spec.expected_bone_names()`.                                                                   |
   | `MissingProceduralCollider`           | `model_id: ContentId`, `recommended: ColliderSpec`                   | `Severity::Warning` | `glb_path.trim().is_empty()`, `def.collider == ColliderSpec::None`, and `spec.recommended_collider() != ColliderSpec::None` (`Tree`, `Boulder`, `Building`, `Actor`; `Shrub` is exempt).                                         |
   | `ProceduralColliderMismatch`          | `model_id: ContentId`, `reason: String`, `recommended: ColliderSpec` | `Severity::Warning` | `glb_path.trim().is_empty()`, `procedural` is `Some(Actor(spec))`, `def.collider != ColliderSpec::None`, and `spec.validate_collider(&def.collider)` returns `Some(reason)` (`> 35%` height or `> 45%` radius drift).            |

   - When `def.glb_path.trim().is_empty()`: run procedural checks above and skip
     `.glb` disk checks; in `validate_party_member`
     ([validation_session.rs](../../crates/acrux-sdk/src/validation_session.rs#L128-L146)),
     skip `MissingPartyLocomotionClip` when `model.visual_source()` is
     `Procedural(Actor(_))` and resolve equipment sockets via
     `model.resolved_sockets()`.
   - When `!def.glb_path.trim().is_empty()`: run full `.glb` path-security,
     existence, `gltf::Gltf::open`, scene, socket, and clip checks (plus
     `spec.validate()` if `def.procedural` is also present).

2. Add live procedural 3D previews (including articulated actor poses) across
   `acrux-sdk`:

   | File                                                                   | Required Preview & Inspector Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
   | ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | [preview.rs](../../crates/acrux-sdk/src/editor/preview.rs#L70-L132)    | Add `PreviewMesh::from_proc_object(mesh: &ProcObjectMesh) -> PreviewMesh` tinting vertex RGB by `submesh.base_color` and `PreviewMesh::from_actor_rig(rig: &GeneratedActorRig, plan: &BodyPlan, action: AnimationAction, phase: f32) -> PreviewMesh` evaluating `evaluate_actor_pose` into world-space bone transforms; key `MeshLibrary::meshes` by `((String, Option<ProceduralModelSpec>), PreviewMesh)` so live edits to `model.procedural` invalidate cached 3D area previews immediately.                                                                                                                                                                            |
   | [models_tab.rs](../../crates/acrux-sdk/src/gui/models_tab.rs#L27-L195) | Add read-only `preview_variant: u8`, `preview_action: AnimationAction`, `preview_phase: f32`, and procedural mesh cache to `ModelsState` (passive `draw` never dirties the project); render `"Procedural Inspector"` (3D orbit preview, variant slider `0..spec.variant_count()`, `AnimationAction` pose selector + phase scrubber for `Actor`, bone/socket list for `Actor`, triangle/submesh counts, `"Apply Recommended Collider"` writing `serde_json::to_value(spec.recommended_collider())` into `record["collider"]`, and `"Override with .glb..."`) when `glb_path.trim().is_empty()`, plus `"Clear .glb Override"` when both `glb_path` and `procedural` are set. |
   | [area_panels.rs](../../crates/acrux-sdk/src/gui/area_panels.rs#L132)   | Rename `ui.strong("Assets (.glb)")` to `ui.strong("Models")`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

#### 6.2 Integrate Feature

1. Migrate `data/test_campaign` (`33 -> 39` entries in
   [models.ron](../../data/test_campaign/data/models.ron#L1-L499): `28`
   procedural outdoor/building/actor models with `glb_path: ""` + `11` retained
   `.glb` fixtures, with `hero_knight` retaining `assets/models/hero_knight.glb`
   alongside `procedural: Some(Actor(...))` to demonstrate live `.glb` override
   on a rigged actor and satisfy
   [gltf_info.rs](../../crates/acrux-sdk/src/editor/gltf_info.rs#L310)):

   | `model_id`                    | `ProceduralModelSpec` Summary                                                                                                                                                                               | `ColliderSpec`                             |
   | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
   | `hero_knight` (`.glb` + proc) | Keeps `glb_path: "assets/models/hero_knight.glb"` + fallback `Actor(Biped)` (`Pauldrons`, `Helmet`, `Cloak`, steel primary/blue secondary) proving `.glb` override precedence on rigged actors              | `Capsule(radius: 0.35, height: 1.1)`       |
   | `hero_ranger`                 | `Actor(Biped)`: `height_m: 1.76`, `build_bulk: 0.92`, `Headgear(Hood)`, `Cloak`, `TorsoGarment` tunic, forest green/leather; lowercase sockets (`hand_r`, `hand_l`, `head`, `back`, `chest`)                | `Capsule(radius: 0.35, height: 1.06)`      |
   | `hero_cleric`                 | `Actor(Biped)`: `height_m: 1.78`, `build_bulk: 1.02`, `TorsoGarment` robe, `Pauldrons`, gold/ivory palette                                                                                                  | `Capsule(radius: 0.35, height: 1.08)`      |
   | `hero_mage`                   | `Actor(Biped)`: `height_m: 1.74`, `build_bulk: 0.88`, `Headgear(PointedHat)`, `TorsoGarment` robe, `Cloak`, violet/gold palette                                                                             | `Capsule(radius: 0.34, height: 1.06)`      |
   | `hero_rogue`                  | `Actor(Biped)`: `height_m: 1.70`, `build_bulk: 0.86`, `Headgear(Hood)`, `Cloak`, charcoal/crimson palette                                                                                                   | `Capsule(radius: 0.32, height: 1.06)`      |
   | `hero_warden`                 | `Actor(Biped)`: `height_m: 1.92`, `build_bulk: 1.18`, `Pauldrons`, `Headgear(Helmet)`, `TorsoGarment`, bronze/rust palette                                                                                  | `Capsule(radius: 0.40, height: 1.12)`      |
   | `npc_elder`                   | `Actor(Biped)`: `height_m: 1.70`, `posture_hunch_deg: 10.0`, `TorsoGarment` robe, `Cloak`, warm wool palette                                                                                                | `Capsule(radius: 0.34, height: 1.02)`      |
   | `npc_crypt_keeper`            | `Actor(Biped)`: `height_m: 1.82`, `posture_hunch_deg: 8.0`, `Headgear(Hood)`, `TorsoGarment` robe, `Cloak`, slate/teal palette                                                                              | `Capsule(radius: 0.35, height: 1.12)`      |
   | `monster_goblin`              | `Actor(Biped)`: `height_m: 1.18`, `posture_hunch_deg: 18.0`, `head_ratio: 0.17`, `build_bulk: 0.85`, `Horns`, olive skin/leather                                                                            | `Capsule(radius: 0.25, height: 0.68)`      |
   | `monster_wight`               | `Actor(Biped)`: `height_m: 1.86`, `build_bulk: 0.82`, `Headgear(Crown)`, tattered `Cloak`, pale bone/emissive spectral trim                                                                                 | `Capsule(radius: 0.32, height: 1.22)`      |
   | `monster_dire_wolf` (new)     | `Actor(MultiLegged)`: `leg_pairs: 2`, `body_length_m: 1.55`, `shoulder_height_m: 0.92`, `tail_length_ratio: 0.50`, `QuadrupedGait::Gallop`, `DorsalRidge` ruff, ash fur palette                             | `Capsule(radius: 0.54, height: 0.20)`      |
   | `monster_wyrm` (new)          | `Actor(Serpentine)`: `total_length_m: 4.8`, `body_radius_m: 0.26`, `segment_count: 18`, `SerpentineLocomotion::LateralUndulation`, `Horns`, `DorsalRidge` crest, emerald scale palette                      | `Capsule(radius: 0.57, height: 0.20)`      |
   | `monster_ooze` (new)          | `Actor(Amorphous)`: `core_radius_m: 0.68`, `vertical_squash: 0.72`, `noise_amplitude: 0.22`, `tendril_count: 5`, `has_eye_core: true`, `hover_height_m: 0.0`, translucent acid green with subtle emissive   | `Capsule(radius: 0.68, height: 0.20)`      |
   | `oak_tree`                    | `Tree`: `Spreading`, `BroadCluster`, `height_m: 8.5`, `trunk_radius_m: 0.42`, `crown_radius_m: 3.8`, `phototropism: 0.24`, `gravity_droop: 0.20`, `variant_count: 6`                                        | `Cylinder(radius: 0.45, height: 4.4)`      |
   | `pine_tree` (new)             | `Tree`: `TieredConical`, `NeedleSpray`, `height_m: 11.0`, `trunk_radius_m: 0.36`, `crown_radius_m: 2.6`, `phototropism: 0.35`, `gravity_droop: 0.28`, `variant_count: 6`                                    | `Cylinder(radius: 0.38, height: 5.0)`      |
   | `birch_tree` (new)            | `Tree`: `Columnar`, `SerratedSprig`, `height_m: 8.0`, `trunk_radius_m: 0.24`, `crown_radius_m: 2.1`, `phototropism: 0.32`, `gravity_droop: 0.22`, pale bark `[0.84, 0.82, 0.77, 1.0]`, `variant_count: 5`   | `Cylinder(radius: 0.28, height: 4.2)`      |
   | `dead_tree` (new)             | `Tree`: `BareSkeletal`, `None`, `height_m: 7.2`, `trunk_radius_m: 0.38`, `trunk_twist: 0.65`, `phototropism: 0.05`, `gravity_droop: 0.30`, weathered greywood, `variant_count: 4`                           | `Cylinder(radius: 0.38, height: 4.0)`      |
   | `meadow_shrub`                | `Shrub`: `BroadCluster`, `radius_m: 0.75`, `height_m: 0.80`, `stem_count: 5`, `variant_count: 5`                                                                                                            | `None`                                     |
   | `moss_boulder`                | `Boulder`: `radius_m: 0.80`, `vertical_squash: 0.72`, `jaggedness: 0.24`, `facet_sharpness: 0.50`, mossy top accent, `variant_count: 6`                                                                     | `Sphere(radius: 0.75)`                     |
   | `stone_ruin_pillar`           | `Building`: `Colonnade`, `Open`, `CornerQuoins`, `footprint_m: [1.1, 1.1]`, `wall_height_m: 3.7`, `ruin_factor: 0.35`                                                                                       | `Cylinder(radius: 0.55, height: 4.0)`      |
   | `keep_gate_ruined`            | `Building`: `Compound`, `Crenellated`, `CornerQuoins`, `footprint_m: [3.2, 1.2]`, `wall_height_m: 2.2`, `ruin_factor: 0.72`                                                                                 | `Cuboid(half_extents: (1.60, 0.45, 0.60))` |
   | `keep_gate_tier1`             | `Building`: `Rectilinear`, `FlatParapet`, `TimberFrame`, `footprint_m: [3.4, 1.2]`, `wall_height_m: 2.5`, `ruin_factor: 0.0`                                                                                | `Cuboid(half_extents: (1.70, 1.40, 0.60))` |
   | `keep_gate_tier2`             | `Building`: `Compound`, `Crenellated`, `CornerQuoins`, `footprint_m: [3.6, 1.4]`, `wall_height_m: 4.2`, `stories: 2`, `window_glow: true`, `ruin_factor: 0.0`                                               | `Cuboid(half_extents: (1.80, 2.40, 0.70))` |
   | `keep_barracks_ruined`        | `Building`: `LShape`, `Gabled`, `TimberFrame`, `footprint_m: [3.4, 2.8]`, `wall_height_m: 2.0`, `ruin_factor: 0.68`                                                                                         | `Cuboid(half_extents: (1.70, 0.35, 1.40))` |
   | `keep_barracks_tier1`         | `Building`: `LShape`, `Gabled`, `TimberFrame`, `footprint_m: [3.4, 2.8]`, `wall_height_m: 2.0`, `roof_height_m: 0.9`, `ruin_factor: 0.0`                                                                    | `Cuboid(half_extents: (1.70, 1.10, 1.40))` |
   | `keep_barracks_tier2`         | `Building`: `Compound`, `Hipped`, `CornerQuoins`, `footprint_m: [3.6, 3.0]`, `wall_height_m: 2.8`, `roof_height_m: 1.0`, `stories: 2`, `has_chimney_or_vent: true`, `window_glow: true`, `ruin_factor: 0.0` | `Cuboid(half_extents: (1.80, 1.80, 1.50))` |
   | `keep_library_ruined`         | `Building`: `Tower`, `Dome`, `CornerQuoins`, `footprint_m: [2.6, 2.6]`, `wall_height_m: 2.6`, `ruin_factor: 0.65`                                                                                           | `Cuboid(half_extents: (1.30, 0.55, 1.30))` |
   | `keep_library_tier1`          | `Building`: `Tower`, `Hipped`, `TimberFrame`, `footprint_m: [2.6, 2.6]`, `wall_height_m: 2.6`, `roof_height_m: 0.9`, `ruin_factor: 0.0`                                                                     | `Cuboid(half_extents: (1.30, 1.60, 1.30))` |
   | `keep_library_tier2`          | `Building`: `Tower`, `Dome`, `CornerQuoins`, `footprint_m: [2.8, 2.8]`, `wall_height_m: 4.2`, `roof_height_m: 1.4`, `stories: 2`, `window_glow: true`, `ruin_factor: 0.0`                                   | `Cuboid(half_extents: (1.40, 2.80, 1.40))` |

   - Update
     [outdoor_meadow.ron](../../data/test_campaign/data/areas/outdoor_meadow.ron#L72-L112)
     tree scatter rule to `id: "meadow_trees"` with weighted variants `oak_tree`
     (`0.50`), `birch_tree` (`0.22`), `pine_tree` (`0.18`), and `dead_tree`
     (`0.10`).
   - Remove the `9` replaced rigged actor entries from `TEST_RIGGED_MODELS`
     ([glb_builder.rs](../../crates/acrux-sdk/src/glb_builder.rs#L299-L310),
     `10 -> 1` keeping `hero_knight`) and the `13` converted static entries from
     `TEST_STATIC_MODELS`
     ([glb_builder.rs](../../crates/acrux-sdk/src/glb_builder.rs#L312-L477),
     `23 -> 10` static; `33 -> 11` total `.glb` files), delete those `22` `.glb`
     files from `data/test_campaign/assets/models/`, and update count assertions
     in
     [glb_builder_tests.rs](../../crates/acrux-sdk/tests/glb_builder_tests.rs#L92-L106)
     (`33 -> 11`) and
     [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs#L88)
     (`33 -> 39`).

2. Upgrade new-campaign starter templates to be 100% procedural with zero
   generated `.glb` files (custom `.glb` override authoring is covered in
   `docs/how-to/author_procedural_objects_and_glb_overrides.md`):

   | File                                                                       | Lines            | Required Change                                                                                                                                                                                                                                                                                                                                                  |
   | -------------------------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | [templates/models.ron](../../crates/acrux-sdk/templates/models.ron#L1-L27) | `1-27`           | Remove all `.glb` paths and `animations` bindings; convert `hero` and `villager` to `glb_path: ""`, `procedural: Some(Actor(Biped(...)))` with lowercase `sockets` and `Capsule(radius: 0.35, height: 1.1)`; convert `boulder` to `procedural: Some(Boulder(...))` (`Sphere(radius: 0.8)`); add `oak_tree` (`Tree(...)`, `Cylinder(radius: 0.42, height: 4.4)`). |
   | [templates/area.ron](../../crates/acrux-sdk/templates/area.ron#L5-L26)     | `5-26`           | Add `scatter_tables` rule `id: "starter_trees"` (`variants: [(model_id: "oak_tree", weight: 1.0)]`, `min_spacing_m: 9.0`, `density: 0.65`; excluded by central `14.0 m` `FlattenCircle` spawn pad).                                                                                                                                                              |
   | [scaffold.rs](../../crates/acrux-sdk/src/scaffold.rs#L4-L7)                | `4-7`, `161-180` | Remove `build_rigged_avatar_glb` and `build_static_mesh_glb` imports and all `.glb` writes (`hero.glb`, `villager.glb`, `boulder.glb`), updating the module doc comment to reflect 100% procedural starter models with zero generated `.glb` files.                                                                                                              |

3. Create and update Diataxis documentation (`AGENTS.md` Rules 2, 3, 4, 6):

   | Document Path                                                 | Action & Required Contents                                                                                                                                                                                                                                                                                                                                                                                                                        |
   | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `docs/reference/procedural_objects_and_wind_ron_reference.md` | Create reference spec documenting all `ProceduralModelSpec` structs/enums/ranges (`Tree`, `Shrub`, `Boulder`, `Building`, `Actor` with all 4 `BodyPlan`s, 6 `ActorAttachment`s, and lowercase `snake_case` bone names), `.glb` override precedence, `recommended_collider` formulas, `ScatterVariant`, `WindConfig`, `GrassConfig`, `TreeConfig`, `BuildingConfig`, `StrongholdDefinition::kind`, and WESL `WindField` / `ActorSurface` bindings. |
   | `docs/how-to/author_procedural_objects_and_glb_overrides.md`  | Create task guide covering Fantasy, Desert/Dune, Sci-Fi, and Western RON recipes for trees, buildings, grass layers, and procedural heroes/NPCs/monsters (`Biped`, `MultiLegged`, `Serpentine`, `Amorphous`), SDK Procedural Inspector variant/pose previews, and `.glb` overrides.                                                                                                                                                               |
   | [implementation.md](implementation.md)                        | Append implementation log covering `acrux-domain::procedural`, `acrux-terrain::procgen` (including `actor.rs` and `actor_pose.rs`), `wind_common.wesl`, `foliage_wind.wesl`, `building_weathering.wesl`, `actor_surface.wesl`, `ProceduralModelCache`, `ActorAnimatorPlugin`, and SDK previews.                                                                                                                                                   |
   | [next_plans.md](next_plans.md#L188-L246)                      | Mark `## Trees` and `## Buildings` items `(done)` (keep deferred `StaffRole` follow-up unmarked).                                                                                                                                                                                                                                                                                                                                                 |
   | [README.md](../../README.md#L8-L15)                           | Update procedural feature bullet to include articulated procedural characters and monsters (`Biped`, `MultiLegged`, `Serpentine`, `Amorphous`) alongside trees, shrubs, boulders, buildings, multi-layer grass, and `.glb` overrides.                                                                                                                                                                                                             |

   - Run `make md-lint` across all created and modified `.md` files.

#### 6.3 Configuration Updates

- `data/test_campaign/data/models.ron`,
  `data/test_campaign/data/stronghold.ron`,
  `data/test_campaign/data/areas/outdoor_meadow.ron`,
  `crates/acrux-sdk/templates/models.ron`, and
  `crates/acrux-sdk/templates/area.ron` serve as the validated canonical
  configurations.

#### 6.4 Testing Requirements

- [campaign_validation_tests.rs](../../crates/acrux-sdk/tests/campaign_validation_tests.rs)
  and
  [session_validation_tests.rs](../../crates/acrux-sdk/tests/session_validation_tests.rs):
  table-driven `test_validate_models_procedural_and_glb_override_matrix`
  covering valid procedural-only models (including `Actor`),
  `InvalidProceduralModel`, `ProceduralModelHasRigBindings`,
  `MissingProceduralSocketBone`, `MissingProceduralCollider`
  (`Severity::Warning` on `Tree`/`Boulder`/`Building`/`Actor` with
  `collider: None`; zero findings on `Shrub`), `ProceduralColliderMismatch`
  (`> 35%` height / `> 45%` radius drift on `Actor`),
  `MissingPartyLocomotionClip` exemption for procedural `Actor` party members,
  missing `.glb` overrides, and invalid outdoor config ranges.
- [sdk_builder_tests.rs](../../crates/acrux-sdk/tests/sdk_builder_tests.rs) and
  [builder_integration.rs](../../crates/acrux-client/tests/builder_integration.rs):
  verify `init_campaign` emits zero `.glb` files (all-procedural `hero`,
  `villager`, `boulder`, and `oak_tree`), passes `validate_project` with zero
  findings, packages/installs cleanly, and passes
  `acrux-client --headless-verify`.
- [preview.rs](../../crates/acrux-sdk/src/editor/preview.rs):
  `test_mesh_library_invalidates_procedural_preview_on_trait_edit` and
  `test_preview_mesh_from_actor_rig_applies_pose_deltas`.
- [gui/mod.rs](../../crates/acrux-sdk/src/gui/mod.rs): verify
  `test_draw_every_tab_with_fixture_campaign_keeps_it_unmodified` passes across
  procedural (`Tree`, `Building`, `Actor`) and `.glb` model selections.

#### 6.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `[ ]` to `[x]`
and append `(completed)`.

- [x] `Validator::validate_models`, `validate_party_member`, and
      `CampaignValidationError` (`InvalidProceduralModel`,
      `ProceduralModelHasRigBindings`, `MissingProceduralSocketBone`,
      `MissingProceduralCollider`, `ProceduralColliderMismatch`) implemented and
      tested in `acrux-sdk`. (completed)
- [x] `PreviewMesh::from_proc_object`, `PreviewMesh::from_actor_rig`,
      `MeshLibrary` procedural cache invalidation, `models_tab.rs` Procedural
      Inspector (variant + pose preview, bone list,
      `"Apply Recommended     Collider"`, `.glb` override controls), and
      `area_panels.rs` `"Models"` label complete. (completed)
- [x] `data/test_campaign` (`39` model defs: `28` procedural + `11` `.glb`, with
      `hero_knight` demonstrating `.glb` override on `Actor`) and `acrux-sdk`
      starter templates (`templates/models.ron`, `templates/area.ron`,
      `scaffold.rs`, 100% procedural with zero generated `.glb` files) migrated;
      `22` obsolete `.glb` fixtures removed from `glb_builder.rs` and
      `data/test_campaign/assets/models/`, and count tests updated. (completed)
- [x] `docs/reference/procedural_objects_and_wind_ron_reference.md` and
      `docs/how-to/author_procedural_objects_and_glb_overrides.md` created;
      `docs/explanation/implementation.md`, `docs/explanation/next_plans.md`,
      and `README.md` updated; `make md-lint` passing. (completed)

#### 6.6 Success Criteria

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, and
  `cargo clippy --all-targets --all-features -- -D warnings` exit `0`.
- `cargo test -p acrux-domain --lib`, `cargo test -p acrux-terrain --lib`,
  `cargo test -p acrux-client --lib`, `cargo test -p acrux-sdk --lib`,
  `cargo nextest run --all-features`, and `cargo test --workspace --doc` exit
  `0`.
- `acrux-cli campaign validate --deny-warnings` on `data/test_campaign` exits
  `0` with `0` errors and `0` warnings.
- `make megalint`, `make md-lint`, and `cargo audit --deny warnings` exit `0`
  with zero new crates added to `Cargo.toml`.
