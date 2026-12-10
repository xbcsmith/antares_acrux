# Acrux Implementation Plan

## Overview

Acrux is a party-based, data-driven 3D computer role-playing game (CRPG) and
custom campaign platform built in Rust on Bevy `0.20`. As the next-generation
successor to Antares, Acrux evolves the classic Might and Magic party RPG
foundation with Neverwinter Nights and Baldur's Gate 3 design pillars:

- **Party-Based Control and Dual Cameras**: Control a custom lead character
  alongside up to 5 active companions (6 party members total), switching live
  between an **Isometric Tactical** camera and a **Third-Person** follow/orbit
  camera.
- **100% GLTF 2.0 (`.glb`) 3D Models**: All characters, companions, monsters,
  weapons, armor attachments, props, foliage models, buildings, and dungeon kit
  pieces use real rigged or static `.glb` assets with physically based rendering
  (PBR) materials and skeletal animations.
- **Improved Procedural Environments**: Deterministic noise-driven chunked 3D
  heightmap terrain with WGSL splatmap shaders for outdoor zones, Wave Function
  Collapse (WFC) `.glb` architectural kit assembly for dungeons, and
  non-destructive SDK authorial overrides (flattened pads, roads, placed
  structures).
- **3D Pathing and Ambient Wandering AI**: Voxelized 3D NavMesh generation and
  local crowd steering enabling companions to follow in formation and allowing
  monsters and NPCs to wander, patrol waypoints, follow day/night schedules, and
  react via sight/hearing perception.
- **Gridless Turn-Based Tactical Combat**: In-world turn-based combat measured
  in continuous meters/feet (`1.0 world unit = 1.0 meter`, user-toggleable `m`
  or `ft` display), featuring NavMesh movement budgets, Action / Bonus Action /
  Reaction economy, Opportunity Attacks, 3D raycast Line-of-Sight (LOS) and
  elevation rules, and 3D spell Area-of-Effect (AoE) decals.
- **Sandboxed Rhai Scripting**: Neverwinter Nights Aurora-style event hooks
  (`on_enter`, `on_exit`, `on_heartbeat`, `on_spawn`, `on_perception`,
  `on_dialogue`, `on_used`, `on_damaged`, `on_death`, `on_rest`) powered by
  `rhai`.
- **Classic CRPG Depth and SDK v2**: Feats and multiclass builds, visible
  skill-check dialogues with companion interjections, companion approval arcs
  and banter, Stronghold/Keep management, and a standalone visual Campaign
  Builder GUI (`acrux-sdk`).
- **Command/Event Simulation Core**: Authoritative `GameCommand` -> `acrux-sim`
  -> `GameEvent` separation established in Phase 0 for deterministic testing,
  save/load, scripting, and future online co-op (with network transport deferred
  out of the initial roadmap).

---

## Current State Analysis

### Existing Infrastructure

#### Acrux Repository (`/Users/bsmith/go/src/github.com/xbcsmith/acrux`)

- Greenfield repository containing `README.md` and agent workflow definitions.
- No Cargo workspace, Rust crates, or campaign data schemas exist yet, providing
  a clean slate to establish modular workspace boundaries from Phase 0.

#### Antares Reusable Inventory (`/Users/bsmith/go/src/github.com/xbcsmith/antares`)

Antares implements a 4-layer RPG engine (`domain`, `application`, `game`, `sdk`)
with comprehensive RON-driven RPG mechanics. Using a **copy/port and evolve**
strategy, Acrux ports and modernizes the spatial-agnostic systems below while
leaving grid/first-person and procedural-object code behind:

| Subsystem                                    | Antares Source Modules                                                                                                                                                   | Port Strategy for Acrux                                                                                                                                                                                                                              |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Attributes, Characters, Party, Roster**    | `src/domain/character.rs`, `src/domain/character_definition.rs`, `src/domain/party_manager.rs`                                                                           | Port `AttributePair`, `AttributePair16`, 7 primary `Stats`, 8 `Resistances`, `Character`, 6-slot `Party`, 18-slot `Roster`, and inn/map recruitment into `acrux-domain`. Remove `bevy::prelude::Component` derives from `Inventory` and `Equipment`. |
| **Classes, Races, Proficiencies, Leveling**  | `src/domain/classes.rs`, `src/domain/races.rs`, `src/domain/proficiency.rs`, `src/domain/progression.rs`, `src/domain/levels.rs`                                         | Port `ClassDatabase`, `RaceDatabase`, union-logic `ProficiencyDatabase`, `LevelDatabase` (`levels.ron`), and `Auto` vs `NpcTrainer` progression. Extend with `FeatDatabase` and multiclassing in Phase 6.                                            |
| **Skills and Party Skill Checks**            | `src/domain/skills.rs`, `src/domain/skill_resolver.rs`, `src/domain/skill_checks.rs`                                                                                     | Port `SkillDatabase`, `SkillScalingMode`, `SkillResolver`, and d20/threshold `PartySkillScope` (`ActiveLeader`, `BestInParty`, `AnyPartyMember`, `AllPartyMembers`).                                                                                 |
| **Items, Equipment, Economy, Services**      | `src/domain/items/`, `src/domain/inventory.rs`, `src/domain/transactions.rs`, `src/domain/world/npc_runtime.rs`                                                          | Port 64-slot `Inventory`, 7-slot `Equipment`, proficiency/alignment/cursed/2H validation, `MerchantStock`, `ServiceCatalog`, and buy/sell/transfer/service transactions.                                                                             |
| **Magic and Conditions**                     | `src/domain/magic/`, `src/domain/conditions.rs`                                                                                                                          | Port `Spell`, `SpellSchool`, SP/gem validation, saving throws, resistances, `ConditionDefinition`, DOT/HOT `ActiveCondition`s, and `ActiveSpells` buffs. Replace tile-based `cast_jump` with 3D NavMesh leap targeting.                              |
| **Combat Resolution Math**                   | `src/domain/combat/monster.rs`, `src/domain/combat/engine.rs`, `src/domain/combat/loot.rs`                                                                               | Port initiative, attack/damage dice math, monster resistances, special attacks, spell cooldowns, and `LootTable` drops; split into <500-line modules and add continuous 3D spatial rules in Phase 4.                                                 |
| **Quests, Dialogues, Reputation, Flags**     | `src/domain/quest.rs`, `src/domain/dialogue.rs`, `src/application/quests.rs`, `src/application/dialogue.rs`                                                              | Port `Quest`, `QuestStage`, `QuestEngine`, `DialogueTree`, `DialogueCondition`, `ReputationStore`, `GlobalFlags`, and `GameTime`/`TimeOfDay`. Replace integer tile `ReachLocation` with 3D trigger/radius checks.                                    |
| **Save/Load and Deterministic RNG**          | `src/application/save_game.rs`, `src/domain/path_security.rs`                                                                                                            | Port versioned RON `SaveGameManager`, path-traversal guards, and seeded `ChaCha8Rng` state persistence; upgrade timestamps to RFC-3339 and runtime IDs to UUIDv7.                                                                                    |
| **GLB Attachment, Sky, Grass Shader, Audio** | `src/game/systems/glb_model.rs`, `src/game/systems/sky.rs`, `src/game/systems/grass_instancing.rs`, `src/game/systems/audio.rs`                                          | Port child-node GLB transform pattern (`GlbModelNode`), outdoor day/night sky dome, GPU-instanced wind-swaying grass WGSL shader, and logical ID audio manifest playback; upgrade to Bevy `0.20` and skeletal animation graphs.                      |
| **`bevy_egui` Management Screens**           | `src/game/systems/inventory_ui.rs`, `merchant_inventory_ui.rs`, `container_inventory_ui.rs`, `spellbook_ui.rs`, `inn_ui.rs`, `temple_ui.rs`, `training_ui.rs`, `menu.rs` | Port multi-column `allocate_ui` layout helpers and management overlays to `bevy_egui 0.43`.                                                                                                                                                          |
| **SDK Core and Campaign Builder**            | `src/sdk/database.rs`, `validation.rs`, `campaign_packager.rs`, `sdk/campaign_builder/`                                                                                  | Port `ContentDatabase`, cross-reference `Validator`, `.tar.gz` + SHA-256 `CampaignPackager`, and 24 of 26 GUI editor tabs to `eframe 0.38`; replace 2D grid map and procedural mesh tabs.                                                            |

### Identified Issues and Antares Lessons Learned

Acrux enforces strict architectural guardrails to avoid repeating Antares's
technical debt:

1. **Eliminate Procedural Object Meshes ("Never Repeat" Rule 1)**:
   - _Antares Issue_: `src/domain/visual/` (`MeshDefinition` raw vertex/index
     arrays in RON), `procedural_meshes.rs`, `creature_meshes.rs`,
     `item_mesh_generation.rs`, `advanced_trees.rs`, and
     `primitive_generators.rs` produced low-fidelity programmer-art objects that
     could not be fixed visually and bloated RON files.
   - _Acrux Fix_: Do **not** port any procedural object or inline RON mesh code.
     Every 3D creature, character, item, prop, tree, rock, building, and kit
     piece MUST be a standard GLTF 2.0 (`.glb`) asset referenced via a
     lightweight `ModelAssetDef` RON manifest (asset path, scale/yaw
     normalization, socket bones, animation clip mappings).
2. **Eliminate Narrow Numeric ID Ceilings and Mixed IDs ("Never Repeat"
   Rule 2)**:
   - _Antares Issue_: `ItemId = u8` and `MonsterId = u8` capped campaigns at 255
     items and 255 monsters, while `QuestId` mixed `u16` in `domain` with
     `String` in `application::QuestLog`.
   - _Acrux Fix_: Use validated lowercase slug newtypes (`ContentId(String)`,
     e.g., `"iron_longsword"`, `"goblin_archer"`) for all authored RON database
     definitions, and `EntityUid(uuid::Uuid)` using **UUIDv7** for all runtime
     spawned instances, save records, and protocol references.
3. **Eliminate Monolithic God-Files and Engine Leakage ("Never Repeat"
   Rule 3)**:
   - _Antares Issue_: `src/application/mod.rs` grew to 7,339 lines,
     `src/domain/combat/engine.rs` to 3,978 lines, and `Inventory`/`Equipment`
     leaked `bevy::prelude::Component` into `domain`.
   - _Acrux Fix_: Target <500 lines per `.rs` module (hard review ceiling at 800
     lines). Keep `acrux-domain`, `acrux-protocol`, `acrux-script`, and
     `acrux-sim` 100% independent of `bevy_render`, `bevy_window`, and
     `bevy_egui`.
4. **Eliminate Single-Tile "Blobber" Coupling ("Never Repeat" Rule 4)**:
   - _Antares Issue_: `World` stored a single integer `party_position` and
     90-degree `party_facing`, tank controls, 1-tile-ahead door checks, and a
     center-third screen click heuristic.
   - _Acrux Fix_: Represent every party member, NPC, monster, and interactable
     as an individual 3D world entity (`Vec3` meters + `Quat` rotation) using
     `avian3d` raycast/collider queries and Bevy `0.20` mesh/ground picking.
5. **Avoid Abandoned Third-Party Terrain Crates ("Never Repeat" Rule 5)**:
   - _Ecosystem Issue_: Community crates `bevy_generative` (stalled at Bevy
     `0.16`) and `bevy_terrain` (stalled at Bevy `0.14`-`0.16`) are incompatible
     with modern Bevy `0.20`.
   - _Acrux Fix_: Build `acrux-terrain` directly on actively maintained
     primitives: `noiz 0.6` / `noise 0.9` for deterministic heightmaps, native
     Bevy `0.20` chunked `Mesh` + custom WGSL triplanar/splatmap shaders for
     outdoor terrain, and `bevy_procedural_tilemaps 0.5` for WFC `.glb` dungeon
     kit assembly.

---

## Architecture and Technology Stack

### Verified Latest Crate Stack (December 2026)

| Category                          | Crate                                                                 | Version                                                                    | Role in Acrux                                                                     |
| --------------------------------- | --------------------------------------------------------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **Game Engine**                   | `bevy`                                                                | `0.20.1`                                                                   | 3D PBR rendering, GLTF 2.0 scenes, skeletal `AnimationGraph`, ECS, picking, audio |
| **In-Game UI**                    | `bevy_egui`                                                           | `0.43.1`                                                                   | Multi-column RPG management screens (inventory, spellbook, merchant, stronghold)  |
| **Builder GUI**                   | `eframe` / `egui`                                                     | `0.38.0`                                                                   | Standalone desktop Campaign Builder application (`acrux-sdk`, `gui` feature)      |
| **Physics / Spatial**             | `avian3d`                                                             | `0.8.0`                                                                    | Terrain/GLB colliders, 3D raycasts and shapecasts for LOS, cover, and triggers    |
| **NavMesh Generation**            | `bevy_rerecast` / `avian_rerecast`                                    | `0.6.1` / `0.7.1`                                                          | Voxelized 3D polygon + detail NavMesh generation across slopes, stairs, and GLBs  |
| **Steering / Crowd AI**           | `bevy_landmass` / `landmass_rerecast`                                 | `0.13.0` / `0.4.0`                                                         | 3D pathfinding, desired velocity steering, local agent avoidance, formations      |
| **WFC Dungeons**                  | `bevy_procedural_tilemaps`                                            | `0.5.1`                                                                    | Wave Function Collapse / Model Synthesis assembling 3D `.glb` dungeon kits        |
| **Procedural Noise**              | `noiz` / `noise`                                                      | `0.6.0` / `0.9.0`                                                          | Deterministic seeded multi-octave terrain elevation, moisture, and biome masks    |
| **Scripting**                     | `rhai`                                                                | `1.27.0`                                                                   | Sandboxed embedded scripting VM with AST caching and operation gas limits         |
| **Data / Serialization**          | `serde` / `ron` / `serde_yaml`                                        | `1.0.229` / `0.12.3` / `0.9`                                               | `.ron` for all game/campaign data; `.yaml` for tool/service configuration         |
| **Determinism / IDs**             | `uuid` (`v7`) / `rand` / `rand_chacha` / `ordered-float`              | `1.29.3` / `0.10.4` / `0.10.0` / `5.5.1`                                   | UUIDv7 entity IDs, seeded `ChaCha8Rng` simulation, deterministic float ordering   |
| **CLI / Packaging / Diagnostics** | `clap` / `thiserror` / `tracing` / `sha2` / `tar` / `flate2` / `time` | `4.6.10` / `2.0.21` / `0.1.44` / `0.11.3` / `0.4.46` / `1.1.11` / `0.3.55` | CLI tooling, structured errors, RFC-3339 timestamps, `.tar.gz` SHA-256 archives   |
| **Builder Media / IO**            | `gltf` / `rfd` / `rodio` / `dirs`                                     | `1.4.1` / `0.18.0` / `0.23.0` / `7.0.0`                                    | Offline `.glb` socket/clip inspection, native file dialogs, audio preview         |

### Workspace Crate Graph

```mermaid
flowchart TD
    subgraph Authoring["Authoring and CLI"]
        CLI["acrux-cli (clap 4.6 CLI)"]
    end

    subgraph Runtime["Runtime Binaries"]
        Client["acrux-client (Bevy 0.20, Cameras, GLTF, Shaders, UI)"]
    end

    subgraph Core["Engine-Independent Simulation and SDK Crates"]
        Protocol["acrux-protocol (GameCommand, GameEvent, EntityUid)"]
        Sim["acrux-sim (Authoritative World, Combat, AI, Stronghold)"]
        Nav["acrux-nav (bevy_rerecast + bevy_landmass, Formations, AI)"]
        Terrain["acrux-terrain (Chunked Heightmaps + WFC Kits + Stamps)"]
        Script["acrux-script (Sandboxed Rhai 1.27 VM + Hooks)"]
        Domain["acrux-domain (RPG Rules, Stats, Items, Spells, Quests, Feats)"]
        SDK["acrux-sdk (ContentDatabase, RON Loader, Validator, Packager, Campaign Builder GUI)"]
    end

    CLI --> SDK
    Client --> Protocol
    Client --> Sim
    Client --> Nav
    Client --> Terrain
    Client --> SDK
    Sim --> Protocol
    Sim --> Domain
    Sim --> Script
    Nav --> Domain
    Terrain --> Domain
    SDK --> Domain
    SDK --> Script
    SDK -.->|gui feature| Terrain
```

### Procedural Environment and 3D Navigation Pipeline

```mermaid
flowchart LR
    AreaDef["areas/*.ron (Seed + Mode + Biome + Stamps)"] --> Mode{"Generator"}
    Mode -->|Outdoor| Heightmap["Chunked 3D Heightmap (noiz/noise + Skirted LOD + WGSL Splat Shader)"]
    Mode -->|Dungeon / Interior| WFC["WFC Solver (bevy_procedural_tilemaps 0.5)"]
    Heightmap --> Scatter["Poisson-Disc Scatter (.glb Trees/Rocks/Ruins + GPU Grass)"]
    WFC --> Kits["3D .glb Architectural Kit Pieces"]
    Scatter --> Author["Author Overrides (Flatten Pads, Spline Roads, Placed .glb Props, Triggers, Waypoints)"]
    Kits --> Author
    Author --> Colliders["avian3d 0.8 Static/Dynamic Colliders"]
    Colliders --> Rerecast["bevy_rerecast 0.6 Voxelized 3D NavMesh"]
    Rerecast --> Landmass["bevy_landmass 0.13 Crowd Steering + Wandering AI + Tactical Paths"]
```

### Core Spatial, Identity, and Simulation Conventions

- **World Spatial Scale**: `1.0 world unit = 1.0 meter` (`XZ` horizontal plane,
  `+Y` up). `DisplayUnit` setting converts UI readouts between `Meters` (e.g.,
  `9.0 m` move, `1.5 m` melee reach) and `Feet` (`30 ft` move, `5 ft` melee
  reach, using `1.5 m = 5 ft` tactical equivalence).
- **Identifiers**:
  - `ContentId`: Validated lowercase ASCII slug (`^[a-z0-9_]+$`) for all RON
    content definitions.
  - `EntityUid`: `uuid::Uuid::now_v7()` for all spawned actors, containers, item
    instances, combat sessions, and save identifiers.
- **Timestamps**: RFC-3339 UTC strings (`2026-12-06T18:09:41.000000Z`) across
  save files, package manifests, and audit logs.
- **Simulation Authority**: Client input and UI screens never mutate
  `acrux-domain` structs directly; they emit `GameCommand` values consumed by
  `acrux-sim::Simulation::step`, which validates rules, advances `ChaCha8Rng`,
  runs Rhai hooks, and returns `Vec<GameEvent>`.

---

## Implementation Phases

### Phase 0: Workspace Bootstrap, Protocol Boundary, and Antares Domain Port

#### 0.1 Foundation Work

- Create root `Cargo.toml` workspace (Rust `2024` edition, resolver `"3"`),
  `.markdownlint.json`, and workspace crates: `acrux-domain`, `acrux-protocol`,
  `acrux-sim`, `acrux-sdk`, `acrux-cli`, and stub crates `acrux-script`,
  `acrux-terrain`, `acrux-nav`, `acrux-client`.
- Configure workspace-wide clippy lints forbidding unguarded `unwrap_used`,
  `expect_used`, and `let_underscore_must_use` in library code.
- Define `ContentId`, `EntityUid` (UUIDv7), `WorldPos` (`[f32; 3]`),
  `DisplayUnit` (`Meters`, `Feet`), `GameTime`, and `DiceRoll` in
  `crates/acrux-domain/src/types.rs`.

#### 0.2 Add Foundation Functionality

- Port and refactor spatial-agnostic Antares domain modules into <500-line files
  under `crates/acrux-domain/src/`:
  - `stats.rs`, `character.rs`, `party.rs`, `roster.rs`
  - `classes.rs`, `races.rs`, `proficiency.rs`, `progression.rs`, `levels.rs`
  - `skills.rs`, `skill_resolver.rs`, `skill_checks.rs`
  - `items/`, `inventory.rs`, `transactions.rs`, `npc.rs`
  - `magic/`, `conditions.rs`, `quest.rs`, `dialogue.rs`, `resources.rs`
- Implement `crates/acrux-protocol/src/` (`command.rs`, `event.rs`,
  `snapshot.rs`) covering party management, inventory/equipment transactions,
  merchant/inn/temple/training actions, dialogue choices, rest, and save/load.
- Implement `crates/acrux-sim/src/` (`simulation.rs`, `save_game.rs`) with
  deterministic `ChaCha8Rng` and versioned RON save serialization.

#### 0.3 Integrate Foundation Work

- Port `ContentDatabase`, cross-reference `Validator`, and `.tar.gz` + SHA-256
  `CampaignPackager` into `crates/acrux-sdk/src/`.
- Create `data/test_campaign/` containing self-contained RON fixtures for all
  ported databases (`campaign.ron`, `config.ron`, `classes.ron`, `races.ron`,
  `proficiencies.ron`, `skills.ron`, `levels.ron`, `items.ron`, `spells.ron`,
  `conditions.ron`, `monsters.ron`, `npcs.ron`, `npc_stock_templates.ron`,
  `dialogues.ron`, `quests.ron`, `models.ron`, `areas/area_test.ron`).
- Wire `acrux-cli campaign validate` and `acrux-cli campaign package`.

#### 0.4 Testing Requirements

- Unit tests for `ContentId` validation, UUIDv7 serialization round-trips,
  `AttributePair` modifiers, proficiency union checks, `SkillResolver` scaling,
  party skill checks, item transactions, spell validation, quest state
  transitions, and `SaveGameManager` round-trips.
- Integration test loading `data/test_campaign` through `acrux-sdk` and stepping
  a deterministic sequence of `GameCommand`s in `acrux-sim`.

#### 0.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] Cargo workspace initialized with all crate manifests and lint gates
      (completed)
- [x] `acrux-domain` ported from Antares (condensed; omissions listed in
      `implementation.md`) with `ContentId`/`EntityUid` and zero Bevy
      dependencies (completed)
- [x] `acrux-protocol` and `acrux-sim` deterministic command/event loop and RON
      `SaveGameManager` (completed)
- [x] `acrux-sdk` `ContentDatabase`, `Validator`, `CampaignPackager`, and
      `acrux-cli` (completed)
- [x] Self-contained `data/test_campaign/` fixture suite (completed)
- [x] `docs/explanation/implementation.md` created and updated for Phase 0
      (completed)

#### 0.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0 with 0 errors.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0 with 0
  warnings.
- `cargo test --workspace` passes all domain, protocol, simulation, and SDK
  tests.
- `cargo run -p acrux-cli -- campaign validate data/test_campaign` exits 0 with
  0 errors.

---

### Phase 1: Procedural Environments and GLTF 2.0 Asset Pipeline

#### 1.1 Feature Work

- Implement `ModelDatabase` (`models.ron` in `acrux-domain` / `acrux-sdk`)
  mapping `ContentId` to `.glb` scene paths, uniform/axis scale, yaw offset,
  collider dimensions, bone socket names (`hand_r`, `hand_l`, `head`, `back`,
  `chest`), and named animation clips (`idle`, `walk`, `run`, `interact`,
  `combat_idle`, `attack_melee`, `attack_ranged`, `cast`, `hit`, `die`).
- Implement `crates/acrux-terrain/src/`:
  - `heightmap.rs`: Deterministic `noiz` / `noise` multi-octave elevation,
    moisture, and temperature fields sampled over chunk grids
    (`chunk_size_m = 32.0`, configurable vertex resolution, cached chunk meshes,
    skirted LODs, smooth normal calculation).
  - `stamps.rs`: Non-destructive authorial modifiers (`FlattenCircle`,
    `FlattenRect`, `RoadSpline`, `WaterLevel`) applied on top of procedural
    heights before mesh/collider generation.
  - `scatter.rs`: Deterministic Poisson-disc biome placement emitting `.glb`
    prop transforms (trees, boulders, ruins, shrubs) while respecting flattened
    pads and road splines.
  - `wfc_dungeon.rs`: `bevy_procedural_tilemaps 0.5` adapter assembling 3D
    `.glb` dungeon/interior kit pieces from socket adjacency rules and pinned
    rooms.

#### 1.2 Integrate Feature

- Build `acrux-client` Bevy `0.20` rendering plugins:
  - `TerrainRenderPlugin`: Streams active terrain chunks (`3x3` / `5x5` window),
    attaches `avian3d` trimesh/heightfield colliders, and renders a custom WGSL
    triplanar PBR splatmap shader (`terrain_splat.wgsl`) + ported GPU-instanced
    wind grass (`grass_instanced.wgsl`) + day/night sky (`sky.rs`).
  - `GltfAvatarPlugin`: Spawns `.glb` scenes using child normalization nodes,
    builds Bevy `0.20` `AnimationGraph`s, drives clip transitions, and parents
    equipped `.glb` weapons/shields/helmets to skeleton socket entities.

#### 1.3 Configuration Updates

- Add `AreaDefinition` (`data/areas/*.ron`) supporting `AreaGenerator::Outdoor`
  (seed, noise octaves, biome splat layers, scatter tables, stamps) and
  `AreaGenerator::DungeonWfc` (seed, kit registry, grid bounds, pinned rooms),
  plus placed static `.glb` structures, lights, triggers, and waypoints.
- Extend `acrux-sdk::Validator` to verify all referenced `.glb` paths and
  `ModelDatabase` IDs exist inside the campaign directory.

#### 1.4 Testing Requirements

- Unit tests verifying deterministic height/normal outputs for identical seeds,
  `FlattenCircle`/`RoadSpline` stamp elevation guarantees, Poisson-disc minimum
  spacing and exclusion zones, and `ModelDatabase` validation errors.

#### 1.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] `ModelDatabase` (`models.ron`) schema and SDK validator checks (completed)
- [x] Chunked procedural 3D heightmap generator with LODs, stamps, and `avian3d`
      colliders (completed)
- [x] WGSL PBR terrain splatmap shader, `.glb` biome scatterer, GPU grass, and
      day/night sky (completed)
- [x] `bevy_procedural_tilemaps` WFC `.glb` dungeon generator (completed)
- [x] `GltfAvatarPlugin` with skeletal `AnimationGraph` playback and bone-socket
      equipment attachments (completed)
- [x] `docs/explanation/implementation.md` updated for Phase 1 (completed)

#### 1.6 Success Criteria

- All four Rust quality gates pass across the workspace.
- Deterministic terrain chunk tests produce byte-identical heights and scatter
  placements across runs for the same `u64` seed.
- `acrux-client` loads both an outdoor heightmap test area and a WFC `.glb`
  dungeon test area from `data/test_campaign` with animated `.glb` characters.

---

### Phase 2: Dual Cameras (Isometric Tactical and Third-Person) and Party Avatars

#### 2.1 Feature Work

- Spawn all active party members (`1..=6` `Character`s) in `acrux-sim` and
  `acrux-client` with individual 3D transforms and an active `lead_member_uid`
  (`F1`-`F6`, `Tab`, or HUD portrait click switches the Lead Character).
- Implement `DualCameraPlugin` in `crates/acrux-client/src/camera/`:
  - **Third-Person Follow/Orbit Mode**: Smoothly tracks the Lead Character's eye
    pivot, mouse-look orbit yaw/pitch, `avian3d` spring-arm shapecast to prevent
    clipping into terrain or walls, and camera-relative `WASD` movement.
  - **Isometric Tactical Mode**: Free camera focus target (`WASD`/edge pan),
    scroll-wheel zoom (`6.0 m` to `35.0 m`), middle-mouse 360-degree yaw orbit,
    double-tap/hotkey snap to Lead Character, and wall/roof alpha cutaway for
    geometry occluding party avatars.
  - Smooth interpolated camera transition when toggling modes (`V` default key).

#### 2.2 Integrate Feature

- Implement Bevy `0.20` 3D picking and raycast interaction
  (`crates/acrux-client/src/input/`):
  - Hover outlines/cursors for NPCs, monsters, doors, containers, and ground
    items.
  - Left-click ground in Isometric mode emits `GameCommand::MovePartyTo`
    (resolved via NavMesh in Phase 3; direct ground-clamped steering in Phase
    2).
  - Interacting with an out-of-reach NPC/chest/door queues
    approach-then-interact automatically once within `interaction_radius_m`
    (`2.0 m` default).
- Port exploration HUD (party portrait strip, active leader highlight, gold/time
  bar, minimap, scrollable game log) and audio playback (`AudioPlugin`).

#### 2.3 Configuration Updates

- Update `CameraConfig` and `ControlsConfig` in `config.ron` with configurable
  parameters for both `Isometric` (pan speed, zoom bounds, pitch range, cutaway
  radius) and `ThirdPerson` (follow distance, shoulder offset, mouse
  sensitivity) plus `DisplayUnit` (`Meters` or `Feet`).

#### 2.4 Testing Requirements

- Unit tests for camera spring-arm clamp math, mode-transition interpolation,
  camera-relative movement vector projection, lead character switching, and
  interaction-range checks.

#### 2.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] Multi-avatar 3D party spawning and runtime Lead Character switching
      (completed)
- [x] Third-Person spring-arm orbit camera and `WASD` locomotion controller
      (completed)
- [x] Isometric Tactical pan/zoom/orbit camera with occlusion cutaway
      (completed)
- [x] 3D raycast picking for movement and approach-to-interact workflows
      (completed)
- [x] Exploration HUD, minimap, game log, and `AudioPlugin` ported to Bevy
      `0.20` (completed)
- [x] `docs/explanation/implementation.md` updated for Phase 2 (completed)

#### 2.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- Toggling between Third-Person and Isometric cameras preserves party state,
  updates movement/picking controls cleanly, and never clips through terrain.

---

### Phase 3: 3D NavMesh, Crowd Steering, Formations, and Wandering AI

#### 3.1 Feature Work

- Implement `crates/acrux-nav/src/`:
  - `navmesh.rs`: Integrates `bevy_rerecast 0.6` + `avian_rerecast 0.7` to
    generate tiled 3D NavMeshes from terrain chunks and `.glb` colliders
    (`agent_radius = 0.4 m`, `agent_height = 1.8 m`, `max_slope_deg = 42.0`,
    `walkable_climb = 0.45 m`), supporting targeted tile re-bakes when doors
    open/close.
  - `steering.rs`: Integrates `bevy_landmass 0.13` + `landmass_rerecast 0.4`
    (`Archipelago3d`) to compute collision-free agent velocities and drive
    `.glb` walk/run animation blend speeds.
  - `formation.rs`: Computes dynamic companion target slots (`Column2x3`,
    `Wedge`, `Box`, `Spread`) relative to Lead Character position and velocity,
    projected onto the nearest valid NavMesh point, with `PartyFollowMode`
    (`FollowAll`, `HoldSelected`, `SoloLeader`).
- Implement `AiBrain` and `AiProfile` (`crates/acrux-sim/src/ai/`):
  - `Idle`: Stand/fidget at spawn orientation.
  - `Wander { home_pos, radius_m, pause_seconds }`: Sample reachable NavMesh
    points via seeded `ChaCha8Rng`, walk there, pause, and repeat.
  - `Patrol { waypoint_ids, route_mode }`: Traverse Area `Waypoint`s (`Loop`,
    `PingPong`, `Once`).
  - `Schedule { entries }`: Shift anchor waypoints and ambient animations by
    `TimeOfDay` (`Dawn`, `Morning`, `Afternoon`, `Dusk`, `Evening`, `Night`).
  - `Perception { sight_range_m, sight_fov_deg, hearing_range_m }`: Uses
    `avian3d` LOS raycasts and `SkillResolver` Stealth vs Perception rolls to
    transition `Unaware -> Suspicious (Investigate) -> Hostile (Engage)`.

#### 3.2 Integrate Feature

- Connect `GameCommand::MovePartyTo` and approach-to-interact to `acrux-nav`
  paths.
- Add stuck-companion recovery (re-path after `2.0 s` blocked; short-range
  safe-point catch-up only outside combat if >`25.0 m` stranded).

#### 3.3 Configuration Updates

- Add `Waypoints`, `Triggers`, and `AiProfile` fields to `NpcPlacement` and
  `MonsterSpawn` in `areas/*.ron`.
- Add NavMesh connectivity validation to `acrux-sdk::Validator` (warns when
  patrol waypoints or quest objectives sit off-NavMesh).

#### 3.4 Testing Requirements

- Headless NavMesh pathing tests over sloped heightmaps, stairs, and locked vs
  unlocked doorways.
- Unit tests for formation slot generation, `Wander` radius bounds, `Patrol`
  index progression (`Loop`/`PingPong`), `TimeOfDay` schedule transitions, and
  sight-cone + LOS perception detection.

#### 3.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [ ] `bevy_rerecast` + `avian_rerecast` tiled 3D NavMesh generation and door
      re-baking (completed)
- [ ] `bevy_landmass` 3D steering and local crowd avoidance for all actors
      (completed)
- [ ] Companion formation controller (`Column2x3`, `Wedge`, `Box`, `Spread`) and
      group/ungroup toggles (completed)
- [ ] Monster and NPC `AiBrain` supporting `Wander`, `Patrol`, `Schedule`, and
      `Perception` (completed)
- [x] `docs/explanation/implementation.md` updated for Phase 3 (completed)

#### 3.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- Monsters and NPCs autonomously wander and patrol 3D outdoor hills and WFC
  dungeons without wall clipping, while 5 companions smoothly follow the Lead
  Character around obstacles.

---

### Phase 4: Gridless Turn-Based Tactical Combat (Meters/Feet)

#### 4.1 Feature Work

- Implement spatial tactical combat in `crates/acrux-domain/src/combat/` and
  `crates/acrux-sim/src/combat/`:
  - **Seamless In-World Transition**: Hostile perception, attack commands, or
    script triggers start a `CombatEncounter` directly at participants' current
    3D world positions (no teleportation to an abstract combat scene). Nearby
    roaming monsters that enter perception radius mid-fight dynamically roll
    initiative and join the encounter.
  - **Turn Resources**: Each participant receives per-round `movement_budget_m`
    (base `9.0 m / 30 ft` adjusted by race, `Speed`, conditions, and slope cost)
    plus `1 Action`, `1 Bonus Action`, and `1 Reaction`.
  - **Engagement and Opportunity Attacks**: Leaving a hostile combatant's
    `melee_reach_m` (`1.5 m / 5 ft` standard, `3.0 m / 10 ft` reach weapons)
    without executing `Disengage` triggers an immediate Opportunity Attack
    consuming the defender's `Reaction`.
  - **3D Elevation, LOS, and Cover**: `avian3d` raycasts validate
    melee/ranged/spell LOS, compute `HalfCover` (`+2 AC/Dex-equivalent save`)
    and `ThreeQuartersCover` (`+5`), and grant `+2` ranged attack bonus for
    `>= 2.5 m` elevation advantage.
  - **3D AoE Geometry**: Exact continuous spatial intersection tests for
    `Sphere { radius_m }`, `Cone { length_m, angle_deg }`,
    `Line { length_m, width_m }`, and `Cylinder { radius_m, height_m }`.

#### 4.2 Integrate Feature

- Build tactical combat visuals and HUD in `acrux-client`:
  - Curved NavMesh path preview ribbon color-coded by normal move vs `Dash`,
    displaying exact distance in `m` or `ft` and flagging Opportunity Attack
    warnings along the path.
  - Ground projection decals for threatened melee rings and spell AoE templates.
  - Initiative portrait ribbon, Action/Bonus/Reaction/Movement bar, floating
    overhead HP/condition plates, damage numbers, and combat log.
- Port and wire all `bevy_egui 0.43` management overlays (`Inventory`,
  `Merchant`, `Container`, `SpellBook`, `Inn`, `Temple`, `Training`, `Rest`,
  `Pause/Save/Load`).

#### 4.3 Configuration Updates

- Extend `MonsterDefinition` (`monsters.ron`), `Item` weapons (`items.ron`), and
  `Spell` (`spells.ron`) with `reach_m`, `range_m`, `action_cost`, and
  `aoe_shape` fields.

#### 4.4 Testing Requirements

- Unit tests for movement budget deduction, difficult-slope multipliers,
  Opportunity Attack triggers vs `Disengage`, elevation/cover raycast modifiers,
  3D AoE shape inclusion, and dynamic mid-combat reinforcement joining.
- State-transition tests verifying party HP, SP, inventory, conditions, and
  world positions persist accurately across
  `Exploration -> Combat -> Exploration`.

#### 4.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] In-world continuous 3D tactical combat engine (`acrux-domain` +
      `acrux-sim`) (completed)
- [x] Meter/foot movement budgets, Action/Bonus/Reaction economy, and
      Opportunity Attacks (completed)
- [x] 3D elevation advantage, raycast LOS/cover, and AoE shape resolvers
      (completed)
- [ ] Tactical path ribbon, AoE ground decals, initiative ribbon, and combat HUD
      (implemented and tested headlessly; not verified in a window)
- [ ] Ported `bevy_egui 0.43` inventory, spellbook, merchant, inn, temple,
      training, rest, and save/load screens (implemented and tested headlessly;
      not verified in a window)
- [x] `docs/explanation/implementation.md` updated for Phase 4 (completed)

#### 4.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- Full end-to-end gameplay loop (explore -> spot wandering monsters -> tactical
  3D combat -> loot/XP/level-up -> merchant/inn/save/load) runs without errors.

---

### Phase 5: Sandboxed Rhai Scripting Engine and NWN Event Hooks

#### 5.1 Feature Work

- Implement `crates/acrux-script/src/`:
  - Configure `rhai::Engine` (`1.27`) in strict sandbox mode: disable file, OS,
    and network packages; enforce `max_operations = 50_000`,
    `max_call_levels = 32`, `max_expr_depths = (64, 32)`,
    `max_string_size = 16_384`, and `max_array_size = 1_024`.
  - Pre-compile campaign `.rhai` files (`scripts/*.rhai`) into immutable
    `rhai::AST` handles cached in `ContentDatabase`.
  - Define NWN Aurora-style lifecycle hook points: `on_area_enter`,
    `on_area_exit`, `on_trigger_enter`, `on_trigger_exit`, `on_heartbeat`,
    `on_spawn`, `on_perception`, `on_dialogue_start`, `on_used`,
    `on_lock_tamper`, `on_damaged`, `on_death`, `on_combat_round_end`,
    `on_rest`.
  - Expose a deterministic `ScriptContext` API queued into `acrux-sim` mutations
    (`get_flag`, `set_flag`, `quest_stage`, `start_quest`, `advance_quest`,
    `roll_skill_check`, `has_item`, `give_item`, `take_item`, `give_gold`,
    `spawn_actor`, `despawn_actor`, `move_to_waypoint`, `bark`,
    `set_door_locked`, `apply_condition`, `modify_companion_approval`,
    `start_combat`, `transition_area`).

#### 5.2 Integrate Feature

- Wire hook dispatch into `acrux-sim` area transitions, trigger volume overlaps,
  `GameTime` heartbeats, combat events, container/door interactions, and
  `DialogueCondition::Script` / `DialogueAction::Script`.
- Add static AST compilation and entry-point signature checks to
  `acrux-sdk::Validator`.

#### 5.3 Configuration Updates

- Add optional `scripts: ScriptBindings` map onto `AreaDefinition`,
  `TriggerDefinition`, `NpcDefinition`, `MonsterDefinition`, `Item`, and
  `InteractableObject` RON schemas.

#### 5.4 Testing Requirements

- Unit tests verifying infinite-loop termination (`max_operations`), memory cap
  enforcement, deterministic `roll_skill_check` via `ChaCha8Rng`, all lifecycle
  hook invocations, and SDK validation failures on malformed `.rhai` syntax or
  missing hook functions.

#### 5.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] Sandboxed `acrux-script` Rhai VM with gas/memory limits and AST cache
      (completed)
- [x] Full NWN-style lifecycle event dispatch in `acrux-sim` (completed)
- [x] Typed `ScriptContext` host API bridged to deterministic simulation state
      (completed)
- [x] Dialogue condition/action script bindings and SDK `.rhai` validator
      (completed)
- [x] Sample scripted traps, lever puzzles, and ambushes in `data/test_campaign`
      (completed; ambush and area transitions covered by sim tests, not walked
      headlessly)
- [x] `docs/explanation/implementation.md` updated for Phase 5 (completed)

#### 5.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- Runaway `.rhai` scripts safely abort with a structured `ScriptError` without
  panicking or stalling the frame loop.

---

### Phase 6: Classic CRPG Depth (Character Builds, Skill-Check Dialogues, and Companion Arcs)

#### 6.1 Feature Work

- **Character Builds (`crates/acrux-domain/src/feats.rs`, `multiclass.rs`)**:
  - Implement `FeatDatabase` (`feats.ron`) supporting prerequisite checks
    (stats, level, class, skills, prior feats), passive stat/combat modifiers,
    active tactical maneuvers (`PowerAttack`, `Knockdown`, `Cleave`,
    `SneakAttack`, `DefensiveStance`), and spell metamagic.
  - Support point-buy attribute allocation at character creation and optional
    multiclassing (up to 3 classes per character) on level-up.
- **NWN/BG3 Dialogue Upgrades (`crates/acrux-sim/src/dialogue.rs`)**:
  - Visible `[Skill / Stat / Class / Race / Alignment]` tags with Difficulty
    Class (DC) preview, interactive d20 + bonus breakdown event emission, and
    mid-conversation **Speaker Switching** (allowing a companion in range to
    step forward for a check).
- **Companion Arcs (`crates/acrux-domain/src/companion.rs`)**:
  - `CompanionDefinition` (`companions.ron`) tracking `approval: i16`
    (`-100..=100`), disposition tiers (`Hostile`, `Cold`, `Neutral`, `Warm`,
    `Devoted`), companion-specific quest chains, exploration **Party Banter**
    dialogues triggered by areas/time/party composition, and camp/rest scenes.

#### 6.2 Integrate Feature

- Build Character Creation & Multiclass Level-Up wizard (`bevy_egui`), active
  ability hotbar HUD, Third-Person shot/reverse-shot dialogue camera framing,
  d20 skill-check roll overlay, and overhead banter speech bubbles.

#### 6.3 Configuration Updates

- Add `feats.ron`, `companions.ron`, and `banter.ron` to `ContentDatabase` and
  `acrux-sdk::Validator`.

#### 6.4 Testing Requirements

- Unit tests for feat prerequisite graphs, multiclass XP/HP/spell-slot
  aggregation, point-buy budget validation, speaker-switched dialogue skill
  checks, companion approval clamping/tier transitions, and banter cooldowns.

#### 6.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] `FeatDatabase`, active combat maneuvers, point-buy creation, and
      multiclassing (completed)
- [ ] Visible DC skill-check dialogue UI with d20 roll breakdown and speaker
      switching (implemented and tested headlessly; not verified in a window)
- [ ] Third-Person dialogue camera framing and exploration banter speech bubbles
      (implemented and tested headlessly; not verified in a window)
- [x] Companion approval system, disposition tiers, and personal quest hooks
      (completed)
- [x] `docs/explanation/implementation.md` updated for Phase 6 (completed)

#### 6.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- `acrux-sdk::Validator` validates all feat prerequisites, companion quest
  links, and banter dialogue references in `data/test_campaign`.

---

### Phase 7: Stronghold and Keep Management

#### 7.1 Feature Work

- Implement `crates/acrux-domain/src/stronghold.rs` and
  `crates/acrux-sim/src/stronghold.rs`:
  - Data-driven `StrongholdDefinition` (`stronghold.ron`) allowing campaigns to
    define an upgradeable keep, guildhall, or bastion linked to an in-world hub
    `Area`.
  - **Upgrades and Visual Slots**: Each `BuildingSlot` specifies gold/resource
    costs, `GameTime` construction days, prerequisite quests/flags, passive
    party or economy bonuses, and `.glb` stage models (`ruined.glb` ->
    `tier1.glb` -> `tier2.glb`) spawned onto flattened terrain pads in the hub
    Area.
  - **Staff and Benched Roster Assignments**: Assign idle `Roster` companions or
    recruited NPC specialists to advisor/staff roles (`Marshal`, `Steward`,
    `Spymaster`, `Arcanist`, `Chaplain`, `Merchant`), scaling stronghold stats
    (`Security`, `Prestige`, `Economy`, `Research`).
  - **Periodic `GameTime` Ticks and Events**: Weekly/daily treasury income,
    upkeep costs, item crafting/scroll research queues, dispatched companion
    missions, and triggered **Keep Siege Encounters** fought via Phase 4
    tactical combat directly inside the 3D keep area.

#### 7.2 Integrate Feature

- Build the multi-column `bevy_egui 0.43` Stronghold Management screen
  (Overview, Construction & Upgrades, Advisors & Roster, Missions & Events,
  Treasury Log) using explicit `allocate_ui` column geometry.
- Expose stronghold queries and triggers (`ctx.stronghold_tier`,
  `ctx.trigger_siege`) to `acrux-script`.

#### 7.3 Configuration Updates

- Add optional `stronghold.ron` to `CampaignConfig`, `ContentDatabase`, and
  `acrux-sdk::Validator`.

#### 7.4 Testing Requirements

- Unit tests for upgrade prerequisite/cost checks, construction timer completion
  across `GameTime` advances, advisor stat bonuses, upkeep/tax calculation, and
  save/load persistence of stronghold state.

#### 7.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] `StrongholdDefinition` schema and simulation state machine (completed)
- [ ] Dynamic `.glb` building-tier swapping in the 3D stronghold hub area
      (implemented and tested headlessly; not verified in a window)
- [x] Roster companion and specialist staff role assignments and mission queues
      (completed)
- [x] Periodic `GameTime` economy ticks and tactical Keep Siege encounter flow
      (completed)
- [ ] Multi-column `bevy_egui` Stronghold Management UI and Rhai bindings
      (implemented and tested headlessly; UI not verified in a window)
- [x] `docs/explanation/implementation.md` updated for Phase 7 (completed)

#### 7.6 Success Criteria

- All four Rust quality gates pass with zero warnings.
- Upgrading a keep structure deducts resources, completes after the configured
  `GameTime` duration, swaps its 3D `.glb` mesh in the hub area, and persists
  across save/load.

---

### Phase 8: SDK v2 and Visual Campaign Builder (`acrux-sdk`)

#### 8.1 Feature Work

- Keep the `acrux-sdk` library free of GUI dependencies for `acrux-client` and
  `acrux-cli`: gate `eframe`, `egui`, `rfd`, `rodio`, `dirs`, and
  `acrux-terrain` behind an optional `gui` Cargo feature, and set
  `required-features = ["gui"]` on the `acrux-sdk` binary target.
- Port Antares's standalone editor into `crates/acrux-sdk/` on `eframe 0.38` /
  `egui 0.38` (retaining proven tabs for Metadata, Config, Audio, Items, Spells,
  Conditions, Monsters, Classes, Levels, Races, Proficiencies, Skills, Quests,
  Dialogues, NPCs, Stock Templates, and Validation while removing all legacy
  procedural mesh editors).
- Build new and upgraded Acrux authoring tabs:
  - **3D Area, Terrain, and WFC Editor**: Interactive noise/biome sliders with
    live chunk preview, brush tools for `FlattenCircle`/`RoadSpline` stamps, WFC
    dungeon room pinning, `.glb` asset browser with drag-and-drop placement,
    **Waypoint/Patrol route drawing**, **Trigger volume drawing**, and a
    **NavMesh walkability preview overlay**.
  - **GLTF Model Inspector (`models.ron`)**: Loads `.glb` files via `gltf 1.4`,
    lists skeleton bones and embedded animation clips for one-click socket/clip
    mapping, and previews scale/yaw normalization.
  - **Rhai Script Editor and Visual Wizard**: Syntax-highlighted `.rhai` editor,
    live AST error gutter, and a **Template Script Wizard** that generates
    ready-to-use Rhai scripts for common NWN hooks (locked-door keys, trap skill
    checks, ambushes, merchant/quest triggers) from form dropdowns.
  - **Feats, Companions/Banter, and Stronghold Tabs**: Dedicated forms and
    cross-reference pickers for Phase 6 and Phase 7 schemas.

#### 8.2 Integrate Feature

- Add **"Playtest From Cursor"** button in `acrux-sdk` that launches
  `acrux-client` directly into the active Area and coordinates.
- Finalize `acrux-cli` subcommands for headless CI validation, template
  scaffolding (`acrux-cli campaign init`), and `.tar.gz` SHA-256 module
  packaging.

#### 8.3 Configuration Updates

- Add `.yaml` editor workspace configuration (`sdk_config.yaml`) supporting CLI
  flags and environment variable overrides per workspace standards.

#### 8.4 Testing Requirements

- Unit and integration tests for RON round-trip editing across all tabs, `.glb`
  bone/animation metadata extraction, template wizard Rhai AST compilation,
  undo/redo stacks, and `.tar.gz` package/install round-trips.

#### 8.5 Deliverables

> **Rule**: Update each deliverable checkbox below with `(completed)` as it is
> verified and completed.

- [x] Ported `acrux-sdk` (`eframe 0.38`) core database tabs with undo/redo
      (completed)
- [x] 3D Area editor with procedural terrain stamps, WFC pinning, `.glb`
      placement, waypoints, triggers, and NavMesh overlay (completed; rendering
      checked in a window, editing tested headlessly, not exercised by mouse)
- [x] `.glb` bone-socket and animation-clip inspector tab (completed)
- [x] Rhai Script Editor with live AST validation and point-and-click Script
      Wizard (completed)
- [x] Feats, Companions/Banter, Stronghold tabs, and "Playtest From Cursor"
      integration (completed; the button itself was not clicked in a window)
- [x] `docs/explanation/implementation.md` updated for Phase 8 (completed)

#### 8.6 Success Criteria

- All four Rust quality gates and `cargo audit --deny warnings` pass across the
  entire workspace.
- A brand-new campaign created, terrain-generated, scripted, validated, and
  packaged in `acrux-sdk` loads and plays cleanly in `acrux-client`.

---

### Deferred Extension: Online Co-op Transport

Because Phases 0 through 8 route every gameplay action through serializable
`acrux-protocol::GameCommand` and `GameEvent` messages processed by
deterministic `acrux-sim`, online co-op can be added later without refactoring
any game system:

- Add an optional `acrux-net` crate (QUIC transport) forwarding `GameCommand`s
  from 2-4 clients to a host-authoritative `acrux-sim` instance and broadcasting
  resulting `GameEvent`s.
- Verify connected peers share the exact `.tar.gz` campaign SHA-256 manifest
  produced by `CampaignPackager`.
- Add party character ownership assignment (`PlayerId -> Vec<EntityUid>`) and
  multiplayer dialogue eavesdropping/voting UI.
