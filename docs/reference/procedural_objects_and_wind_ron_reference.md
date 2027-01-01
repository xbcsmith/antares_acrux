# Procedural Objects and Wind RON Reference

Authoritative schema and shader reference for Acrux's genre-agnostic procedural
3D objects (`data/models.ron`), outdoor area configuration (`data/areas/*.ron`),
stronghold kind slug (`data/stronghold.ron`), and shared WESL wind and material
pipelines. All field names, enum variants, ranges, defaults, shader handles, and
byte sizes match the compiled workspace code.

## Model Manifest and Visual Resolution

Defined in `crates/acrux-domain/src/models.rs`.

### `ModelAssetDef`

| Field            | Type                          | Default           | Notes                                                                                  |
| ---------------- | ----------------------------- | ----------------- | -------------------------------------------------------------------------------------- |
| `id`             | `ContentId`                   | required          | Unique model slug in `models.ron`.                                                     |
| `glb_path`       | `String`                      | `""`              | Campaign-relative `.glb` path. Non-empty (trimmed) overrides `ahmt_path`/`procedural`. |
| `ahmt_path`      | `String`                      | `""`              | Campaign-relative `.ahmt` path for skinned gear/models when `glb_path` is empty.       |
| `procedural`     | `Option<ProceduralModelSpec>` | `None`            | Procedural geometry/material spec used when `glb_path` and `ahmt_path` are empty.      |
| `scene_index`    | `usize`                       | `0`               | GLTF scene index to instantiate.                                                       |
| `scale`          | `f32`                         | `1.0`             | Finite, `> 0.0`.                                                                       |
| `axis_scale`     | `[f32; 3]`                    | `(1.0, 1.0, 1.0)` | Each component finite and `> 0.0`.                                                     |
| `y_offset`       | `f32`                         | `0.0`             | Vertical grounding offset in meters (finite).                                          |
| `yaw_offset_deg` | `f32`                         | `0.0`             | Yaw normalization around `+Y` in degrees (finite).                                     |
| `collider`       | `ColliderSpec`                | `None`            | Physics collider; positive finite dimensions when applicable.                          |
| `sockets`        | `ModelSockets`                | default           | Explicit bone socket overrides (`hand_r`, `hand_l`, `head`, `back`, `chest`, `extra`). |
| `animations`     | `AnimationClips`              | default           | Optional GLTF clip name mappings per `AnimationAction`.                                |

### `ModelVisualSource`

`ModelAssetDef::visual_source(&self) -> Option<ModelVisualSource<'_>>` resolves:

- `ModelVisualSource::Glb { path, scene_index }` when `glb_path.trim()` is
  non-empty.
- `ModelVisualSource::Ahmt { path }` when `glb_path.trim()` is empty and
  `ahmt_path.trim()` is non-empty.
- `ModelVisualSource::Procedural(spec)` when `glb_path.trim()` and
  `ahmt_path.trim()` are empty and `procedural` is `Some(spec)`.
- `None` otherwise (rejected by `ModelDatabase::validate_definition`).

When `glb_path` is non-empty, it must end with `.glb` (case-insensitive). When
`ahmt_path` is non-empty, it must end with `.ahmt` (case-insensitive). If
`procedural` is `Some(spec)`, `spec.validate()` runs even when `glb_path` or
`ahmt_path` overrides it. For procedural `Actor` models,
`ModelAssetDef::resolved_sockets` merges explicit `Some(...)` entries from
`self.sockets` (and all `extra` keys) on top of
`ProceduralModelSpec::default_sockets`.

## Procedural Model Specifications

Defined in `crates/acrux-domain/src/procedural.rs`.

### `ProceduralModelSpec`

Top-level enum stored in `ModelAssetDef::procedural`:

- `Tree(ProceduralTreeSpec)`
- `Shrub(ProceduralShrubSpec)`
- `Boulder(ProceduralBoulderSpec)`
- `Building(ProceduralBuildingSpec)`
- `Actor(ProceduralActorSpec)`

### Shared Enums

| Enum                    | Variants                                                                                                                                                       | Default             |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| `ProceduralSurfaceKind` | `PrimaryBody`, `Foliage`, `StructuralWall`, `Trim`, `Roof`, `Foundation`, `Metal`, `Glazing`, `ActorPrimary`, `ActorSecondary`, `ActorTrim`                    | `PrimaryBody`       |
| `BranchingStyle`        | `Spreading`, `TieredConical`, `Columnar`, `Weeping`, `BareSkeletal`                                                                                            | `Spreading`         |
| `LeafCardPattern`       | `BroadCluster`, `NeedleSpray`, `SerratedSprig`, `HangingCurtain`, `PodCluster`, `SculptedBlob`, `None`                                                         | `BroadCluster`      |
| `GroundcoverShape`      | `CurvedBlade`, `BroadFrond`, `SpikyTuft`, `StalkBulb`, `TallReed`                                                                                              | `CurvedBlade`       |
| `BuildingMassing`       | `Rectilinear`, `LShape`, `Tower`, `Compound`, `Colonnade`                                                                                                      | `Rectilinear`       |
| `RoofStyle`             | `Gabled`, `Hipped`, `FlatParapet`, `Crenellated`, `FalseFront`, `Dome`, `Open`                                                                                 | `Gabled`            |
| `WallTrimStyle`         | `None`, `TimberFrame`, `CornerQuoins`, `RibbedPanels`, `HorizontalSiding`                                                                                      | `None`              |
| `QuadrupedGait`         | `Trot`, `Gallop`, `TripodInsect`, `WaveArachnid`                                                                                                               | `Trot`              |
| `SerpentineLocomotion`  | `LateralUndulation`, `Sidewind`, `CoiledHover`                                                                                                                 | `LateralUndulation` |
| `HeadgearStyle`         | `Helmet`, `Hood`, `PointedHat`, `WideBrim`, `Crown`, `Visor`                                                                                                   | `Helmet`            |
| `HumanoidTemplate`      | `ProceduralLoft`, `FemaleRegular`, `FemaleThin`, `FemaleBrute`, `FemaleShort`, `FemaleStout`, `MaleRegular`, `MaleThin`, `MaleBrute`, `MaleShort`, `MaleStout` | `ProceduralLoft`    |
| `MaterialSlot`          | `Primary`, `Secondary`, `Trim`                                                                                                                                 | `Primary`           |

Color validation rules:

- Standard RGBA fields require every channel to be finite and within
  `0.0..=1.0`.
- Emissive RGBA fields require every channel to be finite and `>= 0.0` (HDR
  values above `1.0` are allowed).

### `ProceduralTreeSpec`

| Field                | Type              | Valid Range   | Default                   |
| -------------------- | ----------------- | ------------- | ------------------------- |
| `branching`          | `BranchingStyle`  | enum          | `Spreading`               |
| `leaf_pattern`       | `LeafCardPattern` | enum          | `BroadCluster`            |
| `seed`               | `u64`             | any           | `1`                       |
| `variant_count`      | `u8`              | `1..=16`      | `4`                       |
| `height_m`           | `f32`             | `1.0..=30.0`  | `7.5`                     |
| `trunk_radius_m`     | `f32`             | `0.05..=3.0`  | `0.38`                    |
| `crown_radius_m`     | `f32`             | `0.4..=15.0`  | `3.2`                     |
| `branch_start_ratio` | `f32`             | `0.15..=0.85` | `0.38`                    |
| `branch_angle_deg`   | `f32`             | `10.0..=85.0` | `42.0`                    |
| `branch_levels`      | `u8`              | `1..=4`       | `3`                       |
| `trunk_twist`        | `f32`             | `0.0..=1.0`   | `0.20`                    |
| `root_flare`         | `f32`             | `0.0..=1.0`   | `0.45`                    |
| `phototropism`       | `f32`             | `-0.5..=1.0`  | `0.22`                    |
| `gravity_droop`      | `f32`             | `0.0..=1.0`   | `0.18`                    |
| `foliage_density`    | `f32`             | `0.0..=2.0`   | `1.0`                     |
| `body_color`         | `[f32; 4]`        | `0.0..=1.0`   | `(0.34, 0.25, 0.17, 1.0)` |
| `body_accent_color`  | `[f32; 4]`        | `0.0..=1.0`   | `(0.24, 0.18, 0.13, 1.0)` |
| `foliage_color`      | `[f32; 4]`        | `0.0..=1.0`   | `(0.20, 0.44, 0.16, 1.0)` |
| `foliage_tip_color`  | `[f32; 4]`        | `0.0..=1.0`   | `(0.34, 0.58, 0.22, 1.0)` |
| `foliage_emissive`   | `[f32; 4]`        | `>= 0.0`      | `(0.0, 0.0, 0.0, 0.0)`    |
| `body_roughness`     | `f32`             | `0.04..=1.0`  | `0.90`                    |
| `body_metallic`      | `f32`             | `0.0..=1.0`   | `0.0`                     |

### `ProceduralShrubSpec`

| Field            | Type              | Valid Range | Default                   |
| ---------------- | ----------------- | ----------- | ------------------------- |
| `leaf_pattern`   | `LeafCardPattern` | not `None`  | `BroadCluster`            |
| `seed`           | `u64`             | any         | `1`                       |
| `variant_count`  | `u8`              | `1..=16`    | `4`                       |
| `radius_m`       | `f32`             | `0.2..=4.0` | `0.75`                    |
| `height_m`       | `f32`             | `0.2..=4.0` | `0.85`                    |
| `stem_count`     | `u8`              | `1..=12`    | `5`                       |
| `foliage_color`  | `[f32; 4]`        | `0.0..=1.0` | `(0.22, 0.48, 0.18, 1.0)` |
| `stem_color`     | `[f32; 4]`        | `0.0..=1.0` | `(0.30, 0.22, 0.15, 1.0)` |
| `emissive_color` | `[f32; 4]`        | `>= 0.0`    | `(0.0, 0.0, 0.0, 0.0)`    |

### `ProceduralBoulderSpec`

| Field                 | Type       | Valid Range   | Default                   |
| --------------------- | ---------- | ------------- | ------------------------- |
| `seed`                | `u64`      | any           | `1`                       |
| `variant_count`       | `u8`       | `1..=16`      | `4`                       |
| `radius_m`            | `f32`      | `0.15..=12.0` | `0.85`                    |
| `vertical_squash`     | `f32`      | `0.25..=2.5`  | `0.72`                    |
| `jaggedness`          | `f32`      | `0.0..=0.65`  | `0.22`                    |
| `facet_sharpness`     | `f32`      | `0.0..=1.0`   | `0.45`                    |
| `base_color`          | `[f32; 4]` | `0.0..=1.0`   | `(0.46, 0.45, 0.43, 1.0)` |
| `top_accent_color`    | `[f32; 4]` | `0.0..=1.0`   | `(0.28, 0.44, 0.22, 1.0)` |
| `top_accent_coverage` | `f32`      | `0.0..=1.0`   | `0.35`                    |
| `roughness`           | `f32`      | `0.04..=1.0`  | `0.88`                    |
| `metallic`            | `f32`      | `0.0..=1.0`   | `0.0`                     |
| `emissive_color`      | `[f32; 4]` | `>= 0.0`      | `(0.0, 0.0, 0.0, 0.0)`    |

### `ProceduralBuildingSpec`

`ProceduralModelSpec::variant_count()` always returns `1` for buildings.

| Field                 | Type              | Valid Range  | Default                   |
| --------------------- | ----------------- | ------------ | ------------------------- |
| `massing`             | `BuildingMassing` | enum         | `Rectilinear`             |
| `roof_style`          | `RoofStyle`       | enum         | `Gabled`                  |
| `wall_trim`           | `WallTrimStyle`   | enum         | `TimberFrame`             |
| `seed`                | `u64`             | any          | `1`                       |
| `footprint_m`         | `[f32; 2]`        | `0.5..=40.0` | `(4.0, 4.0)`              |
| `bay_width_m`         | `f32`             | `1.0..=8.0`  | `2.5`                     |
| `wall_height_m`       | `f32`             | `0.4..=30.0` | `3.0`                     |
| `roof_height_m`       | `f32`             | `0.0..=15.0` | `1.4`                     |
| `stories`             | `u8`              | `1..=6`      | `1`                       |
| `foundation_height_m` | `f32`             | `0.0..=3.0`  | `0.30`                    |
| `foundation_skirt_m`  | `f32`             | `0.2..=4.0`  | `1.20`                    |
| `ruin_factor`         | `f32`             | `0.0..=1.0`  | `0.0`                     |
| `eave_overhang_m`     | `f32`             | `0.0..=1.5`  | `0.25`                    |
| `has_door`            | `bool`            | bool         | `true`                    |
| `window_rows`         | `u8`              | `0..=6`      | `1`                       |
| `window_cols`         | `u8`              | `0..=8`      | `2`                       |
| `has_chimney_or_vent` | `bool`            | bool         | `false`                   |
| `window_glow`         | `bool`            | bool         | `false`                   |
| `wall_color`          | `[f32; 4]`        | `0.0..=1.0`  | `(0.62, 0.56, 0.46, 1.0)` |
| `trim_color`          | `[f32; 4]`        | `0.0..=1.0`  | `(0.32, 0.23, 0.15, 1.0)` |
| `roof_color`          | `[f32; 4]`        | `0.0..=1.0`  | `(0.38, 0.24, 0.18, 1.0)` |
| `foundation_color`    | `[f32; 4]`        | `0.0..=1.0`  | `(0.44, 0.43, 0.41, 1.0)` |
| `metal_color`         | `[f32; 4]`        | `0.0..=1.0`  | `(0.30, 0.31, 0.33, 1.0)` |
| `window_emissive`     | `[f32; 4]`        | `>= 0.0`     | `(0.95, 0.72, 0.34, 1.0)` |
| `wall_roughness`      | `f32`             | `0.04..=1.0` | `0.86`                    |
| `wall_metallic`       | `f32`             | `0.0..=1.0`  | `0.0`                     |
| `roof_roughness`      | `f32`             | `0.04..=1.0` | `0.80`                    |
| `roof_metallic`       | `f32`             | `0.0..=1.0`  | `0.0`                     |

### `ProceduralActorSpec` and `ActorMaterialSpec`

`ActorMaterialSpec` fields: `base_color` (`[f32; 4]`, `0.0..=1.0`), `roughness`
(`f32`, `0.04..=1.0`), `metallic` (`f32`, `0.0..=1.0`), `emissive` (`[f32; 4]`,
`>= 0.0`). Default values are `(0.55, 0.50, 0.45, 1.0)`, `0.78`, `0.0`,
`(0.0, 0.0, 0.0, 0.0)`.

`ProceduralActorSpec` fields:

| Field               | Type                   | Valid Range | Default                                                     |
| ------------------- | ---------------------- | ----------- | ----------------------------------------------------------- |
| `body_plan`         | `BodyPlan`             | enum        | `Biped(BipedSpec::default())`                               |
| `seed`              | `u64`                  | any         | `1`                                                         |
| `variant_count`     | `u8`                   | `1..=16`    | `4`                                                         |
| `primary`           | `ActorMaterialSpec`    | valid slot  | color `(0.68, 0.56, 0.46, 1.0)`, rough `0.78`, metal `0.0`  |
| `secondary`         | `ActorMaterialSpec`    | valid slot  | color `(0.32, 0.38, 0.46, 1.0)`, rough `0.85`, metal `0.0`  |
| `trim`              | `ActorMaterialSpec`    | valid slot  | color `(0.58, 0.48, 0.30, 1.0)`, rough `0.45`, metal `0.35` |
| `attachments`       | `Vec<ActorAttachment>` | len `<= 8`  | `[]`                                                        |
| `ground_weathering` | `f32`                  | `0.0..=1.0` | `0.25`                                                      |

### `BodyPlan` Variants

#### `Biped(BipedSpec)`

| Field                  | Type               | Valid Range    | Default          |
| ---------------------- | ------------------ | -------------- | ---------------- |
| `template`             | `HumanoidTemplate` | enum           | `ProceduralLoft` |
| `template_path`        | `Option<String>`   | `.ahmt` path   | `None`           |
| `height_m`             | `f32`              | `0.40..=4.50`  | `1.80`           |
| `head_ratio`           | `f32`              | `0.08..=0.25`  | `0.13`           |
| `torso_ratio`          | `f32`              | `0.22..=0.45`  | `0.32`           |
| `leg_ratio`            | `f32`              | `0.30..=0.58`  | `0.48`           |
| `shoulder_width_ratio` | `f32`              | `0.14..=0.45`  | `0.25`           |
| `hip_width_ratio`      | `f32`              | `0.10..=0.35`  | `0.17`           |
| `arm_length_ratio`     | `f32`              | `0.25..=0.55`  | `0.42`           |
| `build_bulk`           | `f32`              | `0.50..=2.20`  | `1.0`            |
| `posture_hunch_deg`    | `f32`              | `-15.0..=45.0` | `0.0`            |
| `tail_length_ratio`    | `f32`              | `0.0..=1.20`   | `0.0`            |

Invariant: `head_ratio + torso_ratio + leg_ratio <= 1.15`.

#### `MultiLegged(MultiLeggedSpec)`

| Field               | Type            | Valid Range   | Default |
| ------------------- | --------------- | ------------- | ------- |
| `body_length_m`     | `f32`           | `0.30..=6.0`  | `1.35`  |
| `shoulder_height_m` | `f32`           | `0.15..=3.5`  | `0.85`  |
| `body_radius_m`     | `f32`           | `0.08..=1.5`  | `0.26`  |
| `leg_pairs`         | `u8`            | `2..=4`       | `2`     |
| `neck_length_ratio` | `f32`           | `0.05..=0.80` | `0.28`  |
| `head_scale`        | `f32`           | `0.40..=2.0`  | `1.0`   |
| `tail_length_ratio` | `f32`           | `0.0..=1.50`  | `0.45`  |
| `gait`              | `QuadrupedGait` | enum          | `Trot`  |

#### `Serpentine(SerpentineSpec)`

| Field            | Type                   | Valid Range   | Default             |
| ---------------- | ---------------------- | ------------- | ------------------- |
| `total_length_m` | `f32`                  | `0.60..=14.0` | `3.60`              |
| `body_radius_m`  | `f32`                  | `0.05..=1.20` | `0.22`              |
| `taper_power`    | `f32`                  | `0.30..=2.50` | `1.10`              |
| `segment_count`  | `u8`                   | `12..=24`     | `16`                |
| `head_scale`     | `f32`                  | `0.60..=2.50` | `1.25`              |
| `locomotion`     | `SerpentineLocomotion` | enum          | `LateralUndulation` |

#### `Amorphous(AmorphousSpec)`

| Field             | Type   | Valid Range  | Default |
| ----------------- | ------ | ------------ | ------- |
| `core_radius_m`   | `f32`  | `0.20..=3.0` | `0.65`  |
| `vertical_squash` | `f32`  | `0.35..=2.0` | `0.80`  |
| `noise_amplitude` | `f32`  | `0.0..=0.50` | `0.18`  |
| `tendril_count`   | `u8`   | `0..=8`      | `4`     |
| `has_eye_core`    | `bool` | bool         | `true`  |
| `hover_height_m`  | `f32`  | `0.0..=2.0`  | `0.0`   |

### `ActorAttachment`

Up to `8` attachments per `ProceduralActorSpec`. Every variant takes
`material: MaterialSlot`.

| Variant        | Fields and Valid Ranges                                                                                          | Mount Bone |
| -------------- | ---------------------------------------------------------------------------------------------------------------- | ---------- |
| `TorsoGarment` | `length_ratio: f32` (`0.30..=1.25`), `flare: f32` (`0.0..=1.0`), `material`                                      | torso/hips |
| `Pauldrons`    | `scale: f32` (`0.30..=2.50`), `material`                                                                         | upper arms |
| `Cloak`        | `length_ratio: f32` (`0.25..=1.30`), `width_ratio: f32` (`0.40..=1.60`), `tatter: f32` (`0.0..=1.0`), `material` | `back`     |
| `Headgear`     | `style: HeadgearStyle`, `material`                                                                               | `head`     |
| `Horns`        | `count: u8` (`1..=4`), `length_m: f32` (`0.05..=1.50`), `curve: f32` (`-1.0..=1.0`), `material`                  | `head`     |
| `DorsalRidge`  | `count: u8` (`2..=12`), `height_m: f32` (`0.04..=1.00`), `material`                                              | torso/body |

### Canonical Actor Bones and Default Sockets

`ProceduralModelSpec::expected_bone_names()` emits lowercase `snake_case` bone
names; `default_sockets()` maps logical equipment slots to bones:

| BodyPlan      | Bones                                                                                                                                                                                                        | Default Sockets (`hand_r`, `hand_l`, `head`, `back`, `chest`) |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| `Biped`       | `root`, `hips`, `spine`, `chest`, `neck`, `head`, `back`, `upper_arm_{l,r}`, `forearm_{l,r}`, `hand_{l,r}`, `thigh_{l,r}`, `shin_{l,r}`, `foot_{l,r}`, plus `tail_01..tail_03` if `tail_length_ratio > 0.01` | `hand_r`, `hand_l`, `head`, `back`, `chest`                   |
| `MultiLegged` | `root`, `hips`, `spine`, `chest`, `neck`, `head`, `back`, `leg_{hip,knee,foot}_{i}_{l,r}` (`0..leg_pairs`), plus `tail_01..tail_03` if `tail_length_ratio > 0.01`                                            | `None`, `None`, `head`, `back`, `chest`                       |
| `Serpentine`  | `root`, `head`, `mouth`, `body_01..body_{segment_count:02}`                                                                                                                                                  | `None`, `None`, `head`, `body_02`, `body_01`                  |
| `Amorphous`   | `root`, `center_mass`, optional `head` (if `has_eye_core`), `tendril_00..tendril_{tendril_count - 1:02}`                                                                                                     | `None`, `None`, `center_mass`, `center_mass`, `center_mass`   |

### Recommended Colliders and Drift Check

`ProceduralModelSpec::recommended_collider()` computes:

- `Tree`: `Cylinder` with `radius = trunk_radius_m` and
  `height = (height_m * branch_start_ratio.max(0.45)).max(1.5)`.
- `Shrub`: `None`.
- `Boulder`: `Sphere` with `radius = radius_m`.
- `Building`: `Cuboid` with `half_extents` equal to half the outer footprint in
  X/Z and `(foundation_height_m + wall_height_m + roof_height_m) * 0.5` in Y.
- `Actor`: `Capsule` sized from the active `BodyPlan`.

`validate_collider(collider)` checks procedural `Actor` colliders only (ignoring
`ColliderSpec::None`): non-`Capsule` shapes are flagged, and capsules drifting
more than `35%` in total height (`height + 2 * radius`) or `45%` in radius
return a descriptive warning message.

## Outdoor Area Configuration (`data/areas/*.ron`)

Defined in `crates/acrux-domain/src/areas.rs`.

### `OutdoorGeneratorConfig`

`OutdoorGeneratorConfig` requires explicit `wind`, `grass`, `trees`,
`buildings`, and `sky` sections in RON (none of those five carry
`#[serde(default)]`).

| Field                  | Type                   | Default  | Notes                                     |
| ---------------------- | ---------------------- | -------- | ----------------------------------------- |
| `seed`                 | `u64`                  | required | Deterministic 64-bit world seed.          |
| `chunk_size_m`         | `f32`                  | `32.0`   | Square chunk edge length in meters.       |
| `vertex_resolution`    | `u32`                  | `33`     | Vertices per chunk edge (`32x32` quads).  |
| `stream_radius_chunks` | `u32`                  | `1`      | Active radius (`1` = `3x3`, `2` = `5x5`). |
| `noise`                | `TerrainNoiseConfig`   | default  | `#[serde(default)]`.                      |
| `biome_splat_layers`   | `Vec<BiomeSplatLayer>` | `[]`     | `#[serde(default)]`, up to 4 layers.      |
| `scatter_tables`       | `Vec<ScatterRule>`     | `[]`     | `#[serde(default)]`.                      |
| `stamps`               | `Vec<TerrainStamp>`    | `[]`     | `#[serde(default)]`.                      |
| `wind`                 | `WindConfig`           | required | Shared wind field for all wind shaders.   |
| `grass`                | `GrassConfig`          | required | Multi-layer GPU-instanced groundcover.    |
| `trees`                | `TreeConfig`           | required | Procedural tree/shrub shading and LOD.    |
| `buildings`            | `BuildingConfig`       | required | Procedural building weathering and LOD.   |
| `sky`                  | `SkyConfig`            | required | Day/night sky and celestial bodies.       |

### `TerrainNoiseConfig`

| Field                   | Type  | Range/Constraint                        | Default |
| ----------------------- | ----- | --------------------------------------- | ------- |
| `octaves`               | `u32` | `>= 1`                                  | `5`     |
| `frequency`             | `f32` | cycles/m                                | `0.015` |
| `lacunarity`            | `f32` | multiplier                              | `2.0`   |
| `persistence`           | `f32` | multiplier                              | `0.5`   |
| `amplitude`             | `f32` | meters                                  | `14.0`  |
| `base_elevation`        | `f32` | meters                                  | `2.0`   |
| `moisture_frequency`    | `f32` | cycles/m                                | `0.008` |
| `temperature_frequency` | `f32` | cycles/m                                | `0.006` |
| `domain_warp_strength`  | `f32` | meters (`0.0` off; `#[serde(default)]`) | `4.0`   |
| `terrace_steps`         | `f32` | `0.0..=24.0` (`0.0` off)                | `0.0`   |
| `cliff_slope_deg`       | `f32` | `10.0..=85.0`                           | `36.0`  |

### `ScatterVariant` and `ScatterRule`

`ScatterVariant`: `model_id: ContentId`, `weight: f32` (positive relative
weight).

`ScatterRule`:

| Field             | Type                  | Default  | Notes                                            |
| ----------------- | --------------------- | -------- | ------------------------------------------------ |
| `id`              | `ContentId`           | required | Unique rule id within the area.                  |
| `variants`        | `Vec<ScatterVariant>` | required | Weighted candidates selected per instance.       |
| `min_spacing_m`   | `f32`                 | required | Bridson Poisson-disc minimum spacing in meters.  |
| `density`         | `f32`                 | `1.0`    | Acceptance probability in `[0.0, 1.0]`.          |
| `scale_range`     | `(f32, f32)`          | required | Inclusive uniform `(min_scale, max_scale)`.      |
| `slope_range_deg` | `(f32, f32)`          | required | Inclusive allowed slope degrees.                 |
| `elevation_range` | `(f32, f32)`          | required | Inclusive allowed elevation in meters.           |
| `moisture_range`  | `(f32, f32)`          | required | Inclusive allowed moisture in `[0.0, 1.0]`.      |
| `align_to_normal` | `bool`                | `false`  | Tilt up-vector to terrain surface normal.        |
| `random_yaw`      | `bool`                | `true`   | Deterministic yaw in `[0, 2*pi)`.                |
| `seed_salt`       | `u64`                 | `0`      | Mixed into the per-chunk deterministic RNG seed. |

### `WindConfig`

| Field            | Type       | Valid Range  | Default        |
| ---------------- | ---------- | ------------ | -------------- |
| `enabled`        | `bool`     | bool         | `true`         |
| `direction`      | `[f32; 2]` | non-zero XZ  | `(0.80, 0.60)` |
| `strength`       | `f32`      | `0.0..=2.0`  | `0.18`         |
| `speed`          | `f32`      | `0.0..=10.0` | `1.80`         |
| `gust_strength`  | `f32`      | `0.0..=2.0`  | `0.35`         |
| `gust_frequency` | `f32`      | `0.01..=5.0` | `0.24`         |
| `turbulence`     | `f32`      | `0.0..=2.0`  | `0.30`         |

### `GrassConfig` and `GrassLayerConfig`

`GrassConfig`: `enabled: bool` (default `true`), `layers: Vec<GrassLayerConfig>`
(default `[GrassLayerConfig::default()]`; non-empty with unique `id` values when
enabled).

`GrassLayerConfig`:

| Field                | Type               | Valid Range   | Default                   |
| -------------------- | ------------------ | ------------- | ------------------------- |
| `id`                 | `ContentId`        | unique slug   | `"meadow_turf"`           |
| `shape`              | `GroundcoverShape` | enum          | `CurvedBlade`             |
| `blades_per_chunk`   | `u32`              | `0..=20_000`  | `2400`                    |
| `blades_per_patch`   | `u32`              | `1..=64`      | `15`                      |
| `patch_radius_m`     | `f32`              | `0.05..=2.0`  | `0.34`                    |
| `blade_height`       | `f32`              | `0.05..=4.0`  | `0.38`                    |
| `blade_width`        | `f32`              | `0.005..=1.0` | `0.045`                   |
| `blade_arch`         | `f32`              | `0.0..=1.5`   | `0.30`                    |
| `tip_taper`          | `f32`              | `0.0..=1.0`   | `0.12`                    |
| `tint_color`         | `[f32; 4]`         | `0.0..=1.0`   | `(0.27, 0.48, 0.18, 1.0)` |
| `root_color`         | `[f32; 4]`         | `0.0..=1.0`   | `(0.10, 0.20, 0.08, 1.0)` |
| `tip_color`          | `[f32; 4]`         | `0.0..=1.0`   | `(0.42, 0.64, 0.24, 1.0)` |
| `emissive_color`     | `[f32; 4]`         | `>= 0.0`      | `(0.0, 0.0, 0.0, 0.0)`    |
| `ground_color_blend` | `f32`              | `0.0..=1.0`   | `0.75`                    |
| `wind_stiffness`     | `f32`              | `0.1..=3.0`   | `1.0`                     |
| `min_elevation`      | `f32`              | meters        | `0.7`                     |
| `max_elevation`      | `f32`              | meters        | `18.0`                    |
| `max_slope_deg`      | `f32`              | `0.0..=90.0`  | `34.0`                    |
| `moisture_range`     | `(f32, f32)`       | `[0.0, 1.0]`  | `(0.0, 1.0)`              |

### `TreeConfig`

| Field                  | Type       | Valid Range   | Default                |
| ---------------------- | ---------- | ------------- | ---------------------- |
| `enabled`              | `bool`     | bool          | `true`                 |
| `trunk_sway_scale`     | `f32`      | `0.0..=3.0`   | `1.0`                  |
| `leaf_flutter_scale`   | `f32`      | `0.0..=3.0`   | `1.0`                  |
| `canopy_tint`          | `[f32; 4]` | `0.0..=1.0`   | `(1.0, 1.0, 1.0, 1.0)` |
| `sun_translucency`     | `f32`      | `0.0..=1.0`   | `0.35`                 |
| `crown_ao_strength`    | `f32`      | `0.0..=1.0`   | `0.65`                 |
| `lod1_distance_chunks` | `u32`      | `1..=8`       | `2`                    |
| `cast_shadows`         | `bool`     | bool          | `true`                 |
| `alpha_cutoff`         | `f32`      | `0.05..=0.95` | `0.45`                 |

### `BuildingConfig`

| Field                        | Type       | Valid Range  | Default                   |
| ---------------------------- | ---------- | ------------ | ------------------------- |
| `enabled`                    | `bool`     | bool         | `true`                    |
| `wall_tint`                  | `[f32; 4]` | `0.0..=1.0`  | `(1.0, 1.0, 1.0, 1.0)`    |
| `roof_tint`                  | `[f32; 4]` | `0.0..=1.0`  | `(1.0, 1.0, 1.0, 1.0)`    |
| `weathering`                 | `f32`      | `0.0..=1.0`  | `0.25`                    |
| `ground_weathering_color`    | `[f32; 4]` | `0.0..=1.0`  | `(0.22, 0.36, 0.16, 1.0)` |
| `ground_weathering_height_m` | `f32`      | `0.0..=4.0`  | `0.85`                    |
| `snow_coverage`              | `f32`      | `0.0..=1.0`  | `0.0`                     |
| `foundation_overgrowth`      | `f32`      | `0.0..=2.0`  | `1.0`                     |
| `window_glow_intensity`      | `f32`      | `0.0..=10.0` | `1.5`                     |
| `lod1_distance_chunks`       | `u32`      | `1..=8`      | `2`                       |
| `cast_shadows`               | `bool`     | bool         | `true`                    |

## Stronghold Holding Kind (`data/stronghold.ron`)

Defined in `crates/acrux-domain/src/stronghold.rs`.

`StrongholdDefinition::kind` is a required `ContentId` slug representing the
campaign-authored holding type (for example `"keep"`, `"sietch"`, or `"ranch"`),
replacing any fixed genre enum. `StaffRole` variants (`Marshal`, `Steward`,
`Spymaster`, `Arcanist`, `Chaplain`, `Merchant`) remain fixed pending follow-up
customization.

## Embedded WESL Shaders and GPU Uniforms

Defined in
`crates/acrux-client/src/{wind,foliage_material,building_material,actor_material,grass}.rs`.

### Shader Handles and Embedded Paths

| Shader                     | Handle Constant                     | UUID                                   | Embedded Path                                      | Import / Hooks                                                              |
| -------------------------- | ----------------------------------- | -------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------- |
| `wind_common.wesl`         | `WIND_COMMON_SHADER_HANDLE`         | `7c81e3a4-52b9-4e18-9d04-6a17c92f5b10` | `embedded://acrux_client/wind_common.wesl`         | Imported as `acrux_client::wind_common`.                                    |
| `foliage_wind.wesl`        | `FOLIAGE_WIND_SHADER_HANDLE`        | `b39e41d2-68c0-4a57-8e23-1d9054f7a8c1` | `embedded://acrux_client/foliage_wind.wesl`        | Imports `wind_common`; vertex, fragment, prepass vertex, deferred fragment. |
| `building_weathering.wesl` | `BUILDING_WEATHERING_SHADER_HANDLE` | `e15c82b4-7a3d-4c91-8f20-3b64e9a15d72` | `embedded://acrux_client/building_weathering.wesl` | Imports `wind_common`; fragment, deferred fragment.                         |
| `actor_surface.wesl`       | `ACTOR_SURFACE_SHADER_HANDLE`       | `c4a7f18e-91b2-4d63-8c15-2e7094a63f48` | `embedded://acrux_client/actor_surface.wesl`       | Imports `wind_common`; vertex, fragment, prepass vertex, deferred fragment. |
| `grass_instanced.wgsl`     | `GRASS_INSTANCED_SHADER_HANDLE`     | `4a27d8e1-9c3b-4d62-b15a-8e09142c7f33` | `embedded://acrux_client/grass_instanced.wesl`     | Imports `wind_common`; custom instanced `Opaque3d` render pipeline.         |

### Uniform Layouts and Sizes

| Uniform Struct              | Size    | Binding                                                | Layout                                                                                                                                                                                                                                    |
| --------------------------- | ------- | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `WindFieldUniform`          | `32` B  | nested                                                 | `direction: [f32; 2]`, `speed`, `strength`, `gust_strength`, `gust_frequency`, `turbulence`, `elapsed_time` (fallback direction `[1.0, 0.0]`; `strength = 0.0` when disabled).                                                            |
| `WindFieldShaderUniform`    | `32` B  | nested                                                 | `encase` mirror with `direction: Vec2` and identical scalar order.                                                                                                                                                                        |
| `FoliageWindUniform`        | `80` B  | `@group(constants::MATERIAL_BIND_GROUP) @binding(100)` | `wind` (`0..32`), `foliage_params: (trunk_sway_scale, leaf_flutter_scale, sun_translucency, crown_ao_strength)` (`32..48`), `canopy_tint` (`48..64`), `emissive_tint` (`64..80`).                                                         |
| `BuildingWeatheringUniform` | `48` B  | `@group(constants::MATERIAL_BIND_GROUP) @binding(100)` | `ground_weathering_color` (`0..16`), `weather_params: (weathering, ground_weathering_height_m, snow_coverage, 0.0)` (`16..32`), `surface_tint` (`32..48`).                                                                                |
| `ActorSurfaceUniform`       | `64` B  | `@group(constants::MATERIAL_BIND_GROUP) @binding(100)` | `wind` (`0..32`), `ground_weathering_color` (`32..48`), `surface_params: (ground_weathering_strength, ground_weathering_height_m, snow_coverage, 0.0)` (`48..64`).                                                                        |
| `GrassWindUniform`          | `176` B | `@group(3) @binding(0)`                                | `wind` (`0..32`), `tint_color` (`32..48`), `emissive_color` (`48..64`), `fade_params: (fade_start_m, fade_end_m, interactor_count, bend_radius_m)` (`64..80`), `interactors: [[f32; 4]; 6]` (`80..176`).                                  |
| `GrassInstanceGpu`          | `48` B  | vertex buffer slot 1, `@location(8..=13)`              | `position: [f32; 3]` (`@location(8)`), `phase: f32` (`@location(9)`), `normal: [f32; 3]` (`@location(10)`), `scale: f32` (`@location(11)`), `rotation_y: f32` (`@location(12)`), `ground_color: [f32; 3]` (`@location(13)`, offset `36`). |

`advance_wind_clock` increments `WindSettings::elapsed_time` only while
`wind.enabled` is `true` and `ScreenState::time_frozen()` is `false`.
`sync_actor_surface_materials` copies global wind, weathering color/height, and
snow coverage into every `ActorSurfaceMaterial` while preserving per-material
`surface_params.x` (`ground_weathering_strength`).

### `UV_1` (`uv_b`) Channel Contracts

- `foliage_wind.wesl`: `uv_b.x` = trunk/limb sway weight, `uv_b.y` = leaf
  flutter weight (and backlit translucency / canopy tint mask).
- `building_weathering.wesl`: `uv_b.x` = height above ground for lower-wall
  moss/grime blend (`world_pos.y` fallback when `VERTEX_UVS_B` is absent).
- `actor_surface.wesl`: `uv_b.x` = `rest_root_y` for boot/hem weathering,
  `uv_b.y` = `cloth_wind_weight` (also disables back-face normal flipping for
  open cloth sheets).
- `grass_instanced.wgsl`: `uv_b.x` = `1.0 / wind_stiffness.max(0.1)`, `uv_b.y` =
  emissive boost (`t` when layer emissive RGB > 0, else `0.0`).

### Leaf Atlas and Groundcover Geometry

`build_leaf_atlas_image()` generates a `512x256` `Rgba8UnormSrgb` texture in a
`3x2` grid of `170x128` cells with `LEAF_ATLAS_INSET_TEXELS = 2.0`:

| Pattern          | Cell `(col, row)` | Contents                                |
| ---------------- | ----------------- | --------------------------------------- |
| `BroadCluster`   | `(0, 0)`          | 18 radiating broadleaf leaves on twigs  |
| `NeedleSpray`    | `(1, 0)`          | 26 radiating conifer needles            |
| `SerratedSprig`  | `(2, 0)`          | 16 alternating serrated leaflets        |
| `HangingCurtain` | `(0, 1)`          | 20 drooping leaves on 5 strands         |
| `PodCluster`     | `(1, 1)`          | 14 seed pods on forked twigs            |
| `SculptedBlob`   | `(2, 1)`          | Solid opaque white cell                 |
| `None`           | none              | `leaf_atlas_uv_rect` returns `[0.0; 4]` |

All five alpha-cutout cells run BFS nearest-opaque RGB dilation while keeping
`alpha == 0` so mipmaps avoid dark fringes.

Per-blade patch geometry in `build_grass_patch_mesh`
(`MAX_GRASS_INTERACTORS = 6`, `DEFAULT_GRASS_PATCH_RADIUS_M = 0.34`,
`DEFAULT_GRASS_FADE_START_M = 42.0`, `DEFAULT_GRASS_FADE_END_M = 60.0`,
`DEFAULT_GRASS_BEND_RADIUS_M = 1.05`):

| `GroundcoverShape` | Vertices / Blade | Indices / Blade |
| ------------------ | ---------------- | --------------- |
| `CurvedBlade`      | `7`              | `15`            |
| `BroadFrond`       | `9`              | `21`            |
| `SpikyTuft`        | `5`              | `9`             |
| `StalkBulb`        | `13`             | `39`            |
| `TallReed`         | `9`              | `21`            |
