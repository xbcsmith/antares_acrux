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

---

## Phase 3: 3D NavMesh, Crowd Steering, Formations, and Wandering AI

### 1. Navigation (`crates/acrux-nav`)

- **Engine-independent core**: `bake.rs` and `mesh.rs` bake tiled Recast
  navmeshes through `rerecast` from a [`NavGeometry`] (meshes, cuboids,
  cylinders, heightfields), using the plan's agent parameters in `config.rs`
  (`agent_radius = 0.4 m`, `agent_height = 1.8 m`, `max_slope_deg = 42.0`,
  `walkable_climb = 0.45 m`). Neighboring tiles are stitched so seams share
  identical vertices. [`NavWorld`] answers projection and path queries.
  `locomotion.rs` turns speed into a walk/run animation blend.
- **`navmesh.rs`** ([`NavMeshPlugin`]): with the `engine` feature, bakes tiles
  from static `avian3d` colliders through `bevy_rerecast` and `avian_rerecast`.
  Each frame it compares colliders with what was last baked and re-bakes only
  the tiles a changed collider touches. Opening a door means inserting
  [`ExcludeColliderFromNavmesh`] on its collider, which re-bakes one tile.
- **`steering.rs`** ([`NavSteeringPlugin`]): drives `bevy_landmass`
  `Archipelago3d` agents for collision-free desired velocities and local
  avoidance, and exposes [`NavQueries`] (`project`, `find_path`) to the host.
- **`formation.rs`**: `Column2x3`, `Wedge`, `Box`, and `Spread` slots relative
  to the lead's position and velocity, projected onto the nearest walkable point
  (a blocked slot collapses to the anchor). The enums `FormationKind` and
  `PartyFollowMode` (`FollowAll`, `HoldSelected`, `SoloLeader`) live in
  `acrux-domain::formation`.

### 2. Simulation (`crates/acrux-sim`)

- `ai/`: [`AiProfile`] (in `acrux-domain::ai`) with `Idle`, `Wander`, `Patrol`
  (`Loop`, `PingPong`, `Once`), `Schedule` by `TimeOfDay`, and `Perception`.
  Perception uses a sight cone, range, hearing, a line-of-sight check from the
  host, and `SkillResolver::perception_beats_stealth` to move an actor through
  `Unaware`, `Suspicious`, and `Hostile`. Wander points come from the seeded
  `ChaCha8Rng`, so runs are deterministic.
- `route.rs` and `orders.rs`: `MovePartyTo`, steering, and
  approach-then-interact follow paths from the host's `MovementWorld::find_path`
  (NavMesh-backed in the client). A route that makes no progress for `2.0 s` is
  re-planned (at most twice). A follower stranded more than `25.0 m` from the
  lead is moved to a safe slot near the lead, only when it is following and the
  party is not in combat (`Simulation::in_combat()`).
- `GameCommand::SetFormation`, `SetFollowMode`, and `SetMemberHold` implement
  the group and ungroup toggles.

### 3. Content and Validation

- `areas.rs`: actors carry `ai_profile`, `waypoints`, and `triggers`; areas
  carry `waypoints` and `triggers`.
- `acrux-sdk`: `validation_ai.rs` checks AI data, and `validation_navmesh.rs`
  and `validation_nav_geometry.rs` bake each area and warn when patrol
  waypoints, party spawn, or quest markers sit off the NavMesh or cannot be
  reached.

### 4. Verification

- `crates/acrux-nav/tests/pathing.rs`: paths over a ramp (slope limit), stairs
  (step height), a doorway open versus closed, and across every tile seam on
  hills. `tests/pipeline.rs`: opening a door re-bakes only its tile and changes
  paths; two crowds walking head-on avoid each other.
- Unit tests cover formation slots, `Wander` radius bounds, `Patrol` cursor
  progression per route mode, schedule transitions across midnight, and the
  sight cone, line of sight, and hearing.
- `simulation_tests.rs`: movement, approach-then-interact, follow modes,
  formation regrouping, and the stuck-companion table. The table has a row that
  proves a stranded follower is not teleported while a hostile monster is aware
  of the party.
- `crates/acrux-client/tests/phase3_integration.rs`: ambient actors travel
  without entering walls, companions follow the lead around an obstacle, and
  doors gate navigation until opened.

### 5. Known Limitations

- Phase 3 was finished across two working sessions. The audit in the second
  session found the code and tests above complete; the only change was adding
  the in-combat row to the stuck-companion test.
- Wall clipping and smooth companion following were checked by headless
  integration tests only. They have not been watched in a windowed run.
- `cargo clippy --all-targets --all-features -- -D warnings` was clean for
  `acrux-nav`, `acrux-sim`, `acrux-domain`, and `acrux-sdk`. It reported three
  errors in `acrux-client` (`headless.rs` and `hud/portraits.rs`) that came from
  concurrent Phase 4 client work, not from Phase 3 code.

---

## Phase 0 Groundwork Completed Alongside Phase 4

Phase 4 needs items, spells, monsters, conditions, inventory, merchants,
leveling and save/load, which the Phase 2 notes listed as outstanding. They were
ported from Antares as condensed, engine-independent modules in `acrux-domain`,
each under about 700 lines and with no `bevy` dependency. All content is keyed
by `ContentId`, and all runtime instances by `EntityUid`.

### 1. Domain Modules (`crates/acrux-domain/src`)

- **Foundation**: `stats.rs` (`AttributePair`, `AttributePair16`, `Stats`,
  `Resistances`, `DamageType`), `inventory.rs` (64-slot `Inventory`, 7-slot
  `Equipment`), and `tactics.rs` (`ActionCost`, `AoeShape`, reach and movement
  constants).
- **Characters**: `character.rs` (`CharacterSheet`), `roster.rs` (18 slots,
  party, inn and map locations), `classes.rs`, `races.rs` (with per-race
  `movement_m`), `proficiency.rs` (class and race union), `levels.rs`,
  `progression.rs` (`Auto` and `NpcTrainer` leveling), `skills.rs`,
  `skill_resolver.rs`, and `skill_checks.rs` (`PartySkillScope`).
- **Items and economy**: `items/` (types, database, equipment validation,
  consumables), `transactions.rs`, `npc.rs` (merchant, inn, temple and trainer
  roles, stock templates, `MerchantState`), and `resources.rs` (rest, food,
  light).
- **Magic and combat rules**: `magic/`, `conditions.rs`, and `combat/` (see
  Phase 4 below).
- **Story**: `quest.rs` (3D `ReachLocation` objectives), `dialogue.rs`, and
  `reputation.rs` (`ReputationStore`, `GlobalFlags`).
- **Integration**: `rules.rs` (`RulesContent`, which loads every database that
  is present in a campaign `data/` directory). `party::Character` now carries an
  optional `CharacterSheet` and its `ActiveCondition`s, attached by
  `Party::attach_sheets` when a member names a class and race in `party.ron`.

### 2. Protocol, Simulation, and Save/Load

- `GameCommand` and `GameEvent` gained `Combat`, `Economy`, and `Save` variants
  backed by `acrux-protocol/src/{combat,economy,save,snapshot}.rs`.
- `acrux-sim` holds `RulesContent` (`Simulation::set_rules`) and an economy
  module: equip, use, drop, transfer, containers, merchants, services, training,
  spell learning, resting, and out-of-combat casting.
- `SaveGameManager` writes versioned RON snapshots (`GameSnapshot`) atomically,
  validates slot names with the path-security guards, and restores the
  `ChaCha8Rng` word position so the random stream continues unchanged after a
  load.

### 3. SDK and Tooling

- `ContentDatabase::load_campaign` loads `RulesContent`. The `Validator` checks
  cross-references among classes, races, items, spells, monsters, NPCs, quests,
  dialogues, party members, and area actors, plus the Phase 4.3 tactical fields.
- `CampaignPackager` (`.tar.gz` with a SHA-256 manifest and hardened install)
  and the `acrux-cli campaign package` and `campaign install` commands.
- `data/test_campaign/data/` now has all rules files, and the party members have
  classes, races, and starting items.

### 4. Not Ported or Simplified

- Gems are not modelled, so spells with a `gem_cost` (for example `raise_dead`)
  cannot be cast; the temple resurrection service covers it.
- Characters have no alignment, so equip checks treat everyone as Neutral.
- Skill training (`trainable_skill_ids`) is stored but has no screen or fee.
- Antares exploration-only spell effects, spell learning from scrolls with class
  gating, and monster spell selection AI were left out.
- `GlobalFlags`, `QuestLog`, and `ReputationStore` have no commands of their
  own. Scripts, dialogue, and quest progression drive them.
- Faction ids and dialogue quest stage indices are not cross-checked.

---

## Phase 4: Gridless Turn-Based Tactical Combat

### 1. Domain Rules (`crates/acrux-domain/src/combat`)

- `turn.rs`: `TurnResources` with one Action, Bonus Action, and Reaction plus a
  movement budget (`9.0 m` base, adjusted by race, `Speed`, and conditions), and
  `Dash` and `Disengage`.
- `movement.rs`: path cost along a 3D polyline with slope multipliers (steeper
  than 20 degrees costs `x1.5`, steeper than 32 degrees costs `x2.0`) and
  truncation at the budget.
- `opportunity.rs`: Opportunity Attack detection where a mover leaves a
  hostile's melee reach (`1.5 m`, `3.0 m` for reach weapons). It is skipped when
  the mover has disengaged or the defender has no Reaction.
- `cover.rs`: `HalfCover` (`+2`) and `ThreeQuartersCover` (`+5`) from visibility
  samples, and the `+2` ranged bonus for a `2.5 m` elevation advantage.
- `aoe.rs`: exact inclusion tests for `Sphere`, `Cone`, `Line`, and `Cylinder`
  against a creature body.
- `math.rs`, `dice.rs`, `monster.rs`, `loot.rs`: attack and damage math through
  a caller-supplied `DiceRoller`, initiative, monster definitions, and loot
  tables.
- Weapons, spells, and monster attacks carry `reach_m`, `range_m`,
  `action_cost`, and `aoe_shape`; the SDK validates them.

### 2. Simulation (`crates/acrux-sim/src/combat`)

- A `CombatEncounter` starts at participants' current positions when a bound
  monster's alert turns Hostile during `Advance`, or on `CombatCommand::Start`.
  Roaming monsters that enter perception range later roll initiative and join.
- Party turns are driven by `CombatCommand` (`Move`, `Dash`, `Disengage`,
  `Attack`, `CastSpell`, `UseItem`, `EndTurn`, `Flee`). Monster turns use a
  deterministic AI. All dice come from the simulation's seeded RNG.
- `MovementWorld::cover_level` has a default ray-based implementation, so
  existing hosts keep working. `Simulation::preview_move` and `threat_rings`
  serve the client.
- Victory awards XP and loot and returns to exploration with HP, SP, inventory,
  conditions, and positions preserved. Exploration orders are rejected during a
  fight, and saving or loading is refused while one is active, because the
  encounter is not part of a snapshot.
- Monsters take part only when bound to a `monsters.ron` entry with
  `Simulation::bind_monster`; the client does this from `definition_id`.

### 3. Client (`crates/acrux-client`)

- **`combat/`** (`CombatPlugin`, wrapped by `AcruxPhase4Plugin`): a Catmull-Rom
  path ribbon coloured for normal move versus `Dash` with the distance in `m` or
  `ft`, Opportunity Attack markers, threat rings, spell templates for all four
  shapes, an initiative ribbon, the Action, Bonus, Reaction, and Movement bar,
  overhead HP and condition plates, floating damage numbers, and a combat log.
  Combat switches to the Isometric Tactical camera and restores the previous
  mode afterwards. Controls: click to move or attack, `Z` Dash, `X` Disengage,
  `Enter` End Turn, `B` Flee, `1` to `9` aim a spell, `Shift` plus a digit uses
  an item, `Esc` or right click cancels aiming. A spell picked in the spellbook
  also starts aiming.
- **`screens/`** (`ScreensPlugin`, `bevy_egui 0.43.1`): Inventory with equipment
  and character sheet, Merchant, Container, SpellBook, Inn, Temple, Training,
  Rest, and the Pause, Save, and Load menu. Screens only emit
  `GameCommand::Economy` and `Save` and refresh from events. `I`, `B`, and `R`
  are configurable under `controls`. `Esc` closes the top screen, then cancels
  orders, then opens the Pause menu.

### 4. Verification

- Domain tests cover movement deduction, slope multipliers, Opportunity Attacks
  versus `Disengage`, cover and elevation, AoE inclusion, and the fixtures.
- Simulation tests cover the same through a fake `MovementWorld`, a mid-combat
  join, a hostile monster starting a fight during `Advance`, and the
  Exploration, Combat, Exploration state-persistence test.
- Client tests cover the view-models, routing, and headless integration for
  combat (`phase4_integration.rs`) and the screens (`screens_integration.rs`).
- The workspace passes `cargo fmt`, `cargo check --all-targets --all-features`,
  `cargo clippy --all-targets --all-features -- -D warnings`, and
  `cargo test --workspace --all-features` including doctests.
  `acrux-cli campaign validate data/test_campaign` reports 0 errors and 0
  warnings, and both areas pass `--headless-verify`.
- The Phase 3 navigation test now removes monster `definition_id`s, because the
  crypt wight starts a fight with the party, which is correct behaviour but
  unrelated to what that test checks.

### 5. Known Limitations

- **Nothing in the client was run in a window.** The ribbon, rings, templates,
  plates, floating numbers, HUD bars, egui screens, and mouse and keyboard input
  are covered only by headless tests.
- Ground decals and the path ribbon are gizmo lines, not textured projected
  decals.
- Combat keys are fixed in code; only the screen keys are configurable.
- A flee attempt is a single roll for the whole party, and spell targeting
  cannot pick allies.
- `phase4_integration.rs` flees and ends turns without asserting that the fight
  ends, and the Phase 2 interactable test now accepts a combat start as reaching
  a monster.
- A full explore, fight, loot, level-up, shop, rest, save, and load session has
  not been played end to end; the pieces are tested separately.

---

## Phase 5: Sandboxed Rhai Scripting Engine and NWN Event Hooks

### 1. Domain schema (`crates/acrux-domain`)

- `scripting.rs`: `ScriptHook` (the 14 Aurora-style hooks: `OnAreaEnter`,
  `OnAreaExit`, `OnTriggerEnter`, `OnTriggerExit`, `OnHeartbeat`, `OnSpawn`,
  `OnPerception`, `OnDialogueStart`, `OnUsed`, `OnLockTamper`, `OnDamaged`,
  `OnDeath`, `OnCombatRoundEnd`, `OnRest`) and `ScriptBindings`, a map from hook
  to script id. A binding `OnUsed: "pull_lever"` means
  `<campaign>/scripts/pull_lever.rhai` must define `fn on_used(ctx, event)`.
  Every hook entry point takes exactly two parameters.
- An optional `scripts: ScriptBindings` field was added to `AreaDefinition`,
  `AreaTriggerDef`, `NpcDefinition`, `MonsterDefinition`, `Item`, and
  `InteractableDef`. It replaces the old `on_enter_script` placeholder on
  triggers.
- `DialogueCondition::Script` and `DialogueAction::Script` name a script and a
  function that takes only `ctx`. `DialogueContext::script_condition` defaults
  to `false`, so contexts without a script runtime fail closed.

### 2. Script engine (`crates/acrux-script`)

- `engine.rs`: `sandboxed_engine` builds a `rhai 1.27` engine from
  `Engine::new_raw` plus the standard package only. There is no file, OS,
  network, or module access, `eval` is disabled, and print and debug do nothing.
  `SandboxLimits` defaults to `max_operations = 50_000`, `max_call_levels = 32`,
  `max_expr_depths = (64, 32)`, `max_string_size = 16_384`,
  `max_array_size = 1_024`, and a map cap of 1_024.
- `library.rs`: `ScriptLibrary` compiles every `scripts/*.rhai` once into an
  immutable cached `AST`. A script that fails to compile is recorded in
  `failures()` and does not abort loading. It offers `call_hook`,
  `call_condition`, `call_action`, `has_function`, and `functions`.
- `context.rs`: the `ctx` object scripts receive. It never mutates game state:
  it queues `ScriptCommand`s (capped at 256 per run) and reads through a
  read-only `ScriptWorld` snapshot plus an overlay of its own queued writes, so
  `set_flag` followed by `get_flag` agrees. API: `get_flag`, `set_flag`,
  `quest_stage`, `start_quest`, `advance_quest`, `roll_skill_check`, `has_item`,
  `give_item`, `take_item`, `give_gold`, `gold`, `spawn_actor`, `despawn_actor`,
  `move_to_waypoint`, `bark`, `set_door_locked`, `apply_condition`,
  `modify_companion_approval`, `start_combat`, `transition_area`.
  `roll_skill_check` rolls `d20 + skill >= dc` from a `ChaCha8Rng` seeded by the
  caller, so the same seed gives the same result.
- `error.rs`: `ScriptError` (`Compile`, `UnknownScript`, `MissingFunction`,
  `OperationLimit`, `LimitExceeded`, `Runtime`, `Io`). A runaway or misbehaving
  script returns one of these and never panics.
- World reads are answered by replay: a run that needs a value it has not yet
  fetched aborts, the host supplies it, and the run restarts. Runs are
  deterministic and only queue commands, so this is safe. Replays are capped at
  1_024.

### 3. Simulation dispatch (`crates/acrux-sim/src/scripting/`, `acrux-protocol`)

- `GameEvent::Script(ScriptNotice)` reports `Bark`, `ActorSpawned`,
  `ActorDespawned`, `AreaTransitionRequested`, `CompanionApprovalChanged`, and
  `Failed`. Script errors surface as `Failed` and never stop the frame loop.
- Public API on `Simulation`: `set_script_library`, `register_area_scripts`,
  `bind_scripts` (with `ScriptSubject::{Area, Trigger, Entity}`), `set_tag`,
  `uid_for_tag`, `bind_actor_definition`, `script_condition`,
  `run_dialogue_script`, and `apply_dialogue_actions`. `SimDialogueContext`
  implements `DialogueContext` over the simulation.
- Hooks are derived by scanning each step's events once. Events produced by
  scripts are scanned in the next layer, which is how chains happen. Chains stop
  at `MAX_CHAIN_DEPTH = 8` or `MAX_HOOK_CALLS = 64` with a `Failed` notice. The
  per-call seed is drawn from the simulation RNG only when a script runs.

| Hook               | Fires from                                                       |
| ------------------ | ---------------------------------------------------------------- |
| `OnAreaExit`       | `LoadArea`, before the area changes                              |
| `OnAreaEnter`      | `AreaLoaded`                                                     |
| `OnTriggerEnter`   | `TriggerEntered`                                                 |
| `OnTriggerExit`    | a party member leaving a trigger volume                          |
| `OnHeartbeat`      | every `HEARTBEAT_SECS` (6 s) of exploration, for area + entities |
| `OnSpawn`          | binding an entity, or a script `spawn_actor`                     |
| `OnPerception`     | `AlertChanged` to Suspicious or Hostile                          |
| `OnDialogueStart`  | `Interacted` with an NPC                                         |
| `OnUsed`           | `Interacted` with a door, container, pickup; item use            |
| `OnLockTamper`     | `DoorLocked`                                                     |
| `OnDamaged`        | attack, spell, or over-time damage                               |
| `OnDeath`          | `ActorDied`                                                      |
| `OnCombatRoundEnd` | `RoundStarted` (previous round) and `Ended` (final round)        |
| `OnRest`           | `EconomyEvent::Rested`                                           |

Entity references in scripts are an authored tag (the area id of an actor or
interactable), a party member id, or a runtime uid. Runtime bindings are not
saved; flags and quests that scripts set persist through the economy state.

### 4. SDK, client, and sample content

- `ContentDatabase.scripts` loads `<campaign>/scripts/`.
  `Validator:: validate_scripts` (part of `validate_without_navmesh`) reports
  compile failures, unknown script references, missing or wrong-arity hook
  functions, unknown dialogue scripts, missing dialogue functions (arity 1), and
  a warning for scripts nothing references.
- The client registers the library, area, trigger, and entity bindings when an
  area loads (windowed and headless), logs barks and failures, handles
  `AreaTransitionRequested` through the existing area reload path, and spawns or
  removes script-spawned actor visuals.
- `data/test_campaign/scripts/`: `crypt_trap` (a one-shot dart trap with a
  perception check and a poison condition), `crypt_lever` (unlocks the sealed
  door), `crypt_ambush` (spawns a goblin and starts combat), `crypt_welcome` and
  `meadow_welcome` (area enter), `enter_dungeon_crypt` and `return_to_meadow`
  (area transitions that replace the old placeholders), and `elder_checks`
  (dialogue condition and action).

### 5. Verification

- Script crate tests cover infinite-loop termination, size caps, the absence of
  `eval` and file access, deterministic `roll_skill_check`, all 14 hooks, a
  missing hook function, syntax errors landing in `failures()`, and every
  command variant.
- Simulation tests cover every hook through its real dispatch point, runaway and
  failing scripts, command effects, determinism, the chain caps, and dialogue
  integration.
- SDK tests cover malformed `.rhai`, missing hook functions, wrong arity, and
  unknown script references. A client integration test uses the lever and the
  trap plate in the crypt.
- `cargo fmt --all`, `cargo check --all-targets --all-features`,
  `cargo clippy --all-targets --all-features -- -D warnings`, and
  `cargo test --workspace --all-features` pass, and
  `acrux-cli campaign validate data/test_campaign` reports 0 errors and 0
  warnings. `cargo audit --deny warnings` fails on 15 warnings (yanked and
  unmaintained crates such as `serde`, `chrono`, `bincode`, `heapless`, and
  `ttf-parser`); none involve `rhai` or the crates it added.

### 6. Known Limitations

- Nothing was run in a window. Headless verification ran on `outdoor_meadow`
  only. A headless walk of the ambush and of the meadow and crypt transitions
  was not run, and the dialogue script condition and action are checked
  statically, not exercised in a conversation.
- `OnAreaEnter` fires when `GameCommand::LoadArea` is sent, which the windowed
  client does and the headless app does not.
- `move_to_waypoint` teleports rather than routing. Spawned actors use a default
  AI profile. `modify_companion_approval` only emits a notice because there is
  no approval system yet.
- The lever is a Container interaction, because `PropKind` has no lever kind.
- Dialogue actions `Recruit*` and the `Open*` screens are left to the host UI.
- `OnPerception` fires for Suspicious and Hostile; the codebase has no "Alerted"
  state. `OnCombatRoundEnd` misses a combatant already removed from the fight.
- The sim combat hook test reads `data/test_campaign/data`, so changing the
  goblin or party there can break it.

---

## Phase 6: Classic CRPG Depth (Character Builds, Skill-Check Dialogues, and Companion Arcs)

### 1. Character builds (`crates/acrux-domain`, `acrux-sim`, `acrux-protocol`)

- `feats.rs`: `FeatDatabase` (`feats.ron`). A feat has prerequisites (minimum
  attribute, character level, class held, minimum skill, prior feat, race),
  passive modifiers (attack, armor class, damage, initiative, movement in
  meters, skill bonus, max hit points per level, spell points), an optional
  `ManeuverKind` (`PowerAttack`, `Knockdown`, `Cleave`, `SneakAttack`,
  `DefensiveStance`), and an optional `Metamagic` (`Extend`, `Empower`, `Widen`,
  `Quicken`). Loading rejects duplicate ids, unknown or self prior-feat
  references, and cycles in the prerequisite graph. A character has
  `1 + level / 3` feat slots.
- `multiclass.rs`: up to three classes per character (`CharacterSheet`
  `extra_classes`, the primary class holds the remaining levels).
  `level_up_in_class` rolls the advanced class's hit die, recomputes spell
  points by summing every caster class at its own level, and uses the primary
  class's experience curve for character level. Classes can carry a
  `multiclass_requirement`.
- `point_buy.rs`: `PointBuyRules` (budget 27, scores 8 to 15, cost table
  `0,1,2,3,4,5,7,9`) and `create_character`, which applies racial modifiers
  after the allocation.
- `CharacterSheet` gained `alignment`, `feats`, and `extra_classes`.
  `skill_resolver::effective_skill_multi` evaluates class grants per class.
- Sim (`builds.rs`): `GameCommand::Build` with `CreateCharacter`, `TakeFeat`,
  and `LevelUpInClass`, all refused during combat. Rolls come from the
  simulation RNG.
- Combat (`combat/maneuvers.rs`): `CombatCommand::UseManeuver` and
  `ToggleStance`. PowerAttack gives -2 attack and +4 damage; Knockdown gives -2
  attack and applies the feat's condition on a hit (3 round cooldown); Cleave
  also strikes a second adjacent enemy (2 round cooldown); SneakAttack adds 2d6
  only when the target is flanked or has a condition; DefensiveStance is a
  toggle worth +4 armor class and -4 attack. Metamagic is passed on `CastSpell`,
  charges extra spell points, scales effect, duration, and area, and `Quicken`
  makes the cast a Bonus Action. Passive feat bonuses apply to attack, damage,
  armor class, movement, and initiative.

### 2. Skill-check dialogue (`acrux-domain/src/dialogue.rs`, `acrux-sim/src/dialogue/`)

- New conditions `Class`, `Race`, `Alignment`, `StatAtLeast`, and
  `CompanionApproval`, a `ModifyApproval` action, and an optional `check` on a
  choice (`ChoiceCheck`: skill or stat, DC, scope, success and failure nodes and
  actions). `ChoiceTag::label()` renders tags such as `[Persuasion DC 14]` and
  `[Class: Knight]`.
- `DialogueCommand` (`Begin`, `Choose`, `SwitchSpeaker`, `End`) and
  `DialogueEvent` (`Started`, `NodeShown` with per-choice tags and a DC preview,
  `CheckRolled` with the d20 and bonus breakdown, `SpeakerChanged`, `Ended`).
- Speaker switching lets a living party member within `SPEAKER_SWITCH_RANGE_M`
  (8 m) take over; class, race, alignment, stat, and lead-scoped skill
  conditions then read that member's sheet. Checks roll from the simulation RNG.
  While a conversation is active the sim rejects movement, interaction, and
  combat commands, freezes the clock, and refuses save and load. Interacting
  with an NPC whose definition has a `dialogue_id` starts a session.

### 3. Companion arcs (`companion.rs`, `banter.rs`, `acrux-sim/src/companions/`)

- `CompanionDefinition` (`companions.ron`) with starting approval, optional tier
  thresholds, an ordered personal quest chain with minimum tiers, and camp
  scenes. `ApprovalTier` is `Hostile` (-100 to -61), `Cold` (-60 to -21),
  `Neutral` (-20 to 20), `Warm` (21 to 60), `Devoted` (61 to 100); approval
  clamps to -100..=100.
- `BanterDefinition` (`banter.ron`) triggers by area, time of day, party
  composition, companion tier, and flag, with a cooldown, a once flag, and a
  priority. Selection is deterministic.
- Sim: `modify_companion_approval` emits `ApprovalChanged` and `TierChanged` and
  starts the next quest in a chain when its tier and predecessor allow. Banter
  is checked every 30 s of exploration time (not in combat or dialogue). A field
  rest can play one eligible camp scene. Approvals, banter cooldowns, and seen
  scenes are saved in the snapshot. The Phase 5 script call
  `modify_companion_approval` and the dialogue `ModifyApproval` action both
  reach the real approval state.

### 4. Client (`crates/acrux-client`)

- `screens/creation.rs`, `levelup.rs`, `draw_build.rs`: a character creation
  wizard (name, race, class, alignment, point-buy, feat, confirm) and a
  multiclass level-up wizard with HP and spell point previews and requirement
  text. Keys `N` and `U` (configurable) and Pause menu buttons.
- `combat/hotbar.rs`: an ability hotbar of known maneuvers with cooldowns,
  stance highlight, and metamagic toggles. Keys `F1` to `F5` (configurable),
  taking priority over member selection during a party turn.
- `dialogue/`: the conversation panel with tags, DC previews, and a speaker
  strip; the d20 roll overlay (2.5 s); and a Third-Person shot and reverse-shot
  camera that restores the previous mode afterwards.
- `banter/`: overhead speech bubbles, queued one at a time and held during a
  dialogue. Dialogue rolls and camp scenes also go to the game log.

### 5. SDK and sample content

- `Validator` checks feats (prerequisite class, race, skill, prior feat, passive
  skills, maneuver condition, value ranges), companions (character, quests, camp
  scene dialogues and speakers, duplicate characters), banter (areas, members,
  tier companions, speakers), and the new dialogue conditions, actions, and
  checks.
- `data/test_campaign`: 7 feats, 2 companions with quest chains, 3 banter
  entries, 2 new quests, and the dialogues `wayfarer_challenge` (persuasion and
  perception checks, class and race tags) and `seraphine_confession`. The
  existing `elder_greeting` tree is unchanged.

### 6. Verification

- Domain tests cover feat prerequisite graphs and slots, multiclass hit point
  and spell point aggregation, the class cap, point-buy budget boundaries,
  approval clamping and tier transitions, and banter cooldowns. Sim tests cover
  speaker-switched checks, determinism, the maneuvers, metamagic, quest-chain
  unlocking, and save round-trips. SDK tests cover each new validation finding.
  Client tests cover the view models, the overlay, camera shots, the banter
  queue, and headless integration for the wizards, the hotbar, and dialogue.
- `cargo fmt --all`, `cargo check --all-targets --all-features`,
  `cargo clippy --all-targets --all-features -- -D warnings`, and
  `cargo test --workspace --all-features` pass, and
  `acrux-cli campaign validate data/test_campaign` reports 0 errors and 0
  warnings.

### 7. Known Limitations

- **Nothing in the client was run in a window.** The wizards, hotbar, dialogue
  panel, roll overlay, dialogue camera, and speech bubbles are covered only by
  headless tests. Whether the hotbar blocks world clicks is unconfirmed.
- A plain `Attack` never gets sneak damage; only `UseManeuver` does. Monsters do
  not use maneuvers.
- Levels in a second class need an explicit `LevelUpInClass`; automatic leveling
  advances only the primary class. `join_party: false` is rejected because the
  sim has no reserve roster.
- The dialogue camera does not avoid terrain or walls. A dialogue the NPC cannot
  reach by interaction (the two sample trees) is reachable only through
  `DialogueCommand::Begin` or a camp scene.
- Companion quest completion is noticed on the next 30 s check, rest, or
  approval change. Camp scenes need the companion in the active party.
- The level-up screen is opened by `U` or the Pause menu; nothing prompts when a
  character becomes eligible.

---

## Phase 7: Stronghold and Keep Management

A campaign may define one stronghold in `data/stronghold.ron`: a keep,
guildhall, or bastion tied to a hub area. The simulation owns its state, game
time drives it, and the client mirrors it.

### 1. Domain (`crates/acrux-domain/src/stronghold.rs`, `stronghold/state.rs`)

- `StrongholdDefinition` holds the hub area, founding treasury and resources,
  base statistics, income and upkeep rules, building slots, specialists,
  missions, research recipes, and sieges. Loading rejects duplicate ids, empty
  tier lists, zero durations, and sieges without attackers.
- Each `BuildingSlot` has a ruined model and ordered tiers with a model, gold
  and resource costs, build days, prerequisites (completed quest, flag, or
  another building tier), bonuses, and upkeep. A higher tier replaces the lower
  tier's bonuses.
- `StrongholdState` is the saved part, with the pure rules: statistics, daily
  income and upkeep, upgrade checks, and ratings.
- Statistics are Security, Prestige, Economy, and Research. The six posts raise
  them: Marshal and Spymaster raise Security, Steward and Merchant raise
  Economy, Arcanist raises Research, and Chaplain raises Prestige. A companion's
  rating is `1 + level / 2` plus the modifier of the post's attribute, at
  least 1. A specialist outside their own post counts for half.
- `Party::remove_member` was added for benching.

### 2. Simulation (`crates/acrux-sim/src/stronghold.rs`, `stronghold/`)

- `GameCommand::Stronghold` covers deposits and withdrawals, upgrades, hiring
  and dismissal, posts, benching and recall, missions, research, stash
  collection, and triggering a siege. All are refused during combat or dialogue.
  A refused command changes nothing.
- After every command the stronghold catches up with `GameTime`, so walking,
  resting, inns, and combat all count. Each new day pays income (stipend,
  economy points, building income, and a rent every seventh day) and charges
  upkeep. If the treasury cannot pay, hired specialists add nothing until a day
  is paid in full.
- Construction and missions finish after their configured days, to the minute.
  Research is a first-in, first-out queue whose goods go to a stash that the
  party collects. A mission succeeds when `d20 + rating` reaches its difficulty.
- Benched companions are kept in the stronghold state, and `spawn_party` leaves
  them there when an area change rebuilds the party. Benching and recall require
  the party to be in the hub area. A benched companion or hired specialist can
  hold one post and can be sent on missions.
- A siege is announced by schedule, by a command, or by a script. If the party
  is in the hub area, the attackers appear on the next `Advance` and are fought
  with Phase 4 tactical combat. Victory repels the siege; defeat or flight sacks
  the keep, which costs gold and lowers the highest building by one tier. A
  siege nobody attends is settled on its deadline day by `d20 + Security`
  against its strength.
- Standing buildings can add party attack and armor class bonuses in combat.
- The stronghold state is part of `GameSnapshot`. The field has a default, so
  older saves still load.

### 3. Scripting

- `ctx.stronghold_tier()` returns the highest tier of any building, and
  `ctx.stronghold_tier("slot")` returns one building's tier. Both return 0 when
  there is nothing to report.
- `ctx.trigger_siege()` announces the first siege defined, and
  `ctx.trigger_siege("id")` a named one. It does not check the siege's
  scheduling prerequisites. A refusal is reported as `ScriptNotice::Failed`.

### 4. Client (`crates/acrux-client`)

- `stronghold.rs` keeps one `.glb` model per slot in the hub area at the
  simulation's tier, with collider and occluder, so construction, siege damage,
  and loaded games need no special handling. Replacing a collider rebakes the
  NavMesh. It also adds siege attacker visuals and keeps party avatars matched
  to the party.
- The Stronghold screen has Overview, Construction and Upgrades, Advisors and
  Roster, Missions and Events, and Treasury Log tabs. It opens with `K`
  (`controls.stronghold`) or from the Pause menu, is closed during combat, and
  is hidden when the campaign has no stronghold. Every command except the siege
  trigger has a control.
- `GameCommand::LoadArea` is now sent whenever an area is set up. Before, only
  the screens plugin sent it, so headless runs never recorded the current area.
- A load into a different area now applies after the area is synchronized, so it
  can no longer spawn a fresh party over the loaded one.

### 5. SDK and sample content

- `CampaignMetadata.stronghold` in `campaign.ron` optionally replaces the
  default `data/stronghold.ron`. It must be a safe campaign-relative path to an
  existing file.
- `ContentDatabase` appends a flattened terrain pad for each building slot to an
  outdoor hub area on load, so client, NavMesh bake, and validator see the same
  ground. A dungeon hub gets no pads and a validator warning.
- `Validator::validate_stronghold` checks the hub area, stage models, recipe and
  reward items, siege monsters, prerequisites (including tiers that can never be
  built), resources with no source, and overlapping pads.
- `data/test_campaign` has Ravenwatch Keep in `outdoor_meadow`: three buildings
  with two tiers each, two specialists, two missions, a potion recipe, a scroll
  research order, and a goblin raid from day 10. Nine building models were
  added.

### 6. Verification

- `cargo fmt --all`, `cargo check --all-targets --all-features`,
  `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo nextest run --all-features` (438 tests), and
  `cargo test --workspace --doc` pass.
- `acrux-cli campaign validate data/test_campaign` reports 0 errors and 0
  warnings, and both areas pass `--headless-verify`.
- A client integration test covers the success criterion: an upgrade deducts
  resources, completes after its game days, swaps the model, rebakes the
  NavMesh, and survives save and load.

### 7. Known Limitations

- **Nothing in the client was run in a window.** The screen layout, building and
  attacker rendering, animations, and health plates are covered only by headless
  tests.
- Siege combat is tested to its outcome in the simulation on flat ground. The
  client test checks that attackers appear, and removes them with an injected
  result. The validator's NavMesh bake does not include building colliders.

---

## Defect Fixes After Phase 7

- **Area changes keep the party.** `Simulation::spawn_party` builds the party
  from `party.ron` once. Later calls only move it, so sheets, experience,
  inventory, conditions, and created or recruited companions survive travel.
- **Area containers remember their contents.** The client registers them with
  `register_area_container` under `<area>/<interactable id>`. Changed contents
  are saved in `GameSnapshot::stored_containers`, so looting survives both
  leaving the area and loading a save. Container and NPC screens also open again
  after a save is loaded in the area it was made in.
- **`LoadArea` ends a conversation** and emits `DialogueEvent::Ended`.
- **Lasting feat bonuses apply.** Taking a feat with `MaxHpPerLevel`,
  `SpellPoints`, or `Skill` records it in `CharacterSheet::feat_bonuses`, which
  level-ups and skill checks read. Feats taken in an older save grant nothing
  retroactively.
- **Skill checks count every class.** Dialogue and script checks used only the
  primary class's skill grants.
- **New buildings do not trap anyone.** When construction finishes while the
  party is in the hub, party members and actors on the pad are set down just
  outside it.
- **Defeated monsters are removed from view** as well as from the simulation.

- **Defeated monsters stay defeated and doors stay as left.** The client names
  actors and doors `<area>/<authored id>`; the simulation remembers them across
  area changes and saves them in `GameSnapshot::defeated` and
  `GameSnapshot::doors`. A monster killed in a siege or spawned by a script has
  no authored id and is not recorded.
- **Loading always reloads the area**, even the one already loaded, so monsters
  killed or doors moved since the save are put back.

Actors removed by `despawn` in a script still reappear when the area is loaded
again, and saves from before this change record no defeats or doors. None of
these fixes has been watched in a windowed run.

## Phase 8: SDK v2 and Visual Campaign Builder

`acrux-sdk` is now both the headless content library and a desktop Campaign
Builder.

```bash
make run-sdk
cargo run -p acrux-sdk --features gui -- --campaign path/to/campaign
```

### 1. Layout

- `crates/acrux-sdk/src/editor/` is the editor model. It has no GUI dependency
  and is where the behavior is tested.
- `crates/acrux-sdk/src/gui/` draws that model with `eframe`/`egui` 0.38. It and
  its dependencies (`clap`, `dirs`, `eframe`, `egui`, `rfd`, `rodio`) exist only
  with the `gui` feature, which the `acrux-sdk` binary requires.
- `crates/acrux-sdk/src/scaffold.rs` and `templates/` create new campaigns for
  both the builder and `acrux-cli campaign init`.

Deviation from the plan: `acrux-terrain` is not behind the `gui` feature. The
library validator needs it for NavMesh and WFC checks, so headless validation
and the client depend on it.

### 2. Editor model

- Each campaign file is a document held as `serde_json::Value` and written back
  through its typed domain struct, so a save can never write content the game
  cannot read. An invalid document blocks the whole save and is named.
- `editor/schema/` describes every type declaratively. One form engine draws all
  database tabs from it, with enum drop-downs and cross-reference pickers.
- Undo and redo keep before and after snapshots; consecutive edits from one
  widget collapse into one step.
- Only modified files are rewritten, atomically. The leading comment block of a
  RON file is preserved; comments further down a **modified** file are lost.
- Validation runs the real loader and `Validator` over a scratch copy, so it
  checks unsaved work.

### 3. Builder tabs

- Database tabs: Metadata, Config, Audio (with playback), Models, Party, Items,
  Spells, Conditions, Monsters, Classes, Levels, Races, Proficiencies, Skills,
  Quests, Dialogues, NPCs, Stock Templates, Feats, Companions, Banter, and
  Stronghold. These are generated from the schema rather than ported line by
  line from the Antares editor.
- Areas: a software-rendered 3D preview of terrain or WFC layout; noise and
  biome sliders; flatten, road, pin, place, waypoint, patrol, and trigger tools;
  drag and drop from the `.glb` asset list; and a NavMesh walkability overlay.
- Models: the GLTF inspector lists bones and clips, maps sockets and animations
  automatically or by drop-down, and previews scale and yaw against a 1.8 m
  reference.
- Scripts: highlighted editor, line gutter, live compile errors from
  `acrux_script::check_syntax`, and the Template Script Wizard (locked door,
  skill-check trap, ambush, merchant greeting, quest trigger). The wizard writes
  the script and binds it in one undo step.
- Validation: findings list, save and package to `.tar.gz`, and install.

### 4. Playtest and command line

"Playtest From Cursor" saves, then starts `acrux-client` with `--campaign`,
`--area`, `--stream-radius=1`, and `--spawn=x,y,z`. The client gained `--spawn`.
`acrux-cli` gained `campaign init` and `campaign validate --deny-warnings`.

### 5. Workspace configuration

Settings come from `sdk_config.yaml`, then `ACRUX_SDK_*` environment variables,
then command line flags. The file is `--config`, else `ACRUX_SDK_CONFIG`, else
`./sdk_config.yaml`, else `acrux/sdk_config.yaml` in the user configuration
directory. The repository root has a commented example.

### 6. Verification

- `cargo fmt`, `check`, `clippy -D warnings`, 465 tests under `nextest`, and all
  doc tests pass; `data/test_campaign` validates with no findings and both areas
  pass headless verification.
- Tests cover every schema variant of every document, fixture round trips,
  undo/redo/save, area tools, execution of every wizard template, `.glb`
  extraction, settings precedence, a new campaign edited, packaged, installed,
  and played headlessly, and egui frames that draw every tab, click the
  viewport, and drop an asset.
- The Areas, Scripts, Models, Dialogues, Stronghold, and Validation tabs were
  checked in a real window from screenshots. A fresh campaign also ran in a
  windowed client with the playtest arguments.

### 7. Known limitations

- `cargo audit --deny warnings` passes only because `.cargo/audit.toml` ignores
  14 notices by id, each with its reason: `heapless` (unsound, fixed upstream in
  a release `rstar` cannot use yet), and unmaintained `bincode`, `ttf-parser`,
  `zvariant`, `zvariant_derive`, and `zbus_names`. None is a reported
  vulnerability. The `heapless` entries are memory-safety bugs that remain in
  the build until `rstar` upgrades. `chrono` was replaced with `time`.
- Not exercised by hand with a mouse: camera orbit and pan, drag to move, the
  brush tools in the window, native file dialogs, audio playback, and the
  Playtest button itself.
- The 3D preview draws painter's-algorithm flat shading without textures or
  animation, so intersecting geometry can sort wrongly.
- The preview shows at most 5x5 chunks around a chosen center.

---

## Quest Progression and Player-Initiated Combat

Two gaps against the plan: quest objectives were never recorded, and the party
could not start a fight.

### Quest progression (`acrux-sim/src/quests.rs`)

`QuestEngine::record` was only ever called by its own tests, so a stage advanced
only when a script or dialogue forced it. The simulation now feeds it after
every command:

| Objective       | Source                                                |
| --------------- | ----------------------------------------------------- |
| `KillMonsters`  | Queued when a fight ends, whatever its outcome        |
| `TalkToNpc`     | Interacting with an NPC bound to a definition         |
| `DeliverItem`   | The same interaction takes carried, unequipped copies |
| `CollectItems`  | Copies the party carries or wears                     |
| `CustomFlag`    | The current story flag                                |
| `ReachLocation` | Living party members while time advances              |
| `EscortNpc`     | The NPC's position while time advances                |

`GameEvent::Quest` reports `Progressed`, `Advanced`, and `Completed`, and the
game log shows each one. Stages forced by scripts and dialogue report the same
events and grant rewards through the same code.

### Attacking a monster (`acrux-sim`)

Interacting with a living monster now starts a `CombatEncounter` at current
positions. A distant target is approached first, so a click cannot pull a fight
from across the area. Others join through the usual reinforcement rule. The
hover tooltip and log say `Attack` instead of `Confront`.

### Verification

- `quests_tests.rs` completes a quest through each non-kill objective, then
  covers attacking in reach, attacking from a distance, talking to an NPC
  without starting a fight, and counting the kill.
- `cargo fmt`, `check`, `clippy -D warnings`, and `cargo test --workspace` pass,
  the test campaign validates, and both areas pass headless verification.
- Not checked in a windowed run.

---

## Party Buffs and Progression Rewards

### Buff spells

`ActiveSpells` was filled and counted down but never read, and casting a buff in
combat did not record it at all. Combat casts now record buffs for party
members, and the combat view reads them:

| Buff         | Effect                                               |
| ------------ | ---------------------------------------------------- |
| `Shield`     | Adds its magnitude to party armor class              |
| `Blessing`   | Adds its magnitude to party attack rolls             |
| `Protection` | Adds its magnitude as resistance percentage          |
| `Light`      | The client carries a lamp on the lead (`light_buff`) |

Buff durations are in game minutes, and the clock does not run during a fight,
so a buff cannot expire in the middle of one.

### Rewards and dialogue actions

| Reward or action                | Behavior                                    |
| ------------------------------- | ------------------------------------------- |
| `Experience`, `GrantExperience` | Split between living members, who level up  |
| Quest `LearnSpell`              | The lead, else the first member who can     |
| Dialogue `LearnSpell`           | The lead only, as the schema documents      |
| `UnlockQuest`                   | Starts the quest, as companion unlocks do   |
| `TriggerEvent("name")`          | Runs `on_event(ctx)` in `scripts/name.rhai` |

Learning a spell needs a class of the same school. Casting still enforces the
level. `UnlockQuest` leaves a quest already started or completed alone, and
reports a rejection if the quest cannot start yet. The validator now flags a
`TriggerEvent` whose script has no `on_event`.

### Verification

- Tests cover each buff's effect on combat numbers, each reward kind, the
  dialogue actions, and the new validator finding.
- `cargo fmt`, `check`, `clippy -D warnings`, and `cargo test --workspace` pass,
  the test campaign validates, and both areas pass headless verification.
- The `Light` lamp has no automated test and has not been seen in a window. The
  test campaign has no `Light` spell.

## Remaining Plan Gaps

A second audit pass against the implementation plan closed the following gaps.

### Equipment and animation

- Authored `equipment` models are now worn items. `Party::attach_sheets` equips
  the matching item, so starting swords, shields, and helms affect combat
  numbers, and avatars show whatever a member currently wears.
- Combat events play one-shot attack, ranged attack, cast, hit, and die clips.
  `combat_anim.rs` holds the pose so walk and idle syncing cannot overwrite it.
  A slain monster stays until its death clip ends, and a downed party member
  stays down until healed. `AttackResolved` gained a `ranged` flag.

### World and roster

- Ground items can be picked up, all or nothing, from their `contents`. A taken
  item stays gone across area changes and saves.
- `party.ron` may list `recruits`. `RecruitToParty` and `RecruitToInn` work, inn
  screens offer "Join" and "Leave here", and lodgers are saved. The roster is
  capped at 18. The test campaign adds Dagna, sent to Mara's inn from Elder
  Maren's donation reply.
- The `OpenInn`, `OpenMerchant`, `OpenTemple`, and `OpenTraining` dialogue
  actions open their screens.

### Rules, visuals, and housekeeping

- Gem costs are charged. The party carries gems from `starting_gems` and combat
  loot, in and out of combat.
- Threat rings, spell templates, and the path preview are flat bands on the
  ground instead of one-pixel lines.
- The validator rejects a `TriggerEvent` name that cannot name a script file.
- Oversized files were split to stay under the 800-line ceiling, the Phase 3
  plan boxes were ticked, and the README no longer describes grid exploration.

### Not done

- `move_to_waypoint` still moves instantly.
- `OpenSkillTraining` does nothing because there is no skill training screen.
- Distance units can only be changed in `config.ron`.
- `acrux-terrain` is not behind a `gui` feature, because the validator uses it.
- `cargo audit` passes only with the ignored upstream notices in
  `.cargo/audit.toml`.

### Verification

- `cargo fmt`, `check`, `clippy -D warnings`, `cargo test --workspace` (925
  tests), and `cargo audit` pass, the test campaign validates, and both areas
  pass headless verification.
- A scripted run in a window covered pickup, dialogue, inn leave and join, a
  fight, and save and reload. Attack, ranged, hit, and die clips started.
- The run found the combat turn bar, hotbar, and initiative ribbon hidden behind
  the portrait strip and status bar. They now sit clear of both.
- Not seen: the cast clip, spell templates, the path ribbon, mouse input, the
  stronghold, and the dungeon area.

## Companions Left Behind on Hills

Outdoor steps were checked only against obstacles, so keyboard movement could
take the lead onto slopes the NavMesh excludes (over 42 degrees). Companions
path on the mesh and reported "cannot get there".
`ClientMovementWorld::resolve_step` now refuses a step that lands more than 0.3
m off the mesh, unless the walker is already off it.

A headless run steering the party in 12 directions had companions left 12 to 17
m behind in three, and an endless loop in the `landmass` path query in one.
After the change all 12 keep the party together and none hangs. The loop is in
the dependency and is only avoided here, not fixed.

## Slain Monsters Standing Up

A monster killed while others still fought played its death clip, then returned
to its idle stance and looked alive, though it could not be attacked. Only
downed party members held the death pose, and the monster stays in the
simulation until the encounter ends. `Simulation::is_down` now covers both, so
the body stays on the ground until the fight ends and it is removed.

Bodies and looting are described in "Bodies and Searchable Loot" below.

## Pause Menu: Exit, Audio, and Display

The Esc menu now has an Exit game button that asks "Quit without saving?" before
closing the game, with Yes and No. Quitting is allowed during combat.

It also has Audio and Display sections. Audio has sliders for master, music,
ambient, effects, and interface volume. Display has fullscreen, window size from
a short list, and interface scale (0.75 to 2.0, applied to both the egui screens
and the Bevy HUD).

The choices are player preferences, not campaign data. They are saved to
`<data>/acrux/preferences.ron` in the per-user data directory (beside the save
folders) and apply to every campaign. They are read before the window opens, so
the window starts at the chosen size. A missing or damaged file gives the
defaults, and values out of range are clamped. Volumes stay at the campaign's
values until the player moves a slider.

The Controls screen is described below.

## Camera Rotation, Key Maps, and the Controls Screen

Q and E now rotate the camera left and right in both camera modes, at
`camera.key_rotate_deg_per_sec` (default 90) from `config.ron`. The mouse drag
still works.

All bindable keys are now one `KeyMap` in `acrux-domain`. It adds the two
rotation keys and the four combat keys (dash, disengage, end turn, flee), which
were fixed in code, and `Enter` joins the bindable keys. The campaign's key map
is the `key_map` section of `campaign.ron`. The `controls` section of
`config.ron` keeps only the tuning (speeds, interaction radius, double-tap
time); key entries left in an old `config.ron` are ignored. The campaign
builder's schema follows: keys are on the campaign metadata form, not the config
form. Combat hotkeys are looked up through the key map by `hotkey_command`.

The pause menu has a Controls button that opens a list of actions grouped as
Movement, Camera, Party, Screens, and Combat. Click an action, press a key, and
it is bound; Esc cancels. A key another action already uses swaps with it. "Use
campaign keys" drops the player's changes. Esc, the maneuver hotbar, and the
party slot keys are fixed and listed as such.

The player's keys are the `key_map` field of the save game (absent or empty
means the campaign's keys), so loading a save restores the keys it was saved
with and a new game starts from the campaign's. Old saves still load. Nothing
the player does changes the campaign on disk.

## Bodies and Searchable Loot

A monster killed in a fight now stays where it fell. The simulation keeps its
interactable but changes it to the new `Body` kind, named "Body of Goblin", with
the verb "Search". The client updates the visual to match, and the death pose is
held for good (`Simulation::is_down` is true for a body), so the last frame of
the death clip stays on screen. A body can no longer be attacked.

The campaign chooses what happens to loot with `search_bodies` in `config.ron`.
When it is `false` (the default), coin, gems, and items go to the party when the
fight is won, as before. When it is `true`, experience still comes at once, but
each monster's items wait in its body's container and its coin and gems are
handed over the first time the body is searched. Searching opens the same
container screen as a chest, so the party takes items one at a time. The test
campaign sets it to `true`.

Bodies are remembered. A body of an authored area monster is kept in the area
memory by the monster's key, with its name, position, remaining coin and gems,
and remaining items, and it is part of the save game (`bodies`, absent in older
saves). When the area is set up again, whether after a visit elsewhere or a
load, the monster is not placed; its body is, where it fell, with the loot not
yet taken. The client lays it down at once by playing the death clip at high
speed, then holds the last frame. Monsters that were not placed by an area have
no key, so their bodies last only until the area is left.

## Characters File

`data/party.ron` is now `data/characters.ron`. It has one `characters` list
instead of `members` and `recruits`, and each character has `in_party`. Those
marked in party, in file order, are the starting party and the first is the Lead
Character; the others are recruitable. `starting_gold` and `starting_gems` stay
in the file. The file type is `CharactersFile`; the game still works with the
split `PartyDefinition` it converts to, so nothing outside loading changed.

Old campaigns are converted. Loading a campaign that has only `party.ron` reads
it in the old form (`PartyDefinition::from_ron` accepts both). Opening such a
campaign in the campaign builder writes `characters.ron` and renames the old
file to `party.ron.old`, so nothing is deleted. A campaign with both files uses
`characters.ron`. The campaign builder's tab is still called Party; renaming it
to Characters is part of the SDK navigation work.

## SDK Navigation: Characters and Stronghold Tabs

The Party tab is now the Characters tab, and it and the Stronghold tab use the
same two-column layout as the other list tabs.

- Both files are single structs that hold record lists, so they keep their
  layout. `Table::settings()` names the shape of the fields that are not lists
  (`PARTY_SETTINGS`, `STRONGHOLD_SETTINGS` in `editor/schema/world.rs`), and
  that is what marks a tab as split.
- `gui/records.rs::split` draws the left column from the file's own shape: a
  Settings entry, then each list field (characters; or building slots,
  specialists, missions, recipes, sieges) with Add and Delete and its items. The
  right column edits the selected item or the settings.
- Characters are listed with "(in party)" when `in_party` is set; the flag is an
  ordinary check box in the character form.
- New items get an id no other item in that list uses.
- Other tabs are unchanged.

## Stat and Level Rules

Stat limits, the stat modifier formula, and leveling are campaign settings in
the `rules` section of `campaign.ron`
(`acrux_domain::system_rules::SystemRules`, a field of `CampaignMetadata`).
Every default is the old hardcoded behavior, so a campaign without a `rules`
section plays as before. The stat names are still the Might and Magic ones.

- **`StatRules`**: `min` (0), `max` (255), and `default` (10). Racial modifiers
  and starting stats are clamped to the range when a character is created, and
  potions or spells that boost an attribute are clamped after they are used. A
  character with no authored `stats` starts with every attribute at `default`.
- **`ModifierRule`**: the bonus is `floor((value - base) / divisor)`, with base
  10 and divisor 2 by default. A divisor of 0 gives no bonus. Combat (attack,
  damage, armor class), spell damage, skill checks in dialogue, hit points, and
  the level-up screen use it through `SystemRules::bonus`.
- **`LevelRules`**: `starting_level`, `max_level`, `mode` (automatic or NPC
  trainer), `trainer_base_cost` (replaces each NPC's fee when set), `base_xp`
  and `xp_multiplier` for the fallback curve
  `base_xp * (level - 1) ^ xp_multiplier`, `hp_gain` (`Roll`, `Average`, or
  `Max`), and `hp_uses_modifier`. A class's table in `levels.ron` still wins
  over the fallback curve.
- **Where it lives at runtime**: `LevelDatabase` holds a `system: SystemRules`,
  set by `ContentDatabase::load_campaign` from the metadata. Because the
  database is already passed to `level_up`, `award_experience`, and
  `level_up_in_class`, their signatures did not change; the level cap and hit
  points come from it. `CharacterSheet::create_with` and `create_character` take
  the database and apply the starting level (levels above 1 add the average hit
  die, so a new character is the same every time) and the experience for it.
  `CharacterSheet::create` keeps the default rules for convenience.
- **Validator**: `SystemRules::problems` reports an inverted range, a default
  outside it, a negative divisor, a starting level above the cap, and a
  non-positive curve exponent. Authored character stats outside the range are
  reported against the character. The feat level check uses the campaign's cap.
- **Builder**: the Metadata tab has a `rules` form.

The stronghold follows the same modifier rule: `companion_rating`,
`StrongholdState::rating`, `stats`, and `daily_income` take the campaign's
`ModifierRule`, so a companion's rating at a post (and with it the keep's stats
and income) uses the campaign's formula. `MAX_LEVEL` and `formula_xp` remain as
the default values.

## Title Screen, Autosave, and Quick Save

- **Title screen**: `Screen::Title` is drawn over the whole window by
  `draw_title` with New Game, Load, and Quit. Load shows the saved games, and
  loading one closes the title. New Game closes it, because the campaign's
  starting state is already in place. Quit exits without asking. The binary
  inserts the `ShowTitle` marker resource, and `open_title` opens the screen at
  startup; tests and the headless verifier do not insert it, so they start in
  the world. While the title is open nothing opens over it, Escape and the
  hotkeys are ignored, and `run_simulation` does not advance game time, so the
  world waits behind it.
- **Autosave**: when the party enters an area (`AreaLoaded`),
  `ScreenState::autosave_pending` is set, and the `autosave` system saves to the
  `autosave` slot once the party stands in that area. Entering an area behind
  the title screen, and areas entered during combat or a conversation (which
  cannot be saved), do not autosave. The slot appears in the saved games lists
  like any other.
- **Quick save and load**: the key map has `quick_save` (F7) and `quick_load`
  (F8), which write and read the `quicksave` slot. F5 and F6 were not free
  because the combat hotbar and party slots use them. Both keys are rebindable
  on the controls screen, are in the campaign's `key_map`, and appear in the
  builder's key map form. A campaign without them gets the defaults.

## Pause Stops Time, Main Menu, and the Time System

- **Pause**: `ScreenState::time_frozen` is true while the pause menu or the
  title screen is anywhere in the screen stack (so Controls opened from Pause
  stays frozen). `run_simulation` sends no `Advance` command then, which stops
  the clock, combat, movement, and the sky together. Inventory, spellbook, and
  the other panels still let time run, as before.
- **Main menu**: the pause menu has a Main menu button
  (`ScreenAction::MainMenu`) that clears the stack and opens the title. The
  first title button reads Resume instead of New Game while a game is in
  progress. Starting a different game still means loading a save; New Game does
  not reset the world.
- **Calendar**: `GameTime::day` is still the count of adventure days, so
  stronghold timers, shop restocks, and saves are unchanged. `Calendar`
  (`days_per_month`, `months_per_year`, `start_year`; default 30, 12, 1) decides
  how that count is shown: `GameTime::date` returns year, month, and day of
  month, and the HUD clock reads `Y1 M2 D3 07:05`. `GameTime` also gained
  `advance_hours`, `advance_days`, and `is_night`.
- **Time rules**: `rules.time` in `campaign.ron` holds `minutes_per_second`
  (game minutes per real second; `0.0` makes time move only when the party rests
  or trains) and the `calendar`. The simulation reads the rate each frame,
  `SystemRules::problems` rejects a negative rate or an empty calendar, and the
  builder's Campaign tab edits both.

## Clock Seconds, Month Names, Combat and Travel Time

- **Seconds**: `GameTime` has `second` (serde default 0, so old saves load) and
  `advance_seconds`, which returns the whole minutes crossed. The simulation
  clock now counts game seconds (`minutes_per_second * 60` per real second) and
  `Simulation::pass_seconds` hands the crossed minutes to `minutes_passed`, so
  conditions and spell durations still tick on whole minutes. The HUD still
  shows minutes only.
- **Month names**: `Calendar.month_names` is empty (months show as `M2`) or has
  one name per month (`Y1 Frostmoot D3 07:05`). `SystemRules::problems` rejects
  any other length. `Calendar`, `TimeRules`, and `SystemRules` are no longer
  `Copy`.
- **Combat rounds**: each `RoundStarted` advances the clock by
  `time.combat_seconds_per_round` (default 6; 0 is free). Only the clock moves,
  because combat conditions already count in rounds.
- **Travel**: `LoadArea` spends `time.travel_minutes` (default 10; 0 is free)
  when the party is already in an area, through `pass_seconds`. The first area
  of a game and loading a save are free. Walking inside an area already costs
  time through the real-time rate.
- The builder edits the two settings and the month names on the Metadata tab,
  and the test campaign names its twelve months.

## New Game Starts Over

`capture_new_game` keeps a `GameSnapshot` (the `NewGameSnapshot` resource) when
the party first arrives in the first area; the world waits behind the title
screen, so nothing has happened yet. `ScreenAction::NewGame` sets
`ScreenState::new_game_requested`, and `apply_new_game` restores that snapshot
into the simulation and asks for the area to be rebuilt the same way a load
does. It is refused during combat, which a restore would leave running. When the
title was reached from play it shows Resume, New Game, Load, and Quit; at
startup it shows New Game, Load, and Quit and New Game only closes the title.

## Advancing Past a Fallen Combatant Mid-Turn

- **Simulation turn handoff**: `Simulation::cmd_turn` now checks after every
  turn command whether the encounter is still active and the current party
  member has fallen (`hp == 0`) or become incapacitated (for example, from a
  provoked Opportunity Attack during `walk_to` or catching themselves in an area
  spell). When so, it ends that turn immediately via `end_turn`, advancing to
  the next living, capable combatant instead of leaving the turn stuck on a
  fallen character.
- **Opportunity attacks and monster turns**: `walk_to` stops movement when an
  opportunity attack incapacitates the mover as well as when it downs them, and
  `monster_turn` stops its action loop if the monster falls or is incapacitated
  mid-turn.
- **Client combat view**: `CombatView::apply` clears `RibbonEntry::out` when a
  combatant previously at 0 HP receives a `HealthChanged` event with `hp > 0`
  (resurrection), so `is_party_turn` does not block input on their next turn.

## Outdoor Terrain Contrast, Passability Readability, and Dense Native Grass

- **Splat-weight contrast (`acrux-terrain/src/chunk_mesh.rs`)**:
  `score_splat_layer` now uses exponential elevation falloff, sharp slope and
  moisture cutoffs, cliff-layer slope preference (`rock`/`cliff`/`stone`), and
  squared contrast sharpening so flat meadow, dirt roads, shore sand, and steep
  rock separate cleanly instead of averaging into low-contrast beige.
- **Linear PBR albedo, procedural normal relief, and dynamic cliff rock
  (`terrain_material.rs`, `terrain_splat.wgsl`)**:
  `TerrainSplatUniform::from_layers` converts authored sRGB layer colors to
  linear space via `srgb_array_to_linear_vec4`, resolves the cliff rock layer
  index dynamically via `select_cliff_layer_index` instead of hardcoding layer
  1, and aligns the cliff slope transition (`36..42 deg`) with
  `NavConfig::max_slope_deg`. `terrain_splat.wgsl` perturbs `pbr_input.N` using
  triplanar 3-octave FBM, ridged multifractal granite crags, downslope erosion
  flutes, strata, and turf/gravel micro-relief, with crevice ambient occlusion
  in `pbr_input.diffuse_occlusion`, alpine ridge lightening, and mossy ledges.
  `outdoor_meadow.ron` drops its duplicate `meadow_sun` directional light
  (`SkyPlugin` already drives `SkySunLight`) and uses physically balanced
  weathered granite, meadow, and dirt albedos.
- **Sky celestial shadow casters (`sky.rs`)**: `SkySunDisc`, `SkyStarField`, and
  `SkyCloudLayer` now carry `NotShadowCaster` and `NotShadowReceiver` so the
  opaque sun disc at `sun_dir * SUN_ORBIT_RADIUS` no longer casts a 17 m
  circular shadow onto `(0, 0, 0)`. `sun_direction_for_time` also tilts the
  solar arc (`z = 0.52`) for stronger terrain relief shading and cooler sky
  ambient fill.
- **Minimap steep-slope shading (`minimap_math.rs`, `minimap.rs`)**:
  `terrain_color_with_slope` shades slopes above `36..42 deg` as dark slate so
  impassable cliffs stand out on the outdoor minimap as well as in 3D.
- **Dense native WESL grass (`grass.rs`, `grass/pipeline.rs`,
  `grass_instanced.wgsl`, `terrain_render.rs`)**:
  - `build_grass_patch_mesh` packs 15 curved 3-segment blades into each
    instanced patch with golden-angle spacing, varied lean/height/yaw, and deep
    root-to-tip ambient occlusion.
  - `GrassInstanceBatch` is backed by `Arc<Vec<GrassInstanceGpu>>` and
    `prepare_grass_instance_buffers` tracks `source_ptr`, eliminating per-frame
    CPU cloning and GPU vertex buffer re-uploads.
  - `build_chunk_grass_batch` uses a jittered stratified grid scaled by chunk
    `LodLevel` (`100%` / `45%` / `15%`), excluding roads (`road_mask > 0.15`),
    flattened pads, water, and slopes above `max_slope_deg`.
  - `grass_instanced.wgsl` and `GrassWindUniform` (144 bytes) add linear tint
    conversion, camera distance fade, rolling two-octave wind gusts, world-space
    hue variation, and live party trampling via `sync_grass_interactors`.

## Combat Ally Spell Targeting (Heal, Cure, Buffs)

- **Target-aware spell aiming (`combat.rs`, `combat/input.rs`)**:
  `Targeting::Spell` now records the spell's `SpellTarget` alongside `shape` and
  `range_m`, with `Targeting::targets_ally` and
  `Targeting::accepts_party_member` helpers. `spell_click_command` resolves
  `SpellClick` (`Ally`, `Hostile`, `Ground`) against `SpellTarget` and AoE flags
  so `SpellTarget::Ally` spells (such as `Heal Wounds` and `Cure Poison`) accept
  only party members and ignore clicks on monsters or empty ground,
  `SpellTarget::Enemy` spells accept only monsters, `SpellTarget::Caster`
  accepts the caster, and `SpellTarget::Party` centers on the caster.
- **3D party picking and hover visuals (`input/picking.rs`, `input/hover.rs`)**:
  `PointerTarget::PartyMember` is returned when `probe_pointer` runs while
  `Targeting::targets_ally()` is true, testing both `PartyAvatar` meshes and
  humanoid bounds (`PARTY_AVATAR_HALF_EXTENTS`) while preserving normal
  click-through during exploration and hostile targeting. Hovering a party
  member displays the spell name, target name, distance (and out-of-range
  status), a pointer cursor, and a green outline; red monster attack highlights
  are suppressed while aiming ally spells.
- **Portrait strip, initiative ribbon, overlays, and spellbook
  (`hud/portraits.rs`, `combat/hud.rs`, `combat/overlay.rs`,
  `screens/state.rs`)**:
  - Clicking a party portrait on the bottom strip casts the aimed ally, caster,
    or party spell on that member (`combat_portrait_target_clicks` ordered after
    `handle_portrait_presses`, which yields instead of switching lead). Valid
    in-range portraits show a green border.
  - Initiative ribbon cards carry `RibbonCard` and emit `RibbonPressed`, letting
    players click party or enemy cards to target spells and highlighting valid
    cards.
  - `draw_overlays` rings living in-range party targets in green while aiming
    ally/caster/party spells; `update_hint` shows the spell's display name and
    target-specific instructions; `ScreenAction::SelectSpell` closes the
    spellbook so the battlefield is immediately visible.

## Unified Procedural Object Engine and Shared WESL Wind

Implemented Pattern A genre-agnostic procedural 3D asset generation across
`acrux-domain`, `acrux-terrain`, and `acrux-client` with optional per-model
`.glb` overrides and a shared pause-aware WESL wind library:

- **Domain schemas (`crates/acrux-domain/src/procedural.rs`, `models.rs`,
  `areas.rs`, `stronghold.rs`)**:
  - Added `ProceduralModelSpec` (`Tree`, `Shrub`, `Boulder`, `Building`,
    `Actor`) with setting-neutral traits, `ProceduralSurfaceKind` (11 semantic
    roles), `GroundcoverShape` (5 blade/frond shapes), `BranchingStyle`,
    `LeafCardPattern`, `BuildingMassing`, `RoofStyle`, `WallTrimStyle`,
    `BodyPlan` (`Biped`, `MultiLegged`, `Serpentine`, `Amorphous`),
    `QuadrupedGait`, `SerpentineLocomotion`, `ActorAttachment` (up to 8 per
    actor), `HeadgearStyle`, `MaterialSlot`, canonical bone names, default
    sockets, `recommended_collider`, and `validate_collider` drift checks.
  - Extended `ModelAssetDef` with optional `procedural` and `visual_source()`
    resolution where non-empty `glb_path` always overrides `procedural`, while
    `resolved_sockets()` merges explicit socket overrides onto procedural actor
    defaults.
  - Added required `wind: WindConfig`, `grass: GrassConfig` (multi-layer
    `GrassLayerConfig`), `trees: TreeConfig`, `buildings: BuildingConfig`, and
    `sky: SkyConfig` sections on `OutdoorGeneratorConfig`, replaced
    `ScatterRule::model_id` with weighted `variants: Vec<ScatterVariant>`, and
    added `domain_warp_strength`, `terrace_steps`, and `cliff_slope_deg` on
    `TerrainNoiseConfig`.
  - Replaced hardcoded stronghold kind enums with campaign-authored
    `StrongholdDefinition::kind: ContentId`.
- **Headless mesh, rig, and pose generators
  (`crates/acrux-terrain/src/procgen/`)**:
  - Added `builder.rs` (`ProcLod::{Lod0, Lod1}`, `ProcSubMesh`,
    `ProcObjectMesh`, `MeshBuilder`), `tree.rs`, `shrub.rs`, `boulder.rs`,
    `building.rs`, `actor.rs` (`build_actor_rig`, `flatten_actor_rig`), and
    `actor_pose.rs` (`BonePoseDelta`, `evaluate_actor_pose`), dispatched through
    `generate_procedural_object`.
  - Updated `crates/acrux-terrain/src/scatter.rs` to pick weighted variants and
    emit deterministic `variant_seed` values per `ScatterInstance`.
- **Shared WESL wind library and Bevy `0.20.1` materials
  (`crates/acrux-client/`)**:
  - Added `wind.rs` and `assets/shaders/wind_common.wesl`
    (`embedded://acrux_client/wind_common.wesl`, imported as
    `acrux_client::wind_common`) with 32-byte `WindFieldUniform` /
    `WindFieldShaderUniform`, `WindSettings`, `BuildingSettings`,
    `OutdoorEnvironmentParams`, and pause-aware `advance_wind_clock`.
  - Added `foliage_material.rs` and `assets/shaders/foliage_wind.wesl`
    (`FoliageWindUniform`, 80 bytes at binding `100`) plus a procedural
    `512x256` RGBA8 `3x2` leaf cutout atlas (`170x128` cells, 2-texel inset, BFS
    nearest-opaque RGB dilation, and solid white `SculptedBlob` cell).
  - Added `building_material.rs` and `assets/shaders/building_weathering.wesl`
    (`BuildingWeatheringUniform`, 48 bytes at binding `100`) for world-space
    grime, `UV_1.x` ground contact weathering, and upward-facing snow.
  - Added `actor_material.rs` and `assets/shaders/actor_surface.wesl`
    (`ActorSurfaceUniform`, 64 bytes at binding `100`) plus
    `sync_actor_surface_materials` driving cloth/tendril wind sway, unflipped
    open-sheet normals, lower-boot/hem weathering, and snow while preserving
    per-material `ground_weathering_strength`.
  - Updated `grass.rs` and `assets/shaders/grass_instanced.wgsl` to import
    `acrux_client::wind_common`, support all five `GroundcoverShape` patch
    geometries, and expand `GrassWindUniform` from 144 to 176 bytes with the
    shared 32-byte `WindFieldUniform` and `emissive_color`.
  - Added `procedural_models.rs` (`ProceduralModelCache`,
    `ProceduralModelPlugin`) and `actor_animator.rs` (`BoundActorSkeleton`,
    `ActorLookTarget`) for on-demand mesh/material caching, bone hierarchy
    playback, and head look-at clamping.
- **SDK authoring, live previews, and fixture migration (`crates/acrux-sdk/`,
  `data/test_campaign/`)**:
  - Added five procedural `CampaignValidationError` variants
    (`InvalidProceduralModel`, `ProceduralModelHasRigBindings`,
    `MissingProceduralSocketBone`, `MissingProceduralCollider`,
    `ProceduralColliderMismatch`), updated `Validator::validate_models` and
    `validation_session::validate_member` for procedural actors and
    `resolved_sockets()`, added `PreviewMesh::from_proc_object` and
    `PreviewMesh::from_actor_rig`, re-keyed `MeshLibrary` on
    `(glb_path, procedural)`, added the read-only `"Procedural Inspector"` in
    `models_tab.rs`, and renamed `"Assets (.glb)"` to `"Models"` in
    `area_panels.rs`.
  - Migrated `data/test_campaign/data/models.ron` to 39 entries (28 procedural +
    11 `.glb` fixtures, with `hero_knight` keeping `hero_knight.glb` alongside
    `procedural: Some(Actor(...))` as a live `.glb`-override showcase), removed
    the 22 obsolete `.glb` fixtures from `glb_builder.rs` and
    `data/test_campaign/assets/models/`, updated `outdoor_meadow.ron` to
    weighted `meadow_trees` scatter (`oak_tree`, `birch_tree`, `pine_tree`,
    `dead_tree`), and converted starter campaign templates
    (`crates/acrux-sdk/templates/{models.ron,area.ron}` and `scaffold.rs`) to
    100% procedural with zero generated `.glb` files.

## Campaign Authoring Tutorials

- **New tutorials (`docs/tutorials/`)**:
  - Added `create_a_campaign_with_the_cli.md`, which walks a new user through
    `acrux-cli campaign init`, editing the scaffolded RON files, `validate`,
    playing with `acrux-client`, and `package` / `install`.
  - Added `create_a_campaign_with_the_sdk_ui.md`, which covers launching
    `acrux-sdk --features gui`, the **New campaign** dialog, the content tabs,
    the Areas tools, **Validation**, **Playtest From Cursor**, and packaging.
  - The two are separate documents because the workflows differ; both produce
    the same on-disk campaign and cross-link each other.
  - Linked both from the README Documentation list. Command output shown in the
    CLI tutorial was captured from a real run.

## Skinned Procedural Humanoid Templates and Headless Blender Baker

Replaced the segmented mannequin look on bipedal humanoids with a reusable
headless Blender baking pipeline feeding compact embedded `.ahmt` binary
templates and GPU vertex skinning:

- **Headless Blender baker (`scripts/bake_humanoid_template.py`, `Makefile`)**:
  - Added `make bake-humanoid INPUT=... OUTPUT=...` running Blender headlessly
    to normalize any clay humanoid `.glb` (`+Y` up, `+Z` forward, feet grounded
    at `Y = 0`, unit height), strip clay textures, decimate into symmetric
    `LOD0` (`2,000` tris) and `LOD1` (`700` tris), auto-detect anatomical
    landmarks (crotch, waist, chest, shoulders, elbows, wrists, neck, head,
    knees, ankles) to build Acrux's canonical 19-bone `Biped` armature, compute
    smooth 4-influence heat-map weights (`ARMATURE_AUTO` with geometric capsule
    fallback), bake crevice ambient occlusion, classify anatomical material
    zones (`Skin`, `UpperOutfit`, `LowerOutfit`, `BootsTrim`), and write a
    versioned little-endian `.ahmt` file.
  - Baked `temp/humanoid_female_5_rigged.glb` (`5.18 MB`, `18,980` tris,
    unrigged) into
    `crates/acrux-terrain/assets/humanoid_templates/female_average.ahmt`
    (`76.4 KB` for both LOD0 and LOD1).
- **Domain and terrain skinned template loader
  (`crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/humanoid_template.rs`, `builder.rs`,
  `actor.rs`)**:
  - Added `HumanoidTemplate` (`ProceduralLoft`, `FemaleAverage`) on
    `BipedSpec::template` (`#[serde(default)]`).
  - Extended `ProcSubMesh` with optional `joint_indices` and `joint_weights` and
    `GeneratedActorRig` with optional `skinned_mesh` and `inverse_bind_poses`.
  - Implemented zero-dependency `.ahmt` parsing (`parse_humanoid_template`,
    `load_builtin_template`), parametric `BipedSpec` deformation (`height_m`,
    `build_bulk`, `shoulder_width_ratio`, `hip_width_ratio`, `head_ratio`,
    `posture_hunch_deg`) applied consistently to bind-pose vertices and bones
    with recomputed smooth normals and inverse bind matrices, A-pose-to-relaxed
    standing rest rotations, anatomical surface splitting (`ActorPrimary` skin,
    `ActorSecondary` tunic/shaded trousers, `ActorTrim` boots/belt), and shared
    CPU skinning in `pose_actor_rig` / `flatten_actor_rig`.
- **Client GPU skinning, SDK preview, and test campaign (`crates/acrux-client/`,
  `crates/acrux-sdk/`, `data/test_campaign/`)**:
  - Added `@if(SKINNED)` vertex skinning (`skinning::skin_model`,
    `skinning::skin_normals`, `skinning::skin_prev_model`) to
    `assets/shaders/actor_surface.wesl`.
  - Updated `procedural_models.rs` to upload `ATTRIBUTE_JOINT_INDEX` /
    `ATTRIBUTE_JOINT_WEIGHT`, cache `SkinnedMeshInverseBindposes`, and spawn
    Bevy `SkinnedMesh` children bound to the canonical `BoundActorSkeleton` bone
    entities while keeping modular attachments and sockets intact.
  - Updated `PreviewMesh::from_actor_rig` in `acrux-sdk` to share
    `pose_actor_rig` so the SDK 3D preview renders animated skinned humanoids,
    and enabled `template: FemaleAverage` on `hero_ranger`, `hero_cleric`, and
    `hero_mage` in `data/test_campaign/data/models.ron`.
- **Body-conforming garments, upgraded attachments, and scale-normalizing gear
  baker (`scripts/bake_humanoid_template.py`, `scripts/bake_gear_template.py`,
  `humanoid_template.rs`, `actor.rs`)**:
  - Added anatomical seam bisection (`bmesh.ops.bisect_plane` at boot tops,
    waist belt, neckline, and wrist cuffs) in `bake_humanoid_template.py` so
    decimated material zone transitions stay crisp (`female_average.ahmt`:
    `85.8 KB`, `2,212` tris LOD0 / `826` tris LOD1).
  - Replaced rigid cylinder `TorsoGarment` barrels on templated humanoids with
    GPU-skinned bodice shells extruded along deformed body normals, smoothly
    weighted pleated skirts (`hips` + `thigh_{l,r}` + `shin_{l,r}` with hem wind
    sway and inner lining), tailored trim waist sashes, and 3D belt/boot relief.
  - Upgraded `Headgear` (template-fitted `head_metrics`, open-fronted cowl
    `Hood`, open-face cheek-guard `Helmet`, arched double-walled brim
    `PointedHat`), shoulder-wrapping pleated `Cloak` (`12x8` smooth-normal
    double-walled shell), and curved 3-lame `Pauldrons` in `actor.rs`.
  - Added `scripts/bake_gear_template.py` and `make bake-gear` to rescale
    standalone `1.0`-scale gear `.glb` assets into canonical unit-height
    anatomical slot fit boxes (`head`, `shoulders`, `chest`, `back`, `hands`,
    `legs`, `feet`) and export compact weighted `.ahmt` gear templates.
- **Data-driven campaign gear and custom `.ahmt` loading
  (`scripts/bake_gear_template.py`, `acrux-domain`, `acrux-terrain`,
  `acrux-client`, `acrux-sdk`)**:
  - Extended `scripts/bake_gear_template.py` and `make bake-gear` with `weapon`
    and `shield` slots, `--ref-height-m`, `--grip-ratio`, and
    `--preserve-textures` so any standalone `1.0`-scale `.glb` can be exported
    either as a socket-aligned, meter-scaled `.glb` (weapons, shields, rigid
    helms in `<campaign>/assets/models/`) or as a weighted `.ahmt` mesh (skinned
    armor/clothing).
  - Added `ModelAssetDef::ahmt_path` (`ModelVisualSource::Ahmt` between `Glb`
    and `Procedural`) and `BipedSpec::template_path` in `acrux-domain` so
    campaigns can load custom skinned humanoid bodies and equippable `.ahmt`
    armor directly from `<campaign>/assets/...` without recompiling Rust, and
    mapped `EquipSlot::Boots` to the `"boots"` visual slot in
    `Character::visible_equipment`.
  - Added `build_actor_rig_with_template`, `build_skinned_gear_mesh`, and
    `build_static_ahmt_mesh` in `acrux-terrain` so campaign `.ahmt` armor
    deforms to each wearer's `BipedSpec` and remaps its skinning weights onto
    the wearer's live skeleton.
  - Updated `acrux-client` (`ProceduralModelCache`, `BoundActorSkeleton`,
    `attach_actor_visual`, `attach_skinned_ahmt_gear`, and
    `sync_avatar_equipment_sockets`) to load campaign-relative `.ahmt` assets
    securely via `validate_campaign_relative_path`, bind equipped `.ahmt` armor
    onto the wearer's live 19-joint `SkinnedMesh` hierarchy, and despawn
    attachments cleanly on unequip.
  - Updated `acrux-sdk` with `MissingAhmtFile` / `InvalidAhmtFile` validation,
    schema form fields (`ahmt_path` and `template_path`), 3D `MeshLibrary`
    previews for `.ahmt` models, and session validation exemptions for skinned
    `.ahmt` gear on procedural actors.
- **Full 8-variant built-in humanoid body library and SDK `.ahmt` inspector
  (`crates/acrux-terrain/assets/humanoid_templates/`, `acrux-domain`,
  `acrux-terrain`, `acrux-sdk`, `data/test_campaign`)**:
  - Baked all 8 male and female body templates (`female_regular`, `female_thin`,
    `female_brute`, `female_short`, `male_regular`, `male_thin`, `male_brute`,
    `male_short`) into `crates/acrux-terrain/assets/humanoid_templates/*.ahmt`
    (~86 KB each, ~2,200 tris LOD0 / ~830 tris LOD1) and replaced
    `FemaleAverage` with all 8 variants on `HumanoidTemplate`,
    `load_builtin_template`, and the SDK's `HUMANOID_TEMPLATE` dropdown.
  - Updated `crates/acrux-sdk/src/gui/models_tab.rs` and `editor/preview.rs` so
    both `BipedSpec::template_path` and standalone `ModelAssetDef::ahmt_path`
    models render live 3D previews in the SDK Models inspector and area
    viewport.
  - Updated `data/test_campaign/data/models.ron` to showcase the new male and
    female body variants across party heroes and NPCs.
  - Added baked-in template creation and live procedural model switching on the
    SDK Models tab (`crates/acrux-domain/src/procedural.rs`,
    `crates/acrux-sdk/src/editor/model_templates.rs`, `editor/project.rs`,
    `editor/schema/world.rs`, `gui/models_tab.rs`, and `gui/records.rs`):
    clicking `Add` now creates a ready-to-preview baked-in humanoid model
    instead of a placeholder `.glb` path, `New from Template...` exposes all 8
    baked-in humanoid templates plus procedural presets, and the Model Inspector
    allows switching any existing model's baked-in humanoid template or
    procedural kind in place.

---

## Dialogue Runtime, Test Campaign, Validation, and SDK Editor (Phases 1-5)

### Phase 1: Dialogue Runtime and Client Choice Dispatch

- **Sim Dialogue Engine (`crates/acrux-sim/`)**: Added `ChoiceOutcome`,
  `start_dialogue`, `choose_dialogue_option`, and `DialogueSession` management
  supporting node/choice conditions, `ChoiceCheck` skill and attribute rolls,
  `DialogueAction` side effects (`StartQuest`, `GiveItem`, `TakeItem`,
  `GiveGold`, `TakeGold`, `SetFlag`, `OpenMerchant`, `OpenTraining`,
  `OpenSkillTraining`, `OpenInn`, `OpenTemple`), and NPC service transitions.
- **Client HUD (`crates/acrux-client/`)**: Wired `DialogueUi` with clickable and
  keyboard-selectable choices (`1`-`9`), skill-check DC/scope badges, and
  seamless transitions from dialogue actions into merchant, training, skill
  training, inn, and temple service screens.

### Phase 2: Test Campaign Dialogue Authoring and Integration Tests

- **Test Campaign (`data/test_campaign/`)**: Populated `data/dialogues.ron` and
  linked `data/npcs.ron` (`elder_maren`, `merchant_bram`, `trainer_valen`,
  `skill_master_lyra`, `innkeeper_rowan`, `priest_seraphina`, and quest NPCs)
  with reachable service and branching-check conversations.
- **Headless Verification**: Added integration tests verifying dialogue flows,
  skill checks, and service transitions against `data/test_campaign`.

### Phase 3: Headless Dialogue Graph Operations and Campaign Validation

- **Dialogue Operations (`crates/acrux-sdk/src/editor/dialogue_ops.rs`)**:
  Implemented `DialogueTemplateKind` (`SimpleGreeting`, `BranchingCheck`,
  `QuestGiver`), `new_dialogue_from_template`, node CRUD (`add_node`,
  `duplicate_node`, `delete_node_and_retarget`), `analyze_dialogue_graph`
  (reachability, depths, unreachable nodes, broken targets),
  `service_dialogue_status`, `create_or_repair_service_dialogue`,
  `remove_service_actions_for_npc`, and `repair_all_service_dialogues`.
- **Campaign Validation (`crates/acrux-sdk/src/validation_error.rs`,
  `validation_rules.rs`)**: Added `MissingDialogueRoot`, `BrokenDialogueTarget`,
  `UnreachableDialogueNode`, and `MissingNpcServiceAction` checks to
  `Validator`.

### Phase 4: Dedicated SDK Dialogue Editor (`Table::Dialogues`)

- **Three-Column Dialogue Editor (`crates/acrux-sdk/src/gui/dialogues_tab.rs`,
  `gui/mod.rs`)**: Replaced the generic record form for `Table::Dialogues` with
  a three-column editor featuring template creation (`New from Template...`),
  filtered tree list, node graph diagnostics (reachable/unreachable badges,
  broken target warnings, depth labels), target node pickers, condition/action
  editors, `DialoguesState::select_by_id`, and an interactive
  `ConversationPreview` simulator.

### Phase 5: SDK NPC Service-Dialogue Inspector and Validation Repair

- **NPCs Tab (`crates/acrux-sdk/src/gui/npcs_tab.rs`, `gui/mod.rs`)**: Added a
  `340.0` px Service Dialogue Inspector beside `Table::Npcs` displaying detected
  service roles (`Merchant`, `Trainer`, `Skill Trainer (N skills)`, `Innkeeper`,
  `Priest`), color-coded `ServiceDialogueStatus` indicators, one-click
  `"Auto-Create Service Dialogue"`, `"Add Missing Service Choices"`,
  `"Clean Up Disabled Service Choices"`, `"Open in Dialogue Editor"` navigation
  to `Table::Dialogues`, and an optional per-session
  `"Auto-create/sync dialogue when toggling service roles"` toggle.
- **Validation Tab (`crates/acrux-sdk/src/gui/validation_tab.rs`,
  `editor/validate.rs`)**: Added `is_missing_npc_service_action` tracking on
  `Finding` and a `"Repair Service Dialogues"` bulk action invoking
  `dialogue_ops::repair_all_service_dialogues` and refreshing validation.
- **Integration Test (`crates/acrux-sdk/tests/sdk_builder_tests.rs`)**: Added
  `test_repair_all_service_dialogues_fixes_merchant_and_trainer_findings`
  verifying the end-to-end validate, repair, save, and re-validate workflow.

## Character Identity, Portraits, Lore, and 3D Sheet Previews

Full character identity, 2D HUD portraits, external narrative lore, and live 3D
character sheet previews are implemented across `acrux-domain`,
`acrux-protocol`, `acrux-sim`, `acrux-sdk`, and `acrux-client`:

### Phase 1: Domain Character Schema, Lore Model, and Simulation Wiring

- **Identity & Lore (`crates/acrux-domain/src/character.rs`)**: Added `Sex`
  (`Male`, `Female`, `Other`) with `Sex::label`, `CharacterProfile` (`title`,
  `archetype`, `core_motivation`, `combat_style`), `LoreError`, and
  `CharacterLore` (`from_ron`, `load_from_file`), plus `sex: Sex` on
  `CharacterSheet`.
- **Party & Per-Character Purse (`crates/acrux-domain/src/party.rs`)**: Removed
  top-level `starting_gold` and `starting_gems` from `CharactersFile` and
  `PartyDefinition`. Added `sex`, `alignment`, `portrait_path`, `description`,
  `lore_file`, `lore` (`#[serde(skip)]`), `starting_gold`, and `starting_gems`
  to `PartyMemberDef`, and `sex`, `portrait_path`, `description`, and `lore` to
  runtime `Character`. `Party::spawn` sums per-character starting gold and gems
  into the shared party purse; `Party::attach_sheets` copies `sex` and
  `alignment`; `PartyDefinition::load_lore` resolves `lore_file` entries via
  `validate_campaign_relative_path`.
- **Creation, Recruiting, & Alignment Equip Fix**: Extended `create_character`
  (`crates/acrux-domain/src/point_buy.rs`), `BuildCommand::CreateCharacter`
  (`crates/acrux-protocol/src/build.rs`), and `acrux-sim/src/builds.rs`. Updated
  `acrux-sim/src/recruiting.rs` so recruits grant their
  `starting_gold`/`starting_gems` once on first recruitment (never on inn
  rejoin). Fixed hardcoded `Alignment::Neutral` / `Alignment::default()` in
  `acrux-sim/src/economy/items.rs` and `acrux-client/src/screens/view_items.rs`
  to enforce `sheet.alignment`. Wired `PartyDefinition::load_lore` into
  `ContentDatabase::load_campaign` (`crates/acrux-sdk/src/database.rs`).

### Phase 2: SDK Schema, Campaign Validation, and Fixture Updates

- **Schema & Document (`crates/acrux-sdk/src/editor/schema/world.rs`,
  `story.rs`, `document.rs`)**: Added `SEX`, `CHARACTER_PROFILE`,
  `CHARACTER_LORE`, and exposed `ALIGNMENT`; updated `MEMBER` with all new
  fields; removed `PARTY_SETTINGS` and switched `Table::Party` to
  `Layout::Wrapped("characters")` with `Some(RefKind::Character)`.
- **Validation (`crates/acrux-sdk/src/validation_session.rs`,
  `validation_error.rs`)**: Added `PORTRAIT_EXTENSIONS`,
  `InvalidCharacterPortrait`, and `InvalidCharacterLore`; extended
  `validate_party` to validate both `party.members` and `party.recruits`
  including portrait path/extension and lore RON parsing.
- **Fixtures**: Updated `crates/acrux-sdk/templates/characters.ron` and
  `data/test_campaign/data/characters.ron` with per-character currency, sex,
  alignment, descriptions, `data/test_campaign/data/lore/roland.ron`, and
  `data/test_campaign/assets/portraits/{roland,seraphine}.png`.

### Phase 3: SDK Character Inspector and Portrait Picker Window

- **Portrait Grid Picker (`crates/acrux-sdk/src/gui/portrait_picker.rs`)**:
  Implemented `scan_campaign_portraits`, `import_portrait_file`, and
  `PortraitPickerState` modal grid window with mtime-cached `image` thumbnails,
  search filter, refresh, external import into `assets/portraits/`, and clear.
- **Shared 3D Preview & Characters Tab
  (`crates/acrux-sdk/src/gui/model_preview.rs`, `models_tab.rs`,
  `characters_tab.rs`, `gui/mod.rs`)**: Extracted shared 3D preview
  loading/rendering into `model_preview.rs`; added three-column
  `characters_tab.rs` with HUD portrait preview + picker launch, 3D model orbit
  preview, and inline external Lore editor wired to `Table::Party`.

### Phase 4: Client HUD Portraits, Creation Wizard, and Sheet Bio Panel

- **HUD Portraits (`crates/acrux-client/src/hud/portraits.rs`)**: Added
  `PORTRAIT_HEIGHT_PX` and `ImageNode` loading with `portrait_color` fallback
  tint and translucent hotkey badge, keeping headless `Option<Res<AssetServer>>`
  compatibility.
- **Creation & Sheet Bio (`crates/acrux-client/src/screens/creation.rs`,
  `draw_build.rs`, `state.rs`, `view_items.rs`, `draw_inventory.rs`)**: Added
  `Sex` selector and `Description` input (`MAX_DESCRIPTION_CHARS = 140`) to
  character creation; added `CharacterSheetTab` (`Stats` / `Bio`), identity
  subtitle, `lore.profile` grid, and wrapped `lore.backstory` to the Character
  Sheet.

### Phase 5: Live 3D Game-Model Full Portrait on the Client Character Sheet

- **Portrait Studio (`crates/acrux-client/src/screens/portrait_studio.rs`,
  `egui_system.rs`, `draw_inventory.rs`, `state.rs`, `screens/mod.rs`)**: Added
  offscreen `RenderLayers::layer(31)` camera (`384x512` `Bgra8UnormSrgb` render
  target, active only while `Screen::Inventory` is open), lighting,
  equipment-synced 3D mannequin via `attach_actor_visual`, and layer
  propagation; upgraded `draw_inventory.rs` to a 3-column Character Sheet layout
  (`920x540`) with drag-to-rotate `ScreenAction::RotatePortrait` and headless
  fallback.

---

## NPC Combat Trigger and Peaceful Removal System

Implemented flag-triggered NPC-to-combat transformation, support-monster
flanking, boss no-flee enforcement, reload suppression, and SDK configuration:

- **Domain Model (`crates/acrux-domain/src/npc.rs`)**: Added
  `MAX_SUPPORT_MONSTERS`, `CombatEventType` (`Normal`, `Boss`, `Ambush`,
  `Scripted` with `allows_flee`), `NpcCombatSwitch` (`trigger_flag`,
  `monster_id`, `support_monsters`, `defeat_flag`, `combat_type`),
  `NpcDefinition::{combat_switch, suppress_flag}`, and
  `NpcDefinition::is_suppressed`.
- **Authoritative Simulation (`crates/acrux-sim/src/combat/npc_switch.rs`,
  `mod.rs`, `movement.rs`, `finish.rs`, `simulation.rs`)**: Added
  `Simulation::process_npc_combat_switches` (running after dialogue/script
  dispatch in `Simulation::step`), navmesh-projected `support_spawn_positions`,
  `Simulation::can_flee` and boss no-flee rejection in `cmd_flee`, victory-only
  `defeat_flag` assignment in `Simulation::finish` (advancing `CustomFlag`
  quests), and `Simulation::should_suppress_npc`.
- **Client Integration (`crates/acrux-client/src/party.rs`, `combat/hud.rs`)**:
  Added NPC spawn suppression in `spawn_party` on area entry/reload, yaw
  preservation and `ScreenTargets::npcs` cleanup in `apply_script_notices`, and
  `"Boss - No Flee"` action-bar feedback in `combat/hud.rs`.
- **SDK Schema, Validation & UI (`crates/acrux-sdk/`)**: Exposed
  `COMBAT_EVENT_TYPE`, `NPC_COMBAT_SWITCH`, `combat_switch`, and `suppress_flag`
  in `editor/schema/story.rs`; added `InvalidNpcCombatSwitch` and
  `UntriggeredNpcCombatSwitch` checks in `validation_rules.rs`; added
  `dialogue_sets_flag`, `default_combat_switch_for_npc`,
  `append_combat_trigger_branch`, and `repair_all_combat_triggers` in
  `editor/dialogue_ops.rs`; added the Combat Trigger & Removal inspector panel
  in `gui/npcs_tab.rs` and `"Repair Combat Triggers"` in
  `gui/validation_tab.rs`.
- **Test Campaign Showcase (`data/test_campaign/data/`)**: Added
  `wayfarer_ambusher` in `monsters.ron` and wired `wayfarer` in `npcs.ron` +
  `wayfarer_challenge` in `dialogues.ron` with both a `Boss` combat branch (with
  `goblin` support) and a peaceful `wayfarer_pacified` resolution.

## Combat Detection and Reinforcement Reference

- Added `docs/reference/combat_detection_and_reinforcements.md` documenting how
  exploration combat triggers (`ai_profile.perception` in `areas/*.ron`) differ
  from mid-combat reinforcement joining (`perception_radius_m` in
  `monsters.ron`, default `15.0` m flat XZ circle with no LOS/FOV/stealth
  check), how to configure or disable each in RON data, and why nearby goblins
  can be pulled into the `meadow_goblin` fight.

## Stout Humanoid Body Templates (`FemaleStout` and `MaleStout`)

- **Baked `.ahmt` Templates
  (`crates/acrux-terrain/assets/humanoid_templates/`)**: Baked
  `temp/humanoid_female_stout.glb` -> `female_stout.ahmt` (88.7 KB, 2,268 LOD0
  tris / 888 LOD1 tris) and `temp/humanoid_male_stout.glb` -> `male_stout.ahmt`
  (88.3 KB, 2,266 LOD0 tris / 864 LOD1 tris) via `make bake-humanoid`.
- **Domain & Terrain (`crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/humanoid_template.rs`)**: Added
  `HumanoidTemplate::FemaleStout` and `HumanoidTemplate::MaleStout` (expanding
  `HumanoidTemplate::BAKED_IN` to 10 variants and `HumanoidTemplate::ALL` to 11
  variants), embedded both `.ahmt` assets with lazy `OnceLock` caches in
  `load_builtin_template`, and extended built-in template rig tests.
- **SDK (`crates/acrux-sdk/src/editor/schema/procedural.rs`,
  `editor/model_templates.rs`, `gui/models_tab.rs`)**: Added `"FemaleStout"` and
  `"MaleStout"` to the `HUMANOID_TEMPLATE` schema dropdown (and automatically
  exposed them in `New from Template...` and the Model Inspector via
  `HumanoidTemplate::BAKED_IN`), and updated `model_templates` tests.
- **Test Campaign (`data/test_campaign/data/models.ron`)**: Updated
  `hero_warden` (used by Brannoc Vale) to `template: MaleStout`,
  `height_m: 1.50`, `build_bulk: 1.05`, and matching capsule collider
  (`radius: 0.38`, `height: 0.90`).

## Linter and Integration Test Maintenance

- **Unused Dependency Cleanup (`Cargo.toml`, `crates/acrux-domain/Cargo.toml`,
  `crates/acrux-terrain/Cargo.toml`)**: Removed the unused `ordered-float`
  dependency to clear the `cargo::unused_dependencies` warning.
- **Phase 1 Integration (`crates/acrux-client/tests/phase1_integration.rs`)**:
  Updated `test_client_loads_outdoor_meadow_and_switches_to_dungeon_crypt` to
  expect all 3 placed structures authored in `outdoor_meadow.ron` (the two ruin
  pillars and `monster_wyrm_3`).
- **Phase 2 Integration (`crates/acrux-client/tests/phase2_integration.rs`)**:
  Optimized `test_every_interactable_is_reachable_by_approach_then_interact` to
  reuse the headless app across non-combat interactions (closing dialogues with
  `DialogueCommand::End`) and exit the frame loop as soon as each interactable
  is reached, cutting runtime from ~96 s to ~22 s.

## Embedded Procedural Gear Templates and Hood Geometry

- **Multi-Pass Decimation and Socket-Local Gear Baking
  (`scripts/bake_humanoid_template.py`, `scripts/bake_gear_template.py`)**:
  Updated `duplicate_and_decimate` to iterate up to 4 collapse passes for dense
  raw scans, and added `--socket-local` and `--auto-upright` flags to
  `bake_gear_template.py` so standalone untextured `.glb` gear meshes bake into
  compact socket-local `.ahmt` templates (~14-38 KB each, 200 KB total across 9
  silhouettes).
- **Embedded Gear Templates
  (`crates/acrux-terrain/assets/gear_templates/*.ahmt`)**: Baked 9
  genre-agnostic neutral-clay templates (`straight_sword`, `great_sword`,
  `dagger`, `halberd`, `staff`, `short_bow`, `kite_shield`, `round_shield`,
  `open_helm`).
- **Domain, Terrain, Client, and SDK (`crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-client/src/procedural_models.rs`,
  `crates/acrux-sdk/src/validation.rs`)**: Added `GearTemplate`,
  `ProceduralGearSpec`, and `ProceduralModelSpec::Gear(...)` with embedded
  `OnceLock` template loading, optional campaign-relative `template_path`
  override validation and loading, parametric scaling, and PBR material slots.
- **Procedural Hood Geometry (`crates/acrux-terrain/src/procgen/actor.rs`)**:
  Reworked `HeadgearStyle::Hood` into a skull-hugging draped cowl with inward
  jaw tuck and fitted neck collar ring.
- **Test Campaign (`data/test_campaign/data/models.ron`,
  `data/test_campaign/data/items.ron`)**: Switched `hero_knight` to the
  procedural `MaleRegular` skinned template, removed redundant built-in helmets
  on `hero_knight` and `hero_warden` (which equip `steel_helm`), replaced
  placeholder box `.glb` entries (`iron_longsword`, `kite_shield`, `steel_helm`)
  with `ProceduralModelSpec::Gear(...)`, and added procedural gear models for
  `greatsword`, `halberd`, `short_bow`, `cursed_blade`, `iron_dagger`,
  `wooden_staff`, and `round_shield`.

## Skinned Procedural Gear, Head-Scale Fitting, and Equippable Clothing

- **Headgear and Skinned Armor Templates
  (`crates/acrux-terrain/assets/gear_templates/`)**: Re-baked `open_helm.ahmt`
  to true skull width (`~0.20 m` for a `1.80 m` human) and baked 6 additional
  templates from `/Users/bsmith/ai/armor/models/local/` (`closed_helm.ahmt`,
  `draped_hood.ahmt`, `pointed_hat.ahmt`, `crown_circlet.ahmt`, plus 19-bone
  GPU-skinned `mage_robe.ahmt` and `leather_jerkin.ahmt`). Added a `"robe"`
  full-length slot to `scripts/bake_gear_template.py`.
- **Skinned Procedural Gear & Wearer Head Scaling
  (`crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-domain/src/items/types.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-client/src/procedural_models.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`,
  `crates/acrux-sdk/src/editor/schema/procedural.rs`)**: Added
  `GearTemplate::{ClosedHelm, DrapedHood, PointedHat, CrownCirclet, MageRobe, LeatherJerkin}`
  with `GearTemplate::is_skinned()`, wired `attach_skinned_procedural_gear` to
  deform skinned gear onto each wearer's `BipedSpec` and bind to their live
  `SkinnedMesh`, scaled rigid `head`-socket gear proportionally to each wearer's
  height/head ratio (including stout head bone height nudge), and allowed `0`-AC
  cloth headwear (`ArmorClassification::Helmet` with `ac_bonus == 0`) without
  requiring `light_armor` proficiency.
- **Equippable Party Headgear and Clothing
  (`data/test_campaign/data/models.ron`, `items.ron`, `characters.ron`)**:
  Removed hardcoded `Headgear` and `TorsoGarment` attachments from the six hero
  actors and moved them to equippable items (`ranger_hood`, `rogue_hood`,
  `wizard_hat`, `mage_robe`, `cleric_robe`, `leather_jerkin`) so every hat,
  hood, helm, robe, and jerkin can be unequipped or swapped in the inventory
  screen.

## Runtime Skull-Bounds Headgear Fitting

- **Measured Head-Bone Skull Bounds
  (`crates/acrux-terrain/src/procgen/builder.rs`,
  `crates/acrux-terrain/src/procgen/actor.rs`,
  `crates/acrux-client/src/actor_animator.rs`,
  `crates/acrux-client/src/procedural_models.rs`)**: Added
  `head_bounds: Option<(Vec3, Vec3)>` to `GeneratedActorRig` and
  `BoundActorSkeleton`, computed in `"head"`-bone local space directly from
  head-weighted skinned vertices (via `inverse_bind_poses`) or the procedural
  head bone mesh.
- **Exact Bounding-Box Headgear Fitting
  (`crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`)**: Added
  `compute_head_gear_fit` and wired `socket_fit_transform` to scale and seat
  `OpenHelm`, `ClosedHelm`, `DrapedHood`, `PointedHat`, and `CrownCirclet`
  directly against each wearer's measured skull bounding box so helmets, hoods,
  and wizard hats enclose the skull cleanly across all 10 humanoid templates
  without skull clipping.

## Expanded 12-Slot Paper-Doll Equipment and Removable Cloaks

- **12-Slot Equipment System (`crates/acrux-domain/src/inventory.rs`,
  `crates/acrux-domain/src/items/types.rs`,
  `crates/acrux-domain/src/items/equipment_validation.rs`,
  `crates/acrux-domain/src/party.rs`,
  `crates/acrux-client/src/screens/view_items.rs`,
  `crates/acrux-sdk/src/editor/schema/content.rs`)**: Expanded `EquipSlot` from
  7 slots to 12 dedicated paper-doll slots (`Weapon`, `Shield`, `Helmet`,
  `Shoulders`, `Cloak`, `Armor`, `Gloves`, `Belt`, `Boots`, `Amulet`, `Ring1`,
  `Ring2`), added `ArmorClassification::{Shoulders, Cloak, Gloves}` (with 0-AC
  cloth headwear, cloaks, gloves, shoulders, and boots requiring no armor
  proficiency), and routed `AccessorySlot::{Cloak, Belt, Amulet, Ring}` directly
  to their dedicated slots so every slot appears with its own Remove button in
  the inventory screen.
- **Skinned Cloak & Boots Gear Templates
  (`crates/acrux-terrain/assets/gear_templates/traveling_cloak.ahmt`,
  `leather_boots.ahmt`, `crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-sdk/src/editor/schema/procedural.rs`)**: Baked
  `traveling_cloak.ahmt` (31 KB) and `leather_boots.ahmt` (40 KB) as 19-bone
  GPU-skinned templates and added
  `GearTemplate::{TravelingCloak, LeatherBoots}`.
- **Clean Hero Base Models & Removable Cloaks/Accessories
  (`data/test_campaign/data/models.ron`, `items.ron`, `characters.ron`)**:
  Cleared hardcoded `Cloak` and `Pauldrons` from all six hero
  `Actor.attachments` so unequipping gear reveals clean base bodies, and added
  equippable/removable cloaks (`knight_cloak`, `ranger_cloak`, `mage_cloak`,
  `rogue_cloak`), `leather_boots`, `leather_gloves`, `travelers_belt`,
  `warding_amulet`, and `silver_ring`.

## Cloak Shoulder Alignment, Leather Tunic Swap, and Per-Axis Helmet Fitting

- **Cloak, Tunic, and Leather Hood Baking (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/`)**: Fixed `"back"` cloak baking
  to pin the cloak collar directly to the neck/shoulder top (`z_neck - 0.015`,
  hugging the upper back instead of floating mid-back), added a `"tunic"`
  skinned slot spanning shoulders to mid-thigh, replaced `leather_jerkin.ahmt`
  with `leather_tunic.ahmt` (`tunic_leather_00026.glb`), re-baked
  `traveling_cloak.ahmt`, and baked `cloak_draped.ahmt` (`cloak_2_00021.glb`)
  and `leather_hood.ahmt` (`leather_hood_00030.glb`).
- **Per-Axis Helmet Fitting (`crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`)**: Updated
  `compute_head_gear_fit` to return per-axis `(Vec3, Vec3)` scale so `OpenHelm`
  and `ClosedHelm` fit each axis of `MaleStout`'s broader skull independently
  without uniform aspect blow-up on depth and height.
- **Test Campaign (`data/test_campaign/data/models.ron`, `items.ron`,
  `characters.ron`)**: Removed `leather_jerkin` in favor of `leather_tunic`,
  added `leather_hood`, and wired `knight_cloak`/`rogue_cloak` to `DrapedCloak`
  and `ranger_cloak`/`mage_cloak` to `TravelingCloak` for side-by-side testing.

## Solidify + Voxel-Fused Tunic and Open-Front Neck-Centered Cloaks

- **Tunic Yaw Alignment and Solidify + Voxel-Fuse
  (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/leather_tunic.ahmt`)**: Aligned
  `tunic_leather_00026.glb` (`--yaw-deg 28`) out of its three-quarter scan yaw,
  added `--conform-torso` (Solidify + Voxel Remesh to fuse its <2 mm
  double-walled hollow shell before collapse decimation, plus horizontal
  torso-slice alignment and BVH `--body-clearance` against
  `humanoid_female_regular.glb`), and restricted sleeveless `"tunic"` skinning
  weights to `["hips", "spine", "chest"]` so lowering arms from A-pose never
  pinches the armholes.
- **Open-Front Neck-Centered Cloaks (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/cloak_draped.ahmt`,
  `traveling_cloak.ahmt`)**: Centered `"back"` cloaks on the neck collar ring
  instead of offsetting 15 cm behind the spine, aligned `cloak_2_00021.glb` to
  `--yaw-deg -22`, and added `--open-front-cloak` to keep the 360-degree neck
  collar and throat clasp intact while carving a clean V-lapel front opening
  below the collarbone so arms, weapons, shields, and tunics remain
  unobstructed.

## Female Leather Outfit, Thigh-High Boots, Plate Pauldrons, and 13-Slot Paper Doll

- **Gear Template Baker Improvements (`scripts/bake_gear_template.py`)**:
  Applied `--yaw-deg` directly to vertex coordinates (preventing glTF
  `QUATERNION` rotation mode from ignoring Euler yaw rotations), added
  `"sleeved_tunic"` and `"thigh_boots"` slot presets, added `--conform-legs`
  (severing midline scan-bridge triangles on close-standing boots and aligning
  pelvis and left/right leg slices onto the reference humanoid before Solidify +
  Voxel Remesh), and ordered torso un-pitching and `--arm-lift-deg` sleeve
  rotation ahead of `solidify_and_voxel_fuse` with staggered `--body-clearance`
  values so layered pants, thigh-high boots, and tunic skirts never clip or
  Z-fight.
- **Four New Skinned Gear Templates
  (`crates/acrux-terrain/assets/gear_templates/`,
  `crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-sdk/src/editor/schema/procedural.rs`)**: Baked and embedded
  `female_leather_tunic.ahmt` (55.1 KB, 1,400/550 tris),
  `female_leather_pants.ahmt` (43.7 KB, 1,100/440 tris), `thigh_high_boots.ahmt`
  (43.7 KB, 1,100/440 tris), and `plate_pauldrons.ahmt` (40.0 KB, 1,000/400
  tris), re-baked `leather_tunic.ahmt` with exact `--yaw-deg 28` alignment, and
  added
  `GearTemplate::{FemaleLeatherTunic, FemaleLeatherPants, ThighHighBoots, PlatePauldrons}`
  (expanding `GearTemplate::ALL` to 23 built-in templates).
- **13-Slot Paper-Doll `Legs` Equipment Slot
  (`crates/acrux-domain/src/inventory.rs`,
  `crates/acrux-domain/src/items/types.rs`,
  `crates/acrux-domain/src/items/equipment_validation.rs`,
  `crates/acrux-domain/src/party.rs`,
  `crates/acrux-client/src/screens/view_items.rs`,
  `crates/acrux-sdk/src/editor/schema/content.rs`,
  `crates/acrux-sdk/src/validation_session.rs`)**: Added `EquipSlot::Legs` and
  `ArmorClassification::Legs` mapped to the `"legs"` visible equipment socket,
  added default biped extra socket mappings (`shoulders`, `hands`, `legs`,
  `boots`), and updated party socket validation to recognize skinned procedural
  `Gear` templates so characters can wear and remove tunic, pants, boots, and
  pauldrons independently.
- **Test Campaign Outfits (`data/test_campaign/data/models.ron`, `items.ron`,
  `characters.ron`)**: Added `female_leather_tunic`, `female_leather_pants`,
  `thigh_high_boots`, and `plate_pauldrons` models and items; equipped Wren with
  `female_leather_tunic` + `female_leather_pants` + `thigh_high_boots`, Ilvara
  with `thigh_high_boots`, Sir Roland and Brannoc with `plate_pauldrons`, and
  Corvin and Brannoc with `leather_tunic`.

## Leather Boots Re-Bake and Cross-Template Skinned Gear Retargeting

- **Mid-Calf `leather_boots.ahmt` and Standing-Pose Sleeve Weight Isolation
  (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/`)**: Raised the `"feet"` slot
  target height from `0.185` to `0.245` so mid-calf boots completely cover the
  base humanoid `ZONE_BOOTS_TRIM` ankle seam, re-baked `leather_boots.ahmt`
  (`40.3 KB`, `998`/`400` tris) from `temp/raw/leather_boots.glb` using
  `--conform-legs` (Solidify + Voxel Remesh + left/right leg alignment onto
  `humanoid_male_regular.glb`), increased `plate_pauldrons.ahmt` clearance over
  cloak collars, and isolated torso/skirt vertices from arm bone weights in
  `assign_gear_weights` so `female_leather_tunic.ahmt` sleeves lower cleanly in
  standing pose without pinching the waist.
- **Cross-Template Bind & Slice Retargeting
  (`crates/acrux-terrain/src/procgen/humanoid_template.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`)**: Updated
  `build_skinned_gear_mesh` (`retarget_and_clear_gear_positions`) to detect the
  gear template's baked reference skeleton, map horizontal leg and torso slice
  centers/extents and shoulder bind deltas onto the wearing humanoid template
  (`FemaleThin`, `MaleRegular`, `MaleThin`, `MaleStout`, etc.), and enforce
  barycentric point-triangle clearance against the wearer's relief-deformed body
  mesh. Added `test_skinned_boots_enclose_feet_across_all_humanoid_templates`
  verifying `LeatherBoots` and `ThighHighBoots` across all 10 built-in humanoid
  templates.

## Weapon Hand Orientation, Robe Sleeves, Gloves, and Waist Belts

- **Weapon Orientation and Unequip Sync (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`,
  `crates/acrux-client/src/party.rs`,
  `crates/acrux-client/src/stronghold.rs`)**: Added `--flip-vertical` to
  `scripts/bake_gear_template.py` and re-baked `straight_sword.ahmt`,
  `great_sword.ahmt`, and `dagger.ahmt` so their grips sit at `y = 0` with
  blades extending along `+Y` (hilt-down, tip-up). Added
  `compute_hand_gear_transform` and wired it into `socket_fit_transform` for
  `EquipmentSocket::HandR` and `EquipmentSocket::HandL` so rigid weapons extend
  forward out of the palm instead of up through the forearm and shoulder.
  Updated `spawn_avatar` to initialize `AvatarEquipment` from
  `Character::visible_equipment` so unequipped weapons never appear on initial
  spawn.
- **Wrist-Trimmed Robe Sleeves (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/mage_robe.ahmt`)**: Added
  `forearm_l`/`forearm_r` skinning and `--trim-sleeves-at-wrist` to
  `scripts/bake_gear_template.py` and re-baked `mage_robe.ahmt` (`53.9 KB`,
  `1,400`/`550` tris) so mage and cleric robe sleeves stop cleanly proximal to
  both wrists while leaving both hands uncovered across all 10 humanoid
  templates.
- **Skinned Leather Gloves and Waist Belts
  (`crates/acrux-domain/src/procedural.rs`, `crates/acrux-domain/src/party.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-sdk/src/editor/schema/procedural.rs`,
  `data/test_campaign/data/{models,items,characters}.ron`)**: Added
  `--conform-gloves` and `--conform-waist` to `scripts/bake_gear_template.py`,
  baked and embedded `leather_gloves.ahmt` (`41.8 KB`, `1,100`/`440` tris) and
  `leather_belt.ahmt` (`36.1 KB`, `900`/`360` tris, cleared over both bare
  waists and leather tunics), added `GearTemplate::{LeatherGloves, LeatherBelt}`
  (expanding `GearTemplate::ALL` to 25 built-in templates), mapped
  `EquipSlot::Belt => "waist"` in `Character::visible_equipment` and biped
  `default_sockets()`, wired `leather_gloves` and `travelers_belt` models and
  item `model_id`s in `data/test_campaign`, and added regression tests for
  weapon orientation, hilt-down blade geometry, robe sleeve clearance, and
  glove/belt visibility.

## Form-Fitting Second-Skin Armor, Body-Zone Culling, and Sharp Tailored Tunics

- **Body-Derived Second-Skin Garment Generator
  (`crates/acrux-terrain/src/procgen/humanoid_template.rs`,
  `crates/acrux-terrain/src/procgen/mod.rs`,
  `crates/acrux-client/src/procedural_models.rs`)**: Added
  `build_second_skin_gear_mesh` and `uses_second_skin_generator` for
  `GearTemplate::{FemaleLeatherPants, LeatherBoots, ThighHighBoots, LeatherGloves}`.
  Instead of inflating one voxel-fused scan across mismatched builds, tight
  garments derive directly from the wearing actor's own `HumanoidTemplate` mesh
  at runtime (2.5–4.6 mm outward offset along smooth normals, 1:1 shared bone
  weights, exact horizontal/forearm plane clipping for razor-straight cuffs and
  waistbands, grounded dark boot soles, crease AO, and closed inward rim bevels)
  so pants, boots, thigh-high boots, and gloves fit all 10 male/female builds
  like a second skin.
- **Runtime Body-Zone Culling and Relief Suppression
  (`crates/acrux-terrain/src/procgen/humanoid_template.rs`,
  `crates/acrux-client/src/actor_animator.rs`,
  `crates/acrux-client/src/procedural_models.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`)**: Slimmed the base humanoid
  `ZONE_BOOTS_TRIM` relief from `0.0085H` to `0.0014H`, added `BodyCoverageMask`
  and `build_masked_biped_body_mesh`, and wired `refresh_actor_body_coverage`
  into `sync_avatar_equipment_sockets` so equipping or removing chest armor,
  pants, boots, gloves, or belts immediately culls hidden bare-body triangles
  and suppresses base-body waist/ankle trim zones without respawning the
  skeleton.
- **Sharp Tailored Baker and Surface Weight Transfer
  (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/`)**: Added `--sharp-tailored`
  (tight `4.6 mm` bodice/sleeve cinch, ultra-fine `2.1 mm` watertight fuse, and
  `DATA_TRANSFER` exact nearest-surface bone weights from the reference body
  with skirt-arm isolation) and re-baked `female_leather_tunic.ahmt`
  (`2,400`/`900` tris), `leather_tunic.ahmt` (`2,000`/`800` tris), and
  `leather_belt.ahmt` (`1,180`/`420` tris), reducing runtime clearance in
  `retarget_and_clear_gear_positions` to `0.0024H`. Added
  `test_second_skin_gear_and_body_mask_cover_all_humanoid_templates` verifying
  all 4 second-skin templates and body masking across all 10 built-in humanoid
  templates.
- **Restored Uniform Helmet Fit Scaling
  (`crates/acrux-terrain/src/procgen/gear.rs`)**: Reverted the non-uniform
  `1.10x`/`1.12x` per-axis helmet squash in `compute_head_gear_fit` back to
  uniform scaling (`Vec3::splat(sx.max(sy).max(sz))` with `1.22x` width/depth
  and `1.14x` capped cranium height) so `OpenHelm` and `ClosedHelm` preserve
  their undistorted proportions and enclose skulls without clipping.
- **Restored Non-Voxel Mage/Cleric Robe Fit with Wrist-Length Bell Sleeves
  (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/mage_robe.ahmt`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`)**: Replaced destructive
  sleeve-face deletion and voxel remeshing on `mage_robe.ahmt` with smooth
  non-destructive sleeve retraction along the arm axis (`|x|` from `0.360` to
  `0.263`, torso untouched) and restored original `robe` bone weights
  (`upper_arm_l/r`, no `forearm` pinch) while limiting `MageRobe` body masking
  to `hide_torso` + `suppress_waist_relief`. Full-length bell sleeves now cover
  both arms down to the wrists while leaving both hands uncovered.
- **Proportionate Plate Pauldrons Across Regular and Stout Builds
  (`scripts/bake_gear_template.py`,
  `crates/acrux-terrain/assets/gear_templates/plate_pauldrons.ahmt`,
  `crates/acrux-terrain/src/procgen/humanoid_template.rs`)**: Reduced the
  `"shoulders"` slot target width from `sh.x * 3.15` to `sh.x * 2.50` and
  re-baked `plate_pauldrons.ahmt` (`47.8 KB`, `1,200`/`480` tris) using
  `--sharp-tailored` (`--scale-adjust 1.06`, `--body-clearance 0.0085`, thin
  watertight shell, exact surface bone weights) so pauldrons fit `MaleRegular`
  (Sir Roland) and `FemaleRegular` cleanly without oversized shoulder pads.
  Added joint-local girth scaling (`s_arm` clamped to `0.88..=1.38`) for
  non-torso/arm bones in `retarget_and_clear_gear_positions` so `MaleStout`
  (Brannoc) scales pauldron cups proportionally around broad dwarf deltoids.
- **Compact Stout Helmet Fit Without Distorting Regular Skulls
  (`crates/acrux-terrain/src/procgen/actor.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`)**: Tightened
  `compute_head_local_bounds` to filter cranium vertices at `head_w >= 0.65`
  (falling back to `>= 0.45`) and exclude the lower 25% neck/trapezius
  transition from X/Z measurement so thick stout necks no longer inflate skull
  bounds. Updated `compute_head_gear_fit` to keep 100% uniform scaling on
  standard skulls (`skull_ext.x <= skull_ext.z * 0.94`, preserving `MaleRegular`
  and `FemaleRegular` helmet geometry) while restraining Y/Z height on broad
  round stout skulls (`skull_ext.x > skull_ext.z * 0.94`) so `MaleStout` and
  `FemaleStout` helmets stay compact (`< 0.43 m` tall) with zero bobblehead
  inflation or skull clipping.
- **Out-of-Combat Back-Sheathed Weapons and Combat-Drawn Stance
  (`crates/acrux-domain/src/party.rs`, `crates/acrux-domain/src/procedural.rs`,
  `crates/acrux-terrain/src/procgen/gear.rs`,
  `crates/acrux-terrain/src/procgen/mod.rs`,
  `crates/acrux-client/src/gltf_avatar/systems.rs`,
  `crates/acrux-client/src/party.rs`,
  `crates/acrux-client/src/party/visuals.rs`,
  `crates/acrux-client/src/screens/portrait_studio.rs`)**: Added
  `Character::visible_equipment_with_stance` and the `"back_weapon"` socket
  (mapped onto the canonical `"back"` skeleton bone so cloaks on `"back"` and
  sheathed weapons coexist). Added `compute_back_weapon_transform` to mount
  swords, greatswords, daggers, polearms, staves, and recurved bows diagonally
  behind the upper back clear of cloaks and torsos. Wired
  `weapons_drawn = session.0.combat_active()` into `sync_equipment_models` (for
  both party avatars and armed area actors), `spawn_avatar`, and
  `sync_portrait_studio` so weapons sit on actors' backs out of combat and draw
  into `"hand_r"` during combat. Added regression tests covering stout helmet
  compactness, back-weapon placement, and stance-dependent equipment sockets.
- **Expanded Test Campaign Audio Fixtures (`crates/acrux-sdk/src/wav_builder.rs`,
  `data/test_campaign/data/audio.ron`, `data/test_campaign/assets/audio/*.wav`,
  `crates/acrux-sdk/tests/wav_builder_tests.rs`,
  `crates/acrux-sdk/tests/campaign_validation_tests.rs`)**: Added 18
  synthesized PCM16 mono `.wav` clips to `TEST_CLIPS` and `data/audio.ron`
  (32 clips total): `exploration_theme`, `combat_theme`, `defeat_music`,
  `victory_fanfare`, `defeat_sound`, `combat_hit`, `combat_miss`, `combat_heal`,
  `shield_block`, `arrow_hit`, `arrow_hit_metal`, `arrow_miss`, `spell_cast`,
  `spell_hit`, `spell_fizzle`, `door_open`, `chest_open`, and
  `secret_passage`. Added deterministic synthesis recipes (`Metallic`, `Whoosh`,
  `Impact`, `Creak`, `SecretPassage`, `HealChime`, `SpellCast`, `SpellHit`,
  `SpellFizzle`, `BattleMelody`, `Dirge`, `DefeatSting`, `Fanfare`) and
  regenerated `data/test_campaign/assets/audio/`.
- **Test Campaign NPC Diversity and Tailored Outfits
  (`data/test_campaign/data/models.ron`, `data/test_campaign/data/npcs.ron`,
  `data/test_campaign/data/monsters.ron`,
  `data/test_campaign/data/areas/outdoor_meadow.ron`,
  `data/test_campaign/data/areas/dungeon_crypt.ron`,
  `crates/acrux-sdk/tests/campaign_validation_tests.rs`)**: Replaced the shared
  `TorsoGarment` cylindrical skirt attachment on `npc_elder` and
  `npc_crypt_keeper` with `attachments: []` and added 5 distinct NPC actor
  models (`npc_smith`, `npc_innkeeper`, `npc_priest`, `npc_trainer`,
  `npc_wayfarer`) spanning varied humanoid templates (`FemaleShort`,
  `MaleBrute`, `FemaleStout`, `MaleThin`, `FemaleRegular`, `MaleShort`,
  `MaleRegular`), builds, heights, and skin tones. Added 17 tailored `.ahmt`
  gear models (`elder_tunic`, `elder_pants`, `elder_cloak`, `smith_tunic`,
  `smith_pauldrons`, `innkeeper_tunic`, `innkeeper_pants`, `priest_vestments`,
  `priest_cloak`, `priest_circlet`, `trainer_tunic`, `trainer_pants`,
  `wayfarer_tunic`, `wayfarer_cloak`, `crypt_hood`, `crypt_robe`, `crypt_cloak`)
  and assigned distinct models and layered `equipment` outfits to every NPC in
  `outdoor_meadow` and `dungeon_crypt` (87 total models in `models.ron`).

---

## Auto Journal and Automap with Persistent Fog of War

Implemented the Auto Journal (`J`) and Automap (`M`) with persistent 3-tier
fog-of-war across `acrux-domain`, `acrux-protocol`, `acrux-script`, `acrux-sim`,
`acrux-sdk`, and `acrux-client`:

- **Domain Models, Config, and Protocol (`crates/acrux-domain/src/journal.rs`,
  `crates/acrux-domain/src/automap.rs`, `crates/acrux-domain/src/config.rs`,
  `crates/acrux-domain/src/campaign.rs`, `crates/acrux-domain/src/dialogue.rs`,
  `crates/acrux-protocol/src/journal.rs`,
  `crates/acrux-protocol/src/automap.rs`, `crates/acrux-protocol/src/snapshot.rs`)**:
  - Added `JournalLog`, `JournalEntry`, `JournalCategory`, and
    `sanitize_journal_text` with deduplicated auto-recording, oldest
    auto-entry eviction at 500 entries, player-note CRUD, and `tracked_quest`.
  - Added `AutomapMemory`, `AreaExploration`, `MapPin`, `MapPinIcon`,
    `VisibilityTier`, `2.0 m` grid indexing (`16 x 16` cell chunks as
    `[u64; 4]`), and 2D Bresenham wall-occluded `reveal_disc`.
  - Added `AutomapConfig` (`fog_of_war_enabled`, `minimap_uses_fog_of_war`,
    `outdoor_reveal_radius_m`, `indoor_reveal_radius_m`) to `GameConfig`,
    `KeyMap::open_journal` (`J`), and `KeyMap::open_automap` (`M`).
  - Added `DialogueAction::{AddJournalEntry, RevealAreaMap}`,
    `JournalCommand`/`JournalEvent`, `AutomapCommand`/`AutomapEvent`, and
    `GameSnapshot` persistence.
- **Authoritative Simulation and Scripting (`crates/acrux-sim/src/journal.rs`,
  `crates/acrux-sim/src/automap.rs`, `crates/acrux-sim/src/simulation.rs`,
  `crates/acrux-sim/src/save_game.rs`, `crates/acrux-sim/src/scripting/apply.rs`,
  `crates/acrux-script/src/context.rs`)**:
  - Auto-records area discoveries, quest lifecycle updates (clearing
    `tracked_quest` on completion), and NPC first meetings with role summaries.
  - Reveals fog-of-war discs around living party members on spawn, area load,
    and movement (`>= 0.5 m` or floor change), honoring indoor dungeon wall
    occluder cells registered by `setup_area_session` in `party.rs`.
  - Added Rhai `ctx.add_journal_entry` and `ctx.reveal_map`.
- **Minimap Fog of War, Journal UI, and Full-Area Automap UI
  (`crates/acrux-client/src/hud/minimap_math.rs`,
  `crates/acrux-client/src/hud/minimap.rs`,
  `crates/acrux-client/src/screens/view_journal.rs`,
  `crates/acrux-client/src/screens/draw_journal.rs`,
  `crates/acrux-client/src/screens/automap_render.rs`,
  `crates/acrux-client/src/screens/draw_automap.rs`)**:
  - Upgraded the HUD minimap with 3-tier fog shading (`Unexplored`, `Explored`
    shroud, `ActiveVision`), marker filtering/dimming, player pin rendering,
    and click-to-toggle `Screen::Automap`.
  - Added the `820 x 520` px Journal screen (`Quests`, `Chronicle`, `Notes`
    tabs, search, quest tracking, `"Show on Map"` handoff, and editable player
    notes).
  - Added the `860 x 600` px interactive Automap screen with `512 x 512` area
    rasterization, visited-area switching, multi-floor dungeon switching,
    pan/zoom, layer toggles, tracked-quest markers, and right-click/inline pin
    editing.
- **SDK Schemas, Validation, and Test Campaign (`crates/acrux-sdk/src/`,
  `data/test_campaign/`)**:
  - Added `KEY_MAP`, `AUTOMAP_CONFIG`, and `DialogueAction` schemas and
    validation rules, and updated `data/test_campaign/` with bindings, quest
    journal descriptions across all quests, and Elder Maren's lore clue.
- **Follow-up Functional Gap Fixes**:
  - Propagated `AutomapConfig` during `SessionPlugin::build`, added NPC
    first-meeting recording on `DialogueEvent::Started`, and sanitized
    `set_area_metadata` updates.
  - Fixed first-frame alpha dimming on newly spawned explored minimap markers,
    passed campaign area display names to the Journal and Automap UIs, and
    cleared note drafts after saving a new player note.
  - Cached and deterministically rebuilt `DungeonWfc` floor/wall footprints for
    previously visited dungeons, tracked quantized active-viewer cells for
    Automap shroud invalidation, fixed non-current outdoor area bounds,
    restricted pin placement to explored cells, added pulsing tracked-quest
    rings, and added direct delete buttons in the Automap pin sidebar.
  - Fixed a startup `bevy_egui` primary-context camera race by disabling
    `auto_create_primary_context` in `ScreensPlugin` and explicitly attaching
    `PrimaryEguiContext` to `MainCamera` in `PreUpdate` before
    `EguiPreUpdateSet::InitContexts`, preventing the inactive offscreen
    `PortraitStudioCamera` from capturing `Screen::Title` and blocking
    exploration controls. Also guarded `handle_minimap_click` against active
    dialogue and `Screen::Title`.
  - Cleared party `velocities` and participating actor `speed_mps`/`route` when
    combat starts, when reinforcements join, during `advance_combat`, and when
    dialogue begins so standing characters do not keep running in place; updated
    `sync_avatars` and `sync_actors` to stand in `AnimationAction::CombatIdle`
    during combat and `AnimationAction::Idle` (or authored idle) out of combat.
