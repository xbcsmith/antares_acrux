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
  `acrux-client`, and `acrux-cli`.
- **Campaign editor location**: The planned `acrux-builder` crate was renamed
  into `acrux-sdk`, which holds both the SDK library and the editor binary
  (`make run-sdk`). The editor GUI is not yet implemented.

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

Phase 2 extended these fixtures; see below.

---

## Phase 2: Dual Cameras and Party Avatars

### 1. Foundations Pulled Forward From Phase 0

Phase 2 needs a party and an authoritative simulation, which Phase 0 had not yet
delivered. Only the parts Phase 2 depends on were built. Attributes, classes,
inventory, items, magic, quests, dialogue, save/load, and `CampaignPackager`
remain outstanding.

- **`acrux-domain`**:
  - `party.rs`: [`PartyDefinition`] (`data/party.ron`), [`Character`], and
    [`Party`] (1 to 6 members with `lead_member_uid` and shared gold).
  - `interaction.rs`: interactable kinds, [`InteractableDef`], and
    `is_within_interaction_range` (horizontal radius with a 2.5 m height cap).
  - `config.rs`: [`CameraConfig`], [`ControlsConfig`], and [`AudioConfig`] with
    range validation, all optional in `config.ron`.
  - `audio.rs`: logical-ID [`AudioManifest`] (`data/audio.ron`).
  - `areas.rs`: actors gained `kind` (`Npc` or `Monster`); areas gained
    `interactables`, `music`, and `ambience`.
- **`acrux-protocol`**: split into `command.rs` and `event.rs`, adding lead
  selection, `MovePartyTo`, `SteerLead`, `Interact`, `CancelOrders`, and
  `Advance`.
- **`acrux-sim`**: [`Simulation`] owns the party, interactables, and game clock.
  It has no engine dependency; the host supplies a [`MovementWorld`] for ground
  height and collision. Movement is direct ground-clamped steering with wall
  sliding, a 2 s stuck timeout, and companions trailing the lead. Phase 3
  replaces this with NavMesh paths and formations.

### 2. Client Architecture

Input and UI never mutate domain state. They write `SimCommand` messages,
`PartyPlugin` applies them to the simulation, and the resulting `SimEvent`
messages drive animation, the game log, and audio. `session.rs` holds this
shared contract and orders `Update` as `Input`, `Simulate`, `Sync`, `Camera`,
then `Present`. `AcruxPhase2Plugin` bundles the five plugins below.

- **`party.rs` and `movement_world.rs`**: spawns the party at the `party_spawn`
  waypoint, registers interactables, and syncs transforms and animations.
  Outdoor ground comes from the terrain sampler; indoor ground comes from a ray
  against floor colliders, and obstacles from a sphere cast.
- **`camera/`** ([`DualCameraPlugin`]): Third-Person follow/orbit with an
  `avian3d` spring-arm shapecast; Isometric Tactical pan, edge pan, zoom (6 to
  35 m), orbit, and snap-to-lead; an interpolated reversible transition; and
  occlusion cutaway that swaps in cached translucent material clones.
- **`input/`** ([`GameInputPlugin`]): lead switching with double-tap snap,
  camera-relative `WASD`, mesh ray-cast picking, hover outlines, cursor icons
  and tooltips, click-to-move, and approach-then-interact.
- **`hud/`** ([`HudPlugin`]): portrait strip with lead highlight and click
  selection, gold and time bar, north-up (`-Z`) minimap, scrollable game log,
  and UI pointer blocking. Built with native `bevy_ui`.
- **`audio.rs`** ([`AudioPlugin`]): cross-faded area music and ambience, event
  cues, footsteps, and per-bus volume mixing. The Bevy `wav` feature is enabled.

### 3. Controls

| Action                     | Default                    |
| -------------------------- | -------------------------- |
| Select party member        | `F1` to `F6`, portrait     |
| Next party member          | `Tab`                      |
| Toggle camera              | `V`                        |
| Move (Third-Person)        | `WASD`, `Left Shift` walks |
| Pan (Isometric)            | `WASD`, screen edges       |
| Look (Third-Person)        | Hold right mouse button    |
| Orbit and zoom (Isometric) | Middle drag, scroll wheel  |
| Snap camera to lead        | `C`, or double-tap a slot  |
| Move party (Isometric)     | Left click ground          |
| Interact                   | Left click target          |
| Cancel orders              | `Escape`                   |

Bindings are configurable in the `controls` section of `config.ron`.

### 4. Corrections to Phase 1 Behavior

- Primitive colliders were centered on each model's origin although the meshes
  rest on it, leaving half of every collider underground. `collider_from_spec`
  now raises them to match.
- The crypt torches (1,600 lumens or less) rendered almost black at the default
  exposure and were raised.
- Static structures, WFC pieces, scatter props, and doors now carry an
  `Occluder` box for the cutaway.

### 5. Test Campaign and Validation

- `data/party.ron` (6 members), `data/audio.ron` (14 clips with generated `.wav`
  files), 24 models, and a fully spelled-out `config.ron`.
- Both areas have an NPC, a monster, a door, a chest, and a ground item. The old
  static `hero_lead` actor was removed. The crypt gained a pinned floor room so
  every object is reachable.
- `acrux-sdk` validates configuration ranges, party and interactable model
  references, and audio paths, buses, and volumes. `wav_builder.rs` and
  `acrux-cli campaign generate-test-audio` regenerate the audio fixtures.

### 6. Verification

- Unit tests cover spring-arm clamping, transition interpolation,
  camera-relative movement projection, lead switching, and interaction range.
- `crates/acrux-client/tests/phase2_integration.rs` runs the full plugin stack
  with real colliders over both areas: grounded spawning, reaching every
  interactable, dungeon walls, camera toggling, and area switching.
- A windowed run confirmed rendering, hover and click picking through a
  simulated cursor, and the cutaway.
- Not yet checked by a person: mouse drag look and orbit, scroll zoom, edge pan,
  portrait clicks with a real mouse, and audible audio.

### 7. Known Limitations

- `crypt_wall` and `crypt_pillar` tiles have no floor slab, and `crypt_corner`
  and `crypt_corridor` are solid blocks, so much of the generated dungeon cannot
  be walked.
- Companions stand between the Third-Person camera and the lead until Phase 3
  formations arrive.
- Walls are not collision-checked on the Isometric end of a camera transition.
- Bevy's audio decoder panics on a corrupt audio file; validation checks the
  path and extension, not the file contents.
