# Acrux Implementation Log

This document tracks implemented architecture, crates, data schemas, and
verification results across the Acrux development phases.

## Workspace Bootstrap (Minimal Phase 0 Prerequisites)

To support Phase 1 without carrying over procedural-object or grid-coupled debt
from Antares, the root Cargo workspace was initialized using Rust `2024`
edition, resolver `3`, and workspace-wide lint gates denying `unsafe_code`,
`clippy::unwrap_used`, `clippy::expect_used`, and
`clippy::let_underscore_must_use`.

- **`crates/acrux-domain`**: Engine-independent RPG and spatial value types with
  zero Bevy dependencies:
  - `types.rs`: Validated lowercase slug [`ContentId`], UUIDv7 [`EntityUid`],
    meter-scale [`WorldPos`], [`DisplayUnit`] (`Meters` and `Feet` with
    `1.5 m = 5 ft` tactical equivalence), [`GameTime`], [`TimeOfDay`], and
    [`DiceRoll`].
  - `path_security.rs`: Campaign-relative path traversal guards
    (`validate_campaign_relative_path`, `validate_identifier`,
    `validate_filename_component`) including canonical symlink escape checks.
  - `campaign.rs`: [`CampaignMetadata`] (`campaign.ron`) and [`GameConfig`]
    (`config.ron`).
- **Workspace crate graph**: Created `acrux-domain`, `acrux-protocol`,
  `acrux-script`, `acrux-sim`, `acrux-terrain`, `acrux-nav`, `acrux-sdk`,
  `acrux-client`, `acrux-cli`, and `acrux-builder`.

---

## Phase 1: Procedural Environments and GLTF 2.0 Asset Pipeline

### 1. GLTF 2.0 Model Database and SDK Validator

- **`crates/acrux-domain/src/models.rs`**: Implemented [`ModelDatabase`]
  (`models.ron`) mapping [`ContentId`] slugs to [`ModelAssetDef`] records:
  - Campaign-relative `.glb` path and `scene_index`.
  - Uniform `scale`, per-axis `axis_scale`, vertical `y_offset`, and
    `yaw_offset_deg` normalization.
  - Physics [`ColliderSpec`] (`Capsule`, `Cuboid`, `Cylinder`, `Sphere`,
    `Trimesh`, `None`).
  - Skeleton bone [`ModelSockets`] (`hand_r`, `hand_l`, `head`, `back`, `chest`,
    plus extensible custom sockets).
  - Named [`AnimationClips`] covering all 10 gameplay [`AnimationAction`] states
    (`idle`, `walk`, `run`, `interact`, `combat_idle`, `attack_melee`,
    `attack_ranged`, `cast`, `hit`, `die`).
- **`crates/acrux-domain/src/areas.rs`**: Implemented [`AreaDefinition`]
  (`data/areas/*.ron`) supporting:
  - `AreaGenerator::Outdoor` (`seed`, `chunk_size_m`, `vertex_resolution`,
    `stream_radius_chunks`, multi-octave `TerrainNoiseConfig`,
    `biome_splat_layers`, `scatter_tables`, `stamps`, `GrassConfig`,
    `SkyConfig`).
  - `AreaGenerator::DungeonWfc` (`seed`, `tile_size_m`, `level_height_m`,
    `grid_bounds`, `kit_registry`, `socket_connections`, `pinned_rooms`).
  - Shared area authoring entities: `placed_structures`, `lights`, `triggers`,
    `waypoints`, and animated `.glb` `actors` with equipped socket items.
- **`crates/acrux-sdk/src/`**:
  - `database.rs`: [`ContentDatabase::load_campaign`] loading `campaign.ron`,
    `config.ron`, `data/models.ron`, and sorted `data/areas/*.ron`.
  - `validation.rs` and `validation_areas.rs`: [`Validator`] verifying safe
    campaign-relative `.glb` paths, file existence, GLTF 2.0 binary parsing via
    `gltf`, scene index bounds, declared socket bone node existence, declared
    animation clip existence, area parameters, WFC pinned cell bounds, and all
    cross-referenced `model_id`s.
  - `glb_builder.rs` and `glb_bin.rs`: Pure-Rust GLTF 2.0 `.glb` binary writer
    generating spec-compliant static PBR meshes and a rigged humanoid avatar
    (`hero_knight.glb`) with a 7-bone skeleton (`root`, `hips`, `chest`, `head`,
    `back`, `hand_r`, `hand_l`) and all 10 named animation tracks.
- **`crates/acrux-cli/src/main.rs`**: Implemented `acrux-cli campaign validate`
  and `acrux-cli campaign generate-test-glbs`.

### 2. Procedural Terrain, Stamps, Scatter, and WFC Dungeons

Implemented in **`crates/acrux-terrain/src/`**:

- **`stamps.rs`**: Non-destructive authorial terrain modifiers (`FlattenCircle`,
  yaw-rotated `FlattenRect`, Catmull-Rom `RoadSpline`, `WaterLevel`), road mask
  evaluation, water elevation queries, and scatter exclusion masks.
- **`heightmap.rs` and `chunk_mesh.rs`**: Deterministic [`TerrainSampler`]
  combining `noiz` (`0.6`) multi-octave FBM + domain warp and `noise` (`0.9`)
  micro-detail for elevation, moisture, and temperature fields over configurable
  chunk grids (`chunk_size_m = 32.0`). Generates smooth finite-difference
  normals, 4-channel biome splat weights, skirted `Lod0`/`Lod1`/`Lod2` chunk
  meshes, skirt-free heightfield matrices, and [`ChunkCache`] eviction.
- **`scatter.rs`**: Deterministic Bridson Poisson-disc biome scatterer seeded
  from `(area_seed, chunk_coord, rule_salt, rule_index)` via `ChaCha8Rng`,
  enforcing `min_spacing_m`, biome filters, and stamp exclusion zones.
- **`wfc_dungeon.rs`**: `bevy_procedural_tilemaps` (`0.5.1`) 3D Wave Function
  Collapse adapter supporting self-connected and explicit socket compatibility,
  quarter-turn Y rotations, and `PinnedRoom` pre-constraints via
  `with_initial_nodes`.

### 3. Bevy 0.20.1 Client Rendering and GLTF Avatar Plugins

Implemented in **`crates/acrux-client/`**:

- **`terrain_material.rs` and `assets/shaders/terrain_splat.wgsl`**: Embedded
  WESL triplanar PBR splatmap [`ExtendedMaterial`] blending 4 biome layers using
  vertex RGBA splat weights, world-space triplanar micro-detail, steep cliff
  blending, and forward/deferred prepass support.
- **`grass.rs`, `grass/pipeline.rs`, and
  `assets/shaders/grass_instanced.wgsl`**: GPU-instanced wind-swaying grass
  pipeline (`GrassInstancedPipeline` wrapping `MeshPipeline` with 48-byte
  `GrassInstanceGpu` per-instance vertex buffer at `@location(8..=12)` and
  `@group(3)` wind uniform), gated on `RenderApp` availability for headless test
  compatibility.
- **`sky.rs` and `sky/meshes.rs`**: [`SkyPlugin`] driving day/night sky
  `ClearColor` interpolation, `GlobalAmbientLight`, directional sunlight, and
  procedural sun disc, star field, and drifting cloud meshes.
- **`terrain_render.rs`**: [`TerrainRenderPlugin`] streaming active `3x3` or
  `5x5` terrain chunks around [`TerrainFocus`], attaching `avian3d` trimesh
  colliders (`RigidBody::Static`), splatmap materials, deterministic GPU grass
  batches, and `.glb` biome scatter props.
- **`gltf_avatar.rs` and `gltf_avatar/systems.rs`**: [`GltfAvatarPlugin`]
  providing on-demand [`GlbHandleCache`] loading, [`GlbModelNode`] child
  normalization transforms, `avian3d` collider construction, automatic Bevy
  `0.20` `AnimationGraph` creation from `Gltf::named_animations`, smooth
  `AnimationTransitions` playback, and skeleton bone-socket equipment parenting.
- **`area_loader.rs` and `main.rs`**: [`AreaLoaderPlugin`] and `acrux-client`
  executable loading both outdoor heightmap and WFC `.glb` dungeon areas from
  `data/test_campaign` with a `--headless-verify` mode and 32 MiB `IoTaskPool`
  stack initialization.

### 4. Test Campaign Fixtures

Created self-contained fixtures under **`data/test_campaign/`**:

- `campaign.ron`, `config.ron`, and `data/models.ron` (13 validated `.glb`
  models).
- `data/areas/outdoor_meadow.ron`: Seeded outdoor heightmap area with 4 splat
  layers, `FlattenCircle`, `FlattenRect`, `RoadSpline`, `WaterLevel`, 3 scatter
  rules, GPU grass, sky, placed ruins, lights, triggers, waypoints, and rigged
  `hero_knight` equipped with `iron_longsword`, `kite_shield`, and `steel_helm`.
- `data/areas/dungeon_crypt.ron`: `5x1x5` WFC `.glb` crypt with 5 kit pieces,
  pinned `entrance_foyer`, torch lights, trigger, waypoint, and equipped
  `hero_knight`.
- `assets/models/*.glb`: All 13 spec-compliant binary GLTF 2.0 files verified by
  `gltf` and `acrux-cli campaign validate data/test_campaign`.
