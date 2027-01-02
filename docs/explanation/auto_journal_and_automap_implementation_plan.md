# Auto Journal and Automap Implementation Plan

## Overview

This plan adds two classic RPG exploration features—an **Auto Journal** and an
**Automap with Persistent Fog of War**—across `acrux-domain`, `acrux-protocol`,
`acrux-script`, `acrux-sim`, `acrux-sdk`, and `acrux-client`:

1. **Auto Journal (`J` key)**: Automatically records chronological entries for
   area discoveries, quest starts/stage advances/completions, first meetings
   with NPCs, and script- or dialogue-granted lore clues, alongside a structured
   Active/Completed **Quests** view (driven live by `QuestLog`), quest tracking,
   and editable player notes.
2. **Persistent Fog of War (`2.0 m` cell grid)**: Records per-area,
   per-floor-level exploration progress in compact bitset chunks (`[u64; 4]` per
   `16 x 16` cell chunk = `32 m x 32 m`), distinguishing **Unexplored**,
   **Explored (Shroud)**, and **Active Vision** tiers with 2D wall-occluded
   line-of-sight in `DungeonWfc` interiors.
3. **Minimap Fog-of-War Integration**: Upgrades the existing top-right HUD
   minimap to honor fog-of-war visibility, hide unseen monsters and ground items
   outside active vision, and open the full Automap when clicked.
4. **Full-Area Automap Screen (`M` key)**: Adds an interactive pan-and-zoom area
   map supporting visited-area switching, multi-floor dungeon level selection,
   layer toggles, tracked-quest objective markers, and persistent player-placed
   map pins (`MapPin`).
5. **Campaign Configuration, Scripting, and SDK Support**: Exposes journal and
   automap key bindings, campaign-level `AutomapConfig` reveal radii and
   toggles, `DialogueAction` and Rhai script hooks for granting lore entries or
   revealing map regions, and `acrux-sdk` schema/validation support.

Per `AGENTS.md` Rule 5, no backward-compatibility shims are required, while new
fields on `GameSnapshot`, `KeyMap`, and `CampaignConfig` use `#[serde(default)]`
so minimal RON files remain concise. All generated runtime IDs use UUIDv7
(`EntityUid`) and wall-clock timestamps use RFC-3339 (`utc_now_rfc3339()`).

## Current State Analysis

### Existing Infrastructure

| Subsystem                     | File(s) & Line References                                                                                                                                                      | Current Capabilities                                                                                                                                                                               |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Quest rules & saved progress  | `crates/acrux-domain/src/quest.rs` (lines 280–580), `crates/acrux-sim/src/quests.rs` (lines 1–277)                                                                             | `Quest`, `QuestStage` (`description` journal text), `QuestObjective`, `QuestLog`, and `QuestEngine` already track quest stages and emit `QuestNotice::{Started, Progressed, Advanced, Completed}`. |
| Event & game log formatting   | `crates/acrux-client/src/event_log.rs` (lines 1–170), `crates/acrux-client/src/hud/log_panel.rs`                                                                               | Translates `GameEvent` and `QuestNotice` into transient HUD chat/log lines; does not persist structured journal history.                                                                           |
| Area memory & save snapshots  | `crates/acrux-sim/src/area_memory.rs` (lines 1–160), `crates/acrux-sim/src/save_game.rs` (lines 225–330), `crates/acrux-protocol/src/snapshot.rs` (lines 67–132)               | `GameSnapshot` (`SAVE_VERSION = 1`) persists `quest_log`, `flags`, `reputation`, `defeated`, `doors`, `bodies`, and `key_map` atomically in RON.                                                   |
| Key bindings & screen routing | `crates/acrux-domain/src/config.rs` (lines 287–620), `crates/acrux-client/src/screens/routing.rs` (lines 74–330), `crates/acrux-client/src/screens/systems.rs` (lines 150–210) | `KeyMap` and `KeyAction::ALL` support campaign defaults and per-save remapping; `ScreenStack`, `Hotkey`, and `egui_system.rs` manage modal `egui` windows with combat gating.                      |
| HUD minimap & rasterizer      | `crates/acrux-client/src/hud/minimap.rs` (lines 1–507), `crates/acrux-client/src/hud/minimap_math.rs` (lines 1–250)                                                            | Renders a `180 x 180` px north-up `96 x 96` texel `Image` covering a `30 m` radius around the lead character for both `Outdoor` (`TerrainSampler`) and `DungeonWfc` (`WfcPieceEntity`) areas.      |
| Dialogue & scripting hooks    | `crates/acrux-domain/src/dialogue.rs` (lines 235–340), `crates/acrux-script/src/context.rs`, `crates/acrux-sim/src/scripting/apply.rs`                                         | `DialogueAction` and Rhai `ScriptContext` mutate flags, quests, items, and reputation cleanly through `Simulation`.                                                                                |
| Campaign SDK schema           | `crates/acrux-sdk/src/editor/schema/world.rs` (lines 245–310), `crates/acrux-sdk/src/validation.rs`                                                                            | Declarative `KEY_MAP`, `CONTROLS`, and dialogue schemas drive the Campaign Builder editor and campaign validator.                                                                                  |

### Identified Issues

1. **No Journal UI or persistent chronicle**: Players cannot view active or
   completed quests, stage descriptions, objective counts, discovered areas,
   NPCs met, lore entries, or personal notes outside the ephemeral HUD log.
2. **No persistent map discovery or Fog of War**: `hud/minimap.rs` always
   rasterizes full terrain, dungeon rooms, monsters, and containers within
   `30 m` regardless of walls or whether the party has ever visited the room.
3. **No expandable Automap screen or map pins**: Players cannot inspect an
   entire explored area, switch dungeon floors, review previously visited areas,
   locate quest objectives on a map, or annotate points of interest.
4. **No key bindings or campaign settings for journal/map**: `KeyMap` lacks
   `open_journal` (`J`) and `open_automap` (`M`), and `CampaignConfig` lacks
   fog-of-war enablement and reveal-radius settings.
5. **No authoring hooks for lore or map reveals**: Dialogues and Rhai scripts
   cannot add non-quest journal entries or reveal fog-of-war regions (for
   example, when buying a regional map or reading an inscription).

## Implementation Phases

### Phase 1: Domain Models, Configuration, and Save-Game Protocol

**Deliverable Tracking Rule**: As each deliverable in Section 1.5 is finished
and verified, update its checkbox from `- [ ]` to `- [x]` and append
`(completed)`.

#### 1.1 Foundation Work

Create pure, Bevy-free domain modules in `acrux-domain` and wire key bindings
and campaign settings:

- Create `crates/acrux-domain/src/journal.rs` and export it from
  `crates/acrux-domain/src/lib.rs`:
  - Define constants: `JOURNAL_TITLE_MAX_CHARS: usize = 80`,
    `JOURNAL_BODY_MAX_CHARS: usize = 2_000`, `JOURNAL_MAX_ENTRIES: usize = 500`.
  - Define
    `pub enum JournalCategory { Quest, Exploration, People, Lore, PlayerNote }`
    with `label(self) -> &'static str`.
  - Define `pub struct JournalEntry` with fields:
    - `pub id: EntityUid` (UUIDv7)
    - `pub category: JournalCategory`
    - `pub title: String`
    - `pub body: String`
    - `pub area_id: Option<ContentId>`
    - `pub quest_id: Option<ContentId>`
    - `pub recorded_at: GameTime`
    - `pub created_utc: String` (RFC-3339 via `utc_now_rfc3339()`)
    - `#[serde(default)] pub dedup_key: Option<String>`
  - Define `pub struct JournalLog` with `pub entries: Vec<JournalEntry>` and
    `#[serde(default)] pub tracked_quest: Option<ContentId>`.
  - Define `thiserror` `JournalError` (`EmptyTitle`, `EntryNotFound(EntityUid)`,
    `NotEditable(EntityUid)`, `CapacityExceeded(usize)`).
  - Implement sanitization helper (`sanitize_journal_text`: strips ASCII control
    characters other than `\n`, trims outer whitespace, truncates to max char
    limit), `record_auto` (idempotent when `dedup_key` already exists, oldest
    auto-entry eviction only if `JOURNAL_MAX_ENTRIES` is exceeded),
    `add_player_note`, `edit_player_note`, `delete_player_note`, and
    `set_tracked_quest`.
- Create `crates/acrux-domain/src/automap.rs` and export it from
  `crates/acrux-domain/src/lib.rs`:
  - Define constants:
    - `AUTOMAP_CELL_SIZE_M: f32 = 2.0`
    - `AUTOMAP_CHUNK_CELLS: i32 = 16` (`32.0 m` per chunk edge)
    - `MAP_PIN_LABEL_MAX_CHARS: usize = 64`
    - `MAP_PIN_NOTE_MAX_CHARS: usize = 256`
    - `MAP_MAX_PINS_PER_AREA: usize = 64`
  - Define `pub enum VisibilityTier { Unexplored, Explored, ActiveVision }`.
  - Define
    `pub enum MapPinIcon { Note, Danger, Treasure, Quest, Shop, Entrance }` with
    `label(self) -> &'static str`.
  - Define `pub struct MapPin` with `id: EntityUid` (UUIDv7),
    `area_id: ContentId`, `floor_level: i32`, `position: [f32; 2]`,
    `label: String`, `note: String`, `icon: MapPinIcon`, `created_utc: String`
    (RFC-3339).
  - Define `pub struct AreaExploration` holding:
    - `pub chunks: BTreeMap<i32, BTreeMap<(i32, i32), [u64; 4]>>` (keyed by
      `floor_level`, then chunk `(cx, cz)`, storing `16 x 16 = 256` bits).
    - `pub revealed_bounds: Option<[f32; 4]>` (`[min_x, min_z, max_x, max_z]`).
  - Define `pub struct AutomapMemory` holding
    `pub areas: BTreeMap<ContentId, AreaExploration>` and
    `pub pins: Vec<MapPin>`, plus `thiserror` `AutomapError` (`EmptyLabel`,
    `PinNotFound(EntityUid)`, `PinLimitReached(ContentId)`).
  - Implement coordinate helpers `world_to_cell(x: f32, z: f32) -> (i32, i32)`,
    `cell_to_chunk_bit(gx: i32, gz: i32) -> ((i32, i32), usize, u64)`,
    `is_explored(&self, area: &ContentId, floor: i32, x: f32, z: f32) -> bool`,
    `reveal_disc` (taking `&mut self`, `area: &ContentId`, `floor: i32`,
    `cx: f32`, `cz: f32`, `radius_m: f32`, and
    `blocked: impl Fn(i32, i32) -> bool`, returning `usize`, with 2D grid
    Bresenham/DDA ray occlusion from center cell to each candidate cell within
    `radius_m` so solid walls block sight into unseen rooms), and sanitized
    `add_pin`, `edit_pin`, `remove_pin`, `pins_in_area`.

#### 1.2 Add Foundation Functionality

Extend configuration, key bindings, and protocol contracts:

- In `crates/acrux-domain/src/config.rs`:
  - Add `pub struct AutomapConfig` (`#[serde(default)]`) with:
    - `pub fog_of_war_enabled: bool` (default `true`)
    - `pub minimap_uses_fog_of_war: bool` (default `true`)
    - `pub outdoor_reveal_radius_m: f32` (default `24.0`, validated `> 0.0`)
    - `pub indoor_reveal_radius_m: f32` (default `14.0`, validated `> 0.0`)
  - Embed `#[serde(default)] pub automap: AutomapConfig` on `CampaignConfig` (in
    `crates/acrux-domain/src/config.rs` alongside `camera`, `controls`,
    `audio`).
  - Add `pub open_journal: InputKey` (default `InputKey::J`) and
    `pub open_automap: InputKey` (default `InputKey::M`) to `KeyMap` (lines
    287–390).
  - Add `KeyAction::OpenJournal` (`"Journal"`, group `"Screens"`) and
    `KeyAction::OpenAutomap` (`"Automap"`, group `"Screens"`) to `KeyAction` and
    update `KeyAction::ALL`, `KeyMap::key`, and `KeyMap::key_mut`.
- Create `crates/acrux-protocol/src/journal.rs` and
  `crates/acrux-protocol/src/automap.rs`, re-exported from
  `crates/acrux-protocol/src/lib.rs`:
  - `JournalCommand`: `AddNote { title, body, area_id }`,
    `EditNote { id, title, body }`, `DeleteNote { id }`,
    `TrackQuest { quest_id: Option<ContentId> }`.
  - `JournalEvent`: `EntryRecorded { entry }`, `NoteUpdated { entry }`,
    `NoteDeleted { id }`, `TrackedQuestChanged { quest_id }`.
  - `AutomapCommand`:
    `AddPin { area_id, floor_level, position, label, note, icon }`,
    `EditPin { id, label, note, icon }`, `RemovePin { id }`,
    `RevealRegion { area_id, floor_level, center, radius_m }`.
  - `AutomapEvent`: `CellsRevealed { area_id, floor_level, count }`,
    `PinAdded { pin }`, `PinUpdated { pin }`, `PinRemoved { id }`.
- In `crates/acrux-protocol/src/command.rs` and `event.rs`:
  - Add `GameCommand::Journal(JournalCommand)`,
    `GameCommand::Automap(AutomapCommand)`, `GameEvent::Journal(JournalEvent)`,
    and `GameEvent::Automap(AutomapEvent)`.

#### 1.3 Integrate Foundation Work

- In `crates/acrux-protocol/src/snapshot.rs` (lines 67–132):
  - Add `#[serde(default)] pub journal: acrux_domain::journal::JournalLog` and
    `#[serde(default)] pub automap: acrux_domain::automap::AutomapMemory` to
    `GameSnapshot`.
- Verify `KeyMap::default()` has zero default-key collisions (`J` and `M` are
  currently unbound in `crates/acrux-domain/src/config.rs`, lines 347–390).

#### 1.4 Testing Requirements

Add concise table-driven unit tests inside existing `mod tests` blocks:

- `crates/acrux-domain/src/journal.rs`:
  - `test_journal_record_auto_deduplicates_and_sanitizes`
  - `test_journal_player_notes_add_edit_delete_and_reject_auto_edits`
- `crates/acrux-domain/src/automap.rs`:
  - `test_automap_cell_chunk_indexing_handles_negative_and_positive_coords`
  - `test_automap_reveal_disc_respects_wall_occlusion_and_floor_isolation`
  - `test_automap_pins_crud_validation_and_ron_roundtrip`
- `crates/acrux-domain/src/config.rs`:
  - Extend existing `KeyMap` and `CampaignConfig` table tests to verify
    `OpenJournal` (`J`), `OpenAutomap` (`M`), and `AutomapConfig` validation.

#### 1.5 Deliverables

- [x] `crates/acrux-domain/src/journal.rs` implemented and exported (completed)
- [x] `crates/acrux-domain/src/automap.rs` implemented and exported (completed)
- [x] `AutomapConfig`, `KeyMap::open_journal`, and `KeyMap::open_automap` added
      in `crates/acrux-domain/src/config.rs` (completed)
- [x] `crates/acrux-protocol/src/journal.rs`, `automap.rs`, `command.rs`,
      `event.rs`, and `snapshot.rs` updated (completed)
- [x] Phase 1 unit tests passing with zero warnings (completed)

#### 1.6 Success Criteria

- `cargo check --all-targets --all-features` and
  `cargo clippy --all-targets --all-features -- -D warnings` pass.
- `cargo test -p acrux-domain --lib` and `cargo test -p acrux-protocol --lib`
  pass.
- `GameSnapshot` RON round-trips `JournalLog` and `AutomapMemory` cleanly.

---

### Phase 2: Authoritative Simulation Auto-Recording, Fog-of-War Tracking, and Script/Dialogue Hooks

**Deliverable Tracking Rule**: As each deliverable in Section 2.5 is finished
and verified, update its checkbox from `- [ ]` to `- [x]` and append
`(completed)`.

#### 2.1 Feature Work

Add simulation-owned auto-journal and fog-of-war subsystems in `acrux-sim`:

- Create `crates/acrux-sim/src/journal.rs`:
  - Store `pub(crate) journal: JournalLog` on `Simulation` (in
    `crates/acrux-sim/src/simulation.rs`), exposing
    `pub fn journal(&self) -> &JournalLog`.
  - Handle `GameCommand::Journal(JournalCommand)` validating active quest IDs
    for `TrackQuest` and emitting `GameEvent::Journal(...)` or
    `GameEvent::CommandRejected`.
  - Implement automatic recording hooks invoked from
    `Simulation::step_with_world`:
    - **Area discovery**: When `GameCommand::LoadArea { area_id }` completes,
      record a `JournalCategory::Exploration` entry keyed by `area:{area_id}`
      using the area's display name (supplied via
      `Simulation::set_area_metadata(area_id, area_name, is_indoor, level_height_m)`).
    - **Quest lifecycle**: When `apply_quest_update` or quest start/unlock emits
      `QuestNotice::{Started, Advanced, Completed}`, record a
      `JournalCategory::Quest` entry keyed by `quest:{id}:started`,
      `quest:{id}:stage:{stage}`, or `quest:{id}:completed` populated from
      `Quest::description` and `QuestStage::description`. Automatically clear
      `tracked_quest` when the tracked quest completes.
    - **NPC first meeting**: When
      `GameEvent::Interacted { kind: InteractableKind::Npc, target_uid, .. }` or
      `DialogueEvent::Started` fires for a known NPC definition, record a
      `JournalCategory::People` entry keyed by `npc:{npc_id}` with the NPC's
      name, role summary (merchant/innkeeper/priest/trainer), and current area.
- Create `crates/acrux-sim/src/automap.rs`:
  - Store `pub(crate) automap: AutomapMemory`,
    `pub(crate) automap_config: AutomapConfig`, and current-area dungeon wall
    blocker set (`BTreeSet<(i32, i32, i32)>` keyed by `(floor_level, gx, gz)`)
    on `Simulation`.
  - Expose `pub fn automap(&self) -> &AutomapMemory`,
    `pub fn automap_config(&self) -> &AutomapConfig`,
    `pub fn set_automap_config(&mut self, config: AutomapConfig)`, and
    `pub fn set_area_wall_cells(&mut self, cells: BTreeSet<(i32, i32, i32)>)` so
    the host (`acrux-client` or tests) registers solid dungeon wall cells once
    per loaded area.
  - Handle `GameCommand::Automap(AutomapCommand)` (`AddPin`, `EditPin`,
    `RemovePin`, `RevealRegion`) and emit `GameEvent::Automap(...)`.
  - Implement `reveal_around_party(&mut self, events: &mut Vec<GameEvent>)`:
    called after `spawn_party`, `LoadArea`, and any step in which a living party
    member moved by at least `0.5 m` (or changed floor level). Computes floor
    level `((pos.y + 1.0) / level_height_m.max(0.1)).floor() as i32` indoors
    (`0` outdoors), reveals a disc of radius `outdoor_reveal_radius_m` or
    `indoor_reveal_radius_m` around every living party member, and skips wall
    occlusion outdoors while honoring `area_wall_cells` indoors.

#### 2.2 Integrate Feature

Wire save/load persistence, dialogue actions, and Rhai script hooks:

- In `crates/acrux-sim/src/save_game.rs` (lines 225–330):
  - Copy `self.journal.clone()` and `self.automap.clone()` into `GameSnapshot`
    in `Simulation::snapshot`, and restore them in `Simulation::restore`.
- In `crates/acrux-domain/src/dialogue.rs` (lines 235–340):
  - Add `DialogueAction::AddJournalEntry` (fields `id: String`,
    `category: JournalCategory`, `title: String`, `body: String`) and
    `DialogueAction::RevealAreaMap` (fields `area_id: ContentId`,
    `center: [f32; 2]`, `floor_level: i32`, `radius_m: f32`).
- In `crates/acrux-script/src/context.rs` and
  `crates/acrux-sim/src/scripting/apply.rs`:
  - Add Rhai methods `ctx.add_journal_entry(dedup_key, category, title, body)`
    and `ctx.reveal_map(area_id, x, z, floor_level, radius_m)` queued as script
    actions and applied through the exact same `Simulation` journal/automap
    methods.
- In `crates/acrux-client/src/party.rs` (`setup_area_session`):
  - Pass area display name, `is_indoor` flag, and `level_height_m` into
    `session.0.set_area_metadata(...)`, and pass
    `campaign.database.config.automap` into `session.0.set_automap_config(...)`.
  - Rasterize solid `WfcPieceEntity` `Occluder` footprints
    (`half_extents.y > 0.5`) into `2.0 m` wall cells and register them via
    `session.0.set_area_wall_cells(...)` whenever a `DungeonWfc` area loads.

#### 2.3 Configuration Updates

- Propagate `AutomapConfig` from `CampaignConfig` in `acrux-client` startup and
  area transitions (`crates/acrux-client/src/party.rs` and
  `crates/acrux-client/src/session.rs`).
- Update `crates/acrux-client/src/event_log.rs` to log concise player-facing
  notices when a new lore journal entry is recorded
  (`"Journal updated: <title>."`).

#### 2.4 Testing Requirements

Add focused tests in `crates/acrux-sim/`:

- `test_simulation_auto_records_area_quest_and_npc_journal_entries_without_duplicates`
- `test_simulation_automap_reveals_along_party_path_and_occludes_behind_walls`
- `test_simulation_dialogue_and_script_hooks_add_journal_entry_and_reveal_map`
- `test_save_and_restore_preserves_journal_entries_pins_and_explored_cells`

#### 2.5 Deliverables

- [x] `crates/acrux-sim/src/journal.rs` and `crates/acrux-sim/src/automap.rs`
      implemented and wired into `Simulation` (completed)
- [x] `Simulation::snapshot` and `Simulation::restore` persist `journal` and
      `automap` (completed)
- [x] `DialogueAction::{AddJournalEntry, RevealAreaMap}` and Rhai script hooks
      implemented (completed)
- [x] `setup_area_session` registers area metadata, `AutomapConfig`, and dungeon
      wall cells (completed)
- [x] Phase 2 simulation tests passing with zero warnings (completed)

#### 2.6 Success Criteria

- `cargo test -p acrux-sim --tests` and `cargo test -p acrux-script --tests`
  pass.
- Headless simulation runs auto-populate journal entries on area entry, NPC
  meeting, and quest advancement, and reveal fog-of-war cells along movement
  without leaking behind dungeon walls.

---

### Phase 3: Minimap Fog-of-War Integration

**Deliverable Tracking Rule**: As each deliverable in Section 3.5 is finished
and verified, update its checkbox from `- [ ]` to `- [x]` and append
`(completed)`.

#### 3.1 Feature Work

Upgrade `crates/acrux-client/src/hud/minimap_math.rs` and
`crates/acrux-client/src/hud/minimap.rs` to render three-tier Fog of War:

- In `crates/acrux-client/src/hud/minimap_math.rs`:
  - Define constants:
    - `FOG_UNEXPLORED_COLOR: [u8; 4] = [10, 10, 14, 255]`
    - `FOG_SHROUD_MULTIPLIER: f32 = 0.52`
  - Add pure helper
    `shade_fog_pixel(base_rgba: [u8; 4], tier: VisibilityTier) -> [u8; 4]`
    returning `FOG_UNEXPLORED_COLOR` for `Unexplored`, darkened RGB (`* 0.52`)
    for `Explored`, and unchanged RGB for `ActiveVision`.
  - Add pure helper `classify_point_visibility` (taking `point: Vec2`,
    `area_exp: Option<&AreaExploration>`, `floor: i32`,
    `active_viewers: &[Vec2]`, `sight_radius_m: f32`, `fog_enabled: bool`, and
    returning `VisibilityTier`).
  - Add pure helper
    `marker_visible_in_fog(style: MarkerStyle, tier: VisibilityTier) -> bool`:
    - `Lead` and `Companion`: always visible.
    - `Interactable(Monster | GroundItem | Body)`: visible only in
      `ActiveVision`.
    - `Interactable(Npc | Door | Container)`: visible in `ActiveVision` and
      `Explored` (dimmed alpha `0.55` when in `Explored` shroud), hidden in
      `Unexplored`.
- In `crates/acrux-client/src/hud/minimap.rs`:
  - Track `explored_revision: u64` on `AutomapMemory` (incremented whenever any
    cell becomes newly explored) and store it inside `SourceKey` so the minimap
    redraws immediately when new cells are uncovered without polling every frame
    when standing still.
  - Apply `shade_fog_pixel` inside `outdoor_pixels` and `indoor_pixels` when
    `automap_config.fog_of_war_enabled && automap_config.minimap_uses_fog_of_war`.
  - Filter and dim markers in `update_minimap_markers` via
    `marker_visible_in_fog`, and render player `MapPin` markers on the minimap
    when within viewport bounds.

#### 3.2 Integrate Feature

- Make `MinimapViewport` interactive (`Interaction` component in
  `crates/acrux-client/src/hud/minimap.rs`): clicking the minimap panel toggles
  `Screen::Automap` outside combat (blocked while `combat_active()` is `true`,
  wired in `crates/acrux-client/src/hud.rs` or `screens/systems.rs`) and marks
  `UiPointerState::over_ui = true` so clicks do not issue walk orders beneath
  the minimap.

#### 3.3 Configuration Updates

- Respect `AutomapConfig::fog_of_war_enabled` and
  `AutomapConfig::minimap_uses_fog_of_war` so campaigns that disable fog of war
  render the full minimap identically to the current implementation.

#### 3.4 Testing Requirements

Add table-driven tests in `crates/acrux-client/src/hud/minimap_math.rs` and
`crates/acrux-client/src/hud/tests.rs`:

- `test_shade_fog_pixel_and_marker_visibility_per_tier`
- `test_minimap_hides_unexplored_monsters_and_redraws_on_cell_reveal`

#### 3.5 Deliverables

- [x] Fog-of-war shading and marker visibility helpers added in
      `crates/acrux-client/src/hud/minimap_math.rs` (completed)
- [x] `crates/acrux-client/src/hud/minimap.rs` applies fog of war, renders pins,
      and redraws on exploration revision changes (completed)
- [x] Clicking the minimap opens `Screen::Automap` without leaking clicks to
      world movement (completed)
- [x] Phase 3 HUD unit and integration tests passing (completed)

#### 3.6 Success Criteria

- `cargo test -p acrux-client --lib hud` passes.
- Unexplored dungeon rooms and monsters behind walls remain shrouded on the
  minimap until explored, and previously visited rooms stay dimly visible.

---

### Phase 4: Auto Journal UI Screen

**Deliverable Tracking Rule**: As each deliverable in Section 4.5 is finished
and verified, update its checkbox from `- [ ]` to `- [x]` and append
`(completed)`.

#### 4.1 Feature Work

Build the headless view model and `egui` Journal window following Acrux's
`view_*.rs` + `draw_*.rs` separation:

- Create `crates/acrux-client/src/screens/view_journal.rs`:
  - Define `pub enum JournalTab { Quests, Chronicle, Notes }` and
    `pub enum QuestFilter { Active, Completed }` and
    `pub enum ChronicleFilter { All, Exploration, People, Lore }`.
  - Build pure view structs (`JournalQuestRow`, `JournalQuestDetail`,
    `JournalObjectiveRow`, `JournalEntryRow`) from
    `(&QuestLog, &JournalLog, &RulesContent, &str)` including formatted
    objective labels (e.g., `"Slay Goblin Raider (1 / 2)"`,
    `"Reach location in Sunlit Meadow"`, `"Speak with Crypt Keeper"`), stage
    history descriptions, reward summaries, and an optional
    `objective_map_target: Option<(ContentId, [f32; 2])>` extracted from
    `QuestObjective::ReachLocation` for the `"Show on Map"` button.
  - Implement case-insensitive search filtering across quest names, entry
    titles, and entry bodies.
- Create `crates/acrux-client/src/screens/draw_journal.rs`:
  - Render a `820 x 520` px modal window using `super::layout::columns`
    (`[0.38, 0.62]` split):
    - Top bar: `Quests` / `Chronicle` / `Notes` tab buttons + search box.
    - **Quests tab**: Left column lists active or completed quests (Main Quest
      tag, tracked star indicator, current stage title). Right column shows
      quest summary, current and completed stage descriptions, objective
      checklists with counts, rewards list, `"Track Quest"` / `"Untrack"`
      button, and `"Show on Map"` button (opens `Screen::Automap` centered on
      the objective's area and coordinates).
    - **Chronicle tab**: Left column filters by `All` / `Exploration` / `People`
      / `Lore` with in-game date stamp (`Y1 Frostmoot D1 10:32`). Right column
      displays full entry title, area badge, date stamp, and body.
    - **Notes tab**: Left column lists player notes plus a `"+ New Note"`
      button. Right column provides title + multiline body editors with
      `"Save Note"` and `"Delete Note"` buttons dispatching `JournalCommand`.

#### 4.2 Integrate Feature

- In `crates/acrux-client/src/screens/routing.rs`:
  - Add `Screen::Journal` (`allowed_in_combat() => false`, automatically closed
    by `retain_combat_allowed` when combat starts) and `Hotkey::Journal`.
- In `crates/acrux-client/src/screens/state.rs`:
  - Add journal UI selection state (`journal_tab`, `journal_quest_filter`,
    `journal_chronicle_filter`, `journal_search`, `selected_quest`,
    `selected_journal_entry`, `note_draft_title`, `note_draft_body`,
    `editing_note_id`) and `ScreenAction` variants (`AddJournalNote`,
    `EditJournalNote`, `DeleteJournalNote`, `TrackQuest`, `FocusAutomapOn`).
- In `crates/acrux-client/src/screens/systems.rs`, `draw_common.rs`, and
  `egui_system.rs`:
  - Bind `controls.keys.open_journal` to `Hotkey::Journal` in `handle_hotkeys`.
  - Pass `&JournalLog` and `&QuestLog` on `DrawCtx`, add `Screen::Journal` title
    (`"Journal"`) and default size (`[820.0, 520.0]`), and invoke
    `draw_journal`.

#### 4.3 Configuration Updates

- Display `"Journal"` under the `"Screens"` heading in `draw_controls`
  (`crates/acrux-client/src/screens/draw_system.rs`) automatically via
  `KeyAction::ALL`.

#### 4.4 Testing Requirements

Add focused unit tests in `crates/acrux-client/src/screens/view_journal.rs` and
`crates/acrux-client/src/screens/routing.rs`:

- `test_journal_view_formats_active_completed_quests_and_filters_search`
- `test_press_hotkey_journal_and_automap_blocked_in_combat`

#### 4.5 Deliverables

- [x] `crates/acrux-client/src/screens/view_journal.rs` implemented (completed)
- [x] `crates/acrux-client/src/screens/draw_journal.rs` implemented (completed)
- [x] `Screen::Journal`, `Hotkey::Journal`, `ScreenState`, and `egui_system.rs`
      wired (completed)
- [x] `"Show on Map"` handoff action prepared for Phase 5 (completed)
- [x] Phase 4 journal screen tests passing (completed)

#### 4.6 Success Criteria

- Pressing `J` toggles the Journal window outside combat and is blocked during
  tactical combat (closing automatically if combat begins).
- Active quests, objective counts, auto-recorded area/NPC/quest chronicle
  entries, and player-authored notes render accurately and survive save/load.

---

### Phase 5: Full-Area Automap UI Screen, Campaign SDK Support, and Test Campaign Content

**Deliverable Tracking Rule**: As each deliverable in Section 5.5 is finished
and verified, update its checkbox from `- [ ]` to `- [x]` and append
`(completed)`.

#### 5.1 Feature Work

Build the full-area Automap renderer and interactive `egui` screen:

- Create `crates/acrux-client/src/screens/automap_render.rs`:
  - Define `pub struct AutomapRenderState` resource holding the cached
    `Handle<Image>`, registered `egui::TextureId`, displayed `area_id`,
    `floor_level`, world bounding box (`[min_x, min_z, max_x, max_z]`), and last
    rendered `explored_revision`.
  - Rasterize a `512 x 512` RGBA `Image` covering the union of the area's
    authored bounds (`DungeonWfc` `grid_bounds * tile_size_m`, or `Outdoor`
    revealed bounds padded by `32 m` / at least `160 m x 160 m` around the
    party/spawn) using the exact same `terrain_color_with_slope` / `Footprint` /
    `shade_fog_pixel` helpers from `hud/minimap_math.rs` so minimap and automap
    visuals stay consistent.
  - Support rendering previously visited areas (cached area raster or on-demand
    `TerrainSampler` / WFC layout rebuild from
    `ActiveCampaign::database.area(&area_id)`) so the player can inspect maps of
    areas they visited earlier in the campaign!
- Create `crates/acrux-client/src/screens/draw_automap.rs`:
  - Render an `860 x 600` px `egui` window with:
    - **Top toolbar**: Visited-area selector dropdown, dungeon floor switcher
      (`Floor -1 / 0 / +1`, shown for multi-level dungeons), zoom controls (`-`,
      `+`, `Fit`, `Center on Party`), and layer toggle checkboxes (`NPCs`,
      `Doors`, `Containers`, `Quest Objectives`, `Pins`).
    - **Interactive map canvas** (`egui::Painter` over the registered
      `TextureId`):
      - Left-drag pans the view; scroll wheel zooms smoothly (`0.5x` to `4.0x`).
      - Draws north indicator, dynamic scale bar (`scale_bar(display_unit)`),
        party markers (with facing arrow for lead), explored static markers,
        tracked-quest objective pulse ring, and icon-colored `MapPin` markers.
      - Hovering over markers or pins shows a tooltip with name/note and world
        coordinates.
      - Right-clicking (or clicking `"Add Pin"` mode + left-click) on any
        explored location opens an inline pin editor popover (label, icon, note,
        `"Save"`, `"Delete"`) dispatching `AutomapCommand`.
    - **Right sidebar (`220 px`)**: Legend + clickable list of pins in the
      selected area (clicking centers the map on that pin; edit/delete buttons).

#### 5.2 Integrate Feature

- In `crates/acrux-client/src/screens/routing.rs`, `state.rs`, `systems.rs`,
  `egui_system.rs`, and `mod.rs`:
  - Add `Screen::Automap` (`allowed_in_combat() => false`, automatically closed
    by `retain_combat_allowed` when combat starts) and `Hotkey::Automap`.
  - Bind `controls.keys.open_automap` (`M`) in `handle_hotkeys`.
  - Wire `FocusAutomapOn { area_id, position }` from `draw_journal.rs` to open
    `Screen::Automap`, switch to `area_id`, and center the pan offset on
    `position`.
  - Register `setup_automap_render` / `sync_automap_texture` systems alongside
    `portrait_studio` in `ScreensUiPlugin`.

#### 5.3 Configuration, SDK, and Test Campaign Updates

- In `crates/acrux-sdk/src/editor/schema/world.rs`:
  - Add `("open_journal", &INPUT_KEY)` and `("open_automap", &INPUT_KEY)` to
    `KEY_MAP` (lines 247–277).
  - Add `AUTOMAP_CONFIG` schema struct (`fog_of_war_enabled`,
    `minimap_uses_fog_of_war`, `outdoor_reveal_radius_m`,
    `indoor_reveal_radius_m`) to `CONFIG` schema.
  - Add `AddJournalEntry` and `RevealAreaMap` variants to the dialogue action
    schema in `crates/acrux-sdk/src/editor/schema/`.
- In `crates/acrux-sdk/src/validation.rs`:
  - Validate `AutomapConfig` radii (`> 0.0`, finite),
    `DialogueAction::AddJournalEntry` (non-empty `id` and `title`), and
    `DialogueAction::RevealAreaMap` (`area_id` exists in `database.areas`,
    `radius_m > 0.0`).
- In `data/test_campaign/`:
  - Update `data/test_campaign/campaign.ron` `key_map` with `open_journal: J`
    and `open_automap: M`.
  - Add `automap` defaults to `data/test_campaign/config.ron`.
  - Add stage `description` journal text to `data/test_campaign/data/quests.ron`
    and add one `DialogueAction::AddJournalEntry` lore clue to Elder Maren's
    dialogue in `data/test_campaign/data/dialogues.ron`.

#### 5.4 Testing Requirements

Add focused tests across `acrux-client` and `acrux-sdk`:

- `crates/acrux-client/src/screens/automap_render.rs`:
  - `test_automap_pan_zoom_screen_world_roundtrip`
  - `test_automap_focus_centers_on_requested_area_and_position`
- `crates/acrux-sdk/src/validation.rs`:
  - Extend dialogue and config validation table tests for `AutomapConfig`,
    `AddJournalEntry`, and `RevealAreaMap`.
- Verify `acrux-cli campaign validate data/test_campaign` and
  `acrux-client --headless-verify` for both `outdoor_meadow` and
  `dungeon_crypt`.

#### 5.5 Deliverables

- [x] `crates/acrux-client/src/screens/automap_render.rs` and
      `crates/acrux-client/src/screens/draw_automap.rs` implemented (completed)
- [x] `Screen::Automap`, `Hotkey::Automap`, and Journal `"Show on Map"` handoff
      wired (completed)
- [x] `acrux-sdk` schemas and campaign validation updated for `KeyMap`,
      `AutomapConfig`, and new `DialogueAction` variants (completed)
- [x] `data/test_campaign/` updated with key bindings, quest journal text, and
      sample lore dialogue entry (completed)
- [x] `docs/explanation/implementation.md` updated and all quality gates
      passing (completed)

#### 5.6 Success Criteria

- `cargo fmt --all`, `cargo check --all-targets --all-features`,
  `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --workspace --tests`, and `cargo test --workspace --doc` all pass.
- `cargo run -p acrux-cli -- campaign validate data/test_campaign` passes with 0
  errors and 0 warnings.
- Headless client verification (`acrux-client --headless-verify`) passes for
  both `outdoor_meadow` and `dungeon_crypt` under `data/test_campaign`.
- Pressing `M` (or clicking the minimap) opens the full Automap with fog of war,
  pan/zoom, floor switching, quest objective markers, and persistent player
  pins.
