# Character Features Implementation Plan

## Overview

This plan adds full character identity, visual portrait, and narrative metadata
parity between Antares and Acrux across `acrux-domain`, `acrux-protocol`,
`acrux-sim`, `acrux-sdk`, and `acrux-client`:

1. **Character Sex** (`Sex::Male`, `Sex::Female`, `Sex::Other`, matching
   Antares) on authored definitions, runtime characters, RPG sheets, SDK forms,
   and character creation.
2. **Authored Alignment and Enforcement** (`Alignment::Good`, `Neutral`, `Evil`)
   authored in `data/characters.ron`, exposed in the SDK, propagated onto
   `CharacterSheet`, and wired into equipment restriction checks.
3. **Character Description and External Lore/Bio** (short `description` blurb
   plus structured `CharacterLore` / `CharacterProfile` loaded from explicit
   campaign-relative `lore_file` RON files, authored in the SDK, and displayed
   in-game).
4. **HUD Portrait Images and SDK Portrait Grid Picker** (explicit
   campaign-relative `portrait_path` such as `"assets/portraits/roland.png"`
   with `portrait_color` fallback tint, an Antares-style modal portrait grid
   picker window in the SDK, campaign validation, and Bevy `ImageNode` HUD
   rendering).
5. **Per-Character Starting Gold and Gems** (`starting_gold: u32` and
   `starting_gems: u32` authored on each `PartyMemberDef` instead of top-level
   party settings, summed into the shared party purse at game start and granted
   once when a recruit first joins).
6. **3D Game-Model Full Portrait** (reusing each character's existing 3D game
   model and equipped gear instead of a separate 2D full-length portrait asset,
   rendered live both in the SDK Character Inspector and on the in-game
   Character Sheet via an isolated offscreen Bevy render target).

Per `AGENTS.md` Rule 5, no backward-compatibility shims are retained: top-level
`starting_gold` / `starting_gems` on `CharactersFile` and `PARTY_SETTINGS` are
replaced directly by per-character fields, while optional new fields use
`#[serde(default)]` so minimal RON records remain concise.

## Current State Analysis

### Existing Infrastructure

| Subsystem                                      | File(s) & Line References                                                                                                                                                                                                                                                                                                                                                                                                                          | Current Capabilities                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Domain character & party definitions           | `crates/acrux-domain/src/party.rs` (lines 34–87, 157–169, 352–393, 444–575)                                                                                                                                                                                                                                                                                                                                                                        | `PartyMemberDef`, `CharactersFile`, `PartyDefinition`, `Character`, `Party`. Stores top-level `starting_gold: u64` and `starting_gems: u32`, plus per-character `id`, `name`, `model_id`, `max_hp`, `portrait_color`, `equipment`, `stealth_modifier`, `class_id`, `race_id`, `stats`, `starting_items`, `known_spells`, and `in_party`. |
| Domain RPG sheet & alignment                   | `crates/acrux-domain/src/character.rs` (lines 50–99, 161–211), `crates/acrux-domain/src/items/types.rs` (lines 12–30, 359–365)                                                                                                                                                                                                                                                                                                                     | `CharacterSheet` already holds `alignment: Alignment` (`Good`, `Neutral`, `Evil`; default `Neutral`). `Item::allows_alignment` validates `GoodOnly` / `EvilOnly` restrictions.                                                                                                                                                           |
| Path security                                  | `crates/acrux-domain/src/path_security.rs` (lines 59–101)                                                                                                                                                                                                                                                                                                                                                                                          | `validate_campaign_relative_path(base, candidate)` rejects empty paths, absolute paths, `..` traversal, and symlink escapes.                                                                                                                                                                                                             |
| Simulation & protocol                          | `crates/acrux-protocol/src/build.rs` (lines 27–45), `crates/acrux-sim/src/builds.rs` (lines 42–104), `crates/acrux-sim/src/recruiting.rs` (lines 111–137), `crates/acrux-sim/src/dialogue/context.rs` (lines 82–83)                                                                                                                                                                                                                                | `BuildCommand::CreateCharacter` accepts `alignment`; dialogue checks `sheet.alignment`; recruits spawn via `Party::spawn` + `Party::attach_sheets`.                                                                                                                                                                                      |
| SDK schema, forms, & 3D preview                | `crates/acrux-sdk/src/editor/schema/world.rs` (lines 394–420), `crates/acrux-sdk/src/editor/document.rs` (lines 187–193, 243–248), `crates/acrux-sdk/src/gui/records.rs` (lines 126–200), `crates/acrux-sdk/src/gui/models_tab.rs` (lines 49–80), `crates/acrux-sdk/src/gui/viewport.rs`, `crates/acrux-sdk/src/editor/preview.rs`                                                                                                                 | `MEMBER` schema renders character fields; `PARTY_SETTINGS` hides party `starting_gold` / `starting_gems` behind a `"Settings"` list row; `Table` already supports `Layout::Wrapped("field")` (used by `Audio`); software 3D orbit viewport already previews procedural actors, `.ahmt`, and `.glb` models in `models_tab.rs`.            |
| SDK database, validation, & packager           | `crates/acrux-sdk/src/database.rs` (lines 88–210), `crates/acrux-sdk/src/validation_session.rs` (lines 54–150), `crates/acrux-sdk/src/packager.rs` (lines 112–135)                                                                                                                                                                                                                                                                                 | `ContentDatabase::load_campaign` loads `data/characters.ron`; `validate_party` checks `max_hp`, `portrait_color`, `stats`, and `model_id`/sockets; `CampaignPackager::collect` recursively archives all regular non-hidden files under campaign root.                                                                                    |
| Client HUD, creation wizard, & character sheet | `crates/acrux-client/src/main.rs` (lines 198–203), `crates/acrux-client/src/hud/portraits.rs` (lines 179–263), `crates/acrux-client/src/screens/creation.rs` (lines 34–100), `crates/acrux-client/src/screens/draw_build.rs` (lines 24–82), `crates/acrux-client/src/screens/view_items.rs` (lines 104–139, 191–210), `crates/acrux-client/src/screens/draw_inventory.rs` (lines 15–75), `crates/acrux-client/src/screens/layout.rs` (lines 47–73) | Bevy `AssetPlugin` already points at `campaign_root`. HUD strip spawns flat `BackgroundColor` swatches. `layout::columns` implements multi-column egui layout with `allocate_ui_with_layout` and `.auto_shrink([true, false])`.                                                                                                          |

### Identified Issues

1. **Missing character identity and narrative fields**: `PartyMemberDef`,
   `Character`, and `CharacterSheet` lack `sex`, `description`, `lore_file`,
   resolved `lore`, and `portrait_path`.
2. **Authored alignment dropped on load**: `PartyMemberDef` has no `alignment`
   field, so `Party::attach_sheets` (`crates/acrux-domain/src/party.rs`, lines
   470–478) always initializes authored characters to `Alignment::Neutral`.
3. **Hardcoded `Alignment::Neutral` in equip validation**: Both
   `crates/acrux-sim/src/economy/items.rs` (line 66) and
   `crates/acrux-client/src/screens/view_items.rs` (line 204) construct `Wearer`
   with `Alignment::Neutral` instead of `sheet.alignment`, silently bypassing
   `AlignmentRestriction::GoodOnly` and `AlignmentRestriction::EvilOnly`.
4. **No HUD portrait image support or visual picker**:
   `crates/acrux-client/src/hud/portraits.rs` (lines 229–240) renders only a
   solid `portrait_color` box; the SDK has neither a portrait image path field
   nor an Antares-style portrait grid picker window.
5. **No full-character visual on the character sheet**: `draw_inventory.rs`
   displays text stats and equipment slots without showing the character's 3D
   game model or a Bio/Lore panel.
6. **Starting gold and gems are party-level instead of per-character**:
   `CharactersFile` and `PartyDefinition` hold top-level `starting_gold` /
   `starting_gems` behind a hidden `"Settings"` row in the SDK (and `world.rs`
   line 413 mismatches `starting_gems` as `U64` vs `u32`), rather than letting
   each character declare its own `starting_gold` and `starting_gems`.
7. **Incomplete recruit validation**:
   `crates/acrux-sdk/src/validation_session.rs` (lines 64–66) validates only
   `party.members` and skips `party.recruits`.

## Implementation Phases

### Phase 1: Domain Character Schema, Lore Model, and Simulation Wiring

#### 1.1 Foundation Work

Define the missing domain types and per-character fields in `acrux-domain`:

- In `crates/acrux-domain/src/character.rs`:
  - Add `pub enum Sex { Male, Female, Other }` deriving `Debug`, `Clone`,
    `Copy`, `PartialEq`, `Eq`, `Default`, `Serialize`, and `Deserialize`
    (default `Sex::Male`), with a `Sex::label(self) -> &'static str` method
    returning `"Male"`, `"Female"`, or `"Other"`.
  - Add `pub struct CharacterProfile` with `#[serde(default)]` `String` fields:
    `title`, `archetype`, `core_motivation`, `combat_style`.
  - Add `pub struct CharacterLore` with `#[serde(default)]` fields:
    `backstory: String` and `profile: CharacterProfile`, plus
    `CharacterLore::from_ron(text: &str) -> Result<Self, LoreError>` and
    `CharacterLore::load_from_file(path: &Path) -> Result<Self, LoreError>`
    using a `thiserror` `LoreError` enum (`Io`, `Parse`, `Path`).
  - Add `#[serde(default)] pub sex: Sex` to `CharacterSheet` (lines 50–99) and
    initialize it in `CharacterSheet::create_with` (line 191).
- In `crates/acrux-domain/src/party.rs`:
  - Remove top-level `starting_gold` and `starting_gems` from `CharactersFile`
    (lines 77–87) and `PartyDefinition` (lines 157–169), per `AGENTS.md` Rule 5
    (No Backward Compatibility).
  - Add fields to `PartyMemberDef` (lines 34–72), all with `#[serde(default)]`:
    - `pub sex: Sex`
    - `pub alignment: Alignment`
    - `pub portrait_path: Option<String>` (explicit campaign-relative path, e.g.
      `"assets/portraits/roland.png"`)
    - `pub description: String` (compact one-line summary)
    - `pub lore_file: Option<String>` (explicit campaign-relative path, e.g.
      `"data/lore/roland.ron"`)
    - `#[serde(skip)] pub lore: Option<CharacterLore>` (resolved at campaign
      load time, never written inline into `characters.ron`)
    - `pub starting_gold: u32` (gold this character brings to the party purse on
      game start or initial recruitment)
    - `pub starting_gems: u32` (gems this character brings to the party purse on
      game start or initial recruitment)
  - Add fields to runtime `Character` (lines 352–381), all with
    `#[serde(default)]`:
    - `pub sex: Sex`
    - `pub portrait_path: Option<String>`
    - `pub description: String`
    - `pub lore: Option<CharacterLore>`
  - Add `PartyDefinition::load_lore` taking `&mut self` and
    `campaign_root: &Path` (returning `Result<(), PartyError>`), iterating over
    `self.members.iter_mut().chain(&mut self.recruits)`, validating every
    `Some(lore_file)` with `validate_campaign_relative_path`, parsing
    `CharacterLore`, and populating `member.lore`. Add `PartyError::Lore`
    carrying `member: ContentId`, `path: String`, and `reason: String`.

#### 1.2 Add Foundation Functionality

Wire the new fields through party spawning, sheet attachment, recruiting,
point-buy creation, and equipment checks:

- In `crates/acrux-domain/src/party.rs`:
  - Update `Party::spawn` (lines 538–580) to copy `sex`, `portrait_path`,
    `description`, and `lore` onto each spawned `Character`, and compute initial
    party purse totals by summing `u64::from(m.starting_gold)` (saturating) and
    `m.starting_gems` (saturating) across `definition.members`.
  - Update `Party::attach_sheets` (lines 444–517) to assign
    `sheet.sex = def.sex` and `sheet.alignment = def.alignment`.
- In `crates/acrux-domain/src/point_buy.rs` (lines 210–230):
  - Extend `create_character` to accept `sex: Sex` and set `sheet.sex = sex`.
- In `crates/acrux-protocol/src/build.rs` (lines 29–45):
  - Extend `BuildCommand::CreateCharacter` with `sex: Sex`,
    `#[serde(default)] description: String`,
    `#[serde(default)] portrait_path: Option<String>`, and
    `#[serde(default)] model_id: Option<ContentId>`.
- In `crates/acrux-sim/src/builds.rs` (lines 42–104):
  - Pass `sex` to `create_character`, copy `sex`, `description`, and
    `portrait_path` onto the new `Character`, and resolve
    `model_id.unwrap_or_else(|| lead.model_id.clone())`.
- In `crates/acrux-sim/src/recruiting.rs` (lines 33–52, 111–137):
  - Track/return `(Character, u32, u32)` from `new_recruit` (character plus its
    `starting_gold` and `starting_gems`) and add those amounts to `party.gold`
    and `party.gems` inside `recruit` only when the member comes from
    `self.recruits` for the first time (never when re-joining from
    `self.lodgers` or `self.stronghold.bench`).
- Fix alignment enforcement in equipment validation:
  - In `crates/acrux-sim/src/economy/items.rs` (line 66), replace
    `alignment: Alignment::Neutral` with `alignment: sheet.alignment`.
  - In `crates/acrux-client/src/screens/view_items.rs` (line 204), replace
    `alignment: Alignment::default()` with `alignment: sheet.alignment`.

#### 1.3 Integrate Foundation Work

- In `crates/acrux-sdk/src/database.rs` (lines 167–174):
  - After `PartyDefinition::load_from_file(&party_path)`, call
    `party.load_lore(campaign_dir)` so every loaded campaign resolves lore
    deterministically before simulation or client startup.
- Update existing `PartyDefinition` struct literals and RON snippets that set
  top-level `starting_gold` / `starting_gems` (12 test/doctest locations across
  `party.rs`, `acrux-sim`, and `acrux-client`) to set per-character
  `starting_gold` / `starting_gems` on `PartyMemberDef` instead.
- Verify save-game round-trip in `crates/acrux-sim/src/save_game.rs`: because
  `SaveGame` serializes `Party` (which owns `Character` and `CharacterSheet`),
  `sex`, `alignment`, `portrait_path`, `description`, and `lore` persist
  automatically without extra migration glue.

#### 1.4 Testing Requirements

Follow `AGENTS.md` Testing Standards (table-driven tests for logic that parses,
validates, maps, or decides):

- In `crates/acrux-domain/src/character.rs`:
  - `test_character_lore_from_ron_with_various_inputs_returns_expected` (full
    lore, minimal defaults, invalid RON).
- In `crates/acrux-domain/src/party.rs`:
  - `test_party_spawn_and_attach_sheets_propagates_identity_alignment_and_purse`
    (verifies `sex`, `alignment`, `portrait_path`, `description`, `lore`, and
    summed per-character `starting_gold`/`starting_gems`).
  - `test_party_load_lore_with_valid_missing_and_traversal_paths_returns_expected`
    (using `tempfile::tempdir()`).
- In `crates/acrux-sim/src/economy/tests.rs`:
  - `test_equip_item_respects_character_sheet_alignment` (table-driven over
    `Good`, `Neutral`, `Evil` wearing `GoodOnly`, `EvilOnly`, and unrestricted
    items).
- In `crates/acrux-sim/src/simulation_tests.rs`:
  - `test_recruit_grants_starting_purse_once_not_on_inn_rejoin`.

#### 1.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `Sex`, `CharacterProfile`, and `CharacterLore` types with `///` docs and
      runnable doctests in `crates/acrux-domain/src/character.rs` (completed)
- [x] `PartyMemberDef`, `CharactersFile`, `PartyDefinition`, `Character`,
      `Party::spawn`, `Party::attach_sheets`, and `PartyDefinition::load_lore`
      updated in `crates/acrux-domain/src/party.rs` with per-character
      `starting_gold` and `starting_gems` (completed)
- [x] `BuildCommand::CreateCharacter`, `point_buy::create_character`,
      `acrux-sim/src/builds.rs`, and `acrux-sim/src/recruiting.rs` updated (completed)
- [x] Hardcoded `Alignment::Neutral` equip-check bug fixed in
      `crates/acrux-sim/src/economy/items.rs` and
      `crates/acrux-client/src/screens/view_items.rs` (completed)
- [x] `ContentDatabase::load_campaign` resolves character lore in
      `crates/acrux-sdk/src/database.rs` (completed)
- [x] Unit tests covering parsing, lore path security, alignment equip
      restrictions, and per-character / recruit purse accounting passing (completed)

#### 1.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-domain -p acrux-protocol -p acrux-sim -p acrux-sdk --lib`
  passes with 0 failures.

---

### Phase 2: SDK Schema, Campaign Validation, and Fixture Updates

#### 2.1 Feature Work

Update the declarative SDK schema and validation rules for all new character
fields and assets:

- In `crates/acrux-sdk/src/editor/schema/world.rs` (lines 388–420):
  - Define
    `pub static SEX: Shape = Shape::Choice(&["Male", "Female", "Other"]);`.
  - Reuse or expose `ALIGNMENT` (`Shape::Choice` over `"Good"`, `"Neutral"`,
    `"Evil"`, currently private in `schema/story.rs`, line 121) from
    `schema/mod.rs` or `schema/world.rs`.
  - Export `pub static MEMBER: Shape` with the new fields in logical authoring
    order:
    - `("sex", &SEX)`
    - `("alignment", &ALIGNMENT)`
    - `("portrait_path", &OPT_TEXT)`
    - `("description", &MULTILINE)`
    - `("lore_file", &OPT_TEXT)`
    - `("starting_gold", &U32)`
    - `("starting_gems", &U32)`
  - Remove `PARTY_SETTINGS` and update `PARTY` to
    `Shape::Struct(&[("characters", &MEMBERS)])` (or switch `Table::Party` in
    `crates/acrux-sdk/src/editor/document.rs`, lines 187–193 and 247–248, to
    `Layout::Wrapped("characters")` with shape `&world::MEMBER` and
    `defines: Some(RefKind::Character)`, matching `Table::Audio` on line 243).
  - Define `pub static CHARACTER_PROFILE: Shape` (`title`, `archetype`,
    `core_motivation`, `combat_style`) and `pub static CHARACTER_LORE: Shape`
    (`backstory: &MULTILINE`, `profile: &CHARACTER_PROFILE`) for reuse by the
    Phase 3 inline Lore Editor.
- In `crates/acrux-sdk/src/validation_error.rs`:
  - Add structured error variants:
    - `InvalidCharacterPortrait` with fields `member_id: ContentId`,
      `path: String`, `reason: String`.
    - `InvalidCharacterLore` with fields `member_id: ContentId`, `path: String`,
      `reason: String`.
- In `crates/acrux-sdk/src/validation_session.rs` (lines 54–150):
  - Define
    `pub const PORTRAIT_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];`.
  - Iterate over `party.members.iter().chain(&party.recruits)` inside
    `validate_party` so recruitable characters receive the exact same checks as
    starting party members.
  - Inside `validate_member`:
    - When `member.portrait_path` is `Some(path)`: validate via
      `validate_campaign_relative_path(&db.campaign_root, path)`, verify the
      file exists and is a regular file, and check its lowercased extension is
      in `PORTRAIT_EXTENSIONS`.
    - When `member.lore_file` is `Some(path)`: validate via
      `validate_campaign_relative_path(&db.campaign_root, path)`, verify the
      file exists, and verify `CharacterLore::load_from_file(&resolved)` parses
      without error.

#### 2.2 Integrate Feature

- Verify `crates/acrux-sdk/src/packager.rs` (`collect`, lines 112–135) archives
  `assets/portraits/*` and `data/lore/*` automatically and verify in a packager
  test that an archive containing portraits and lore files passes install and
  SHA-256 manifest checks.
- Verify `crates/acrux-sdk/src/editor/document.rs` round-trips `Table::Party`
  (`CharactersFile`) through JSON `Value` -> RON cleanly for all new fields
  (including `Option<String>` portrait/lore paths, per-character
  `starting_gold`/`starting_gems`, and `Sex`/`Alignment` unit enums).

#### 2.3 Configuration Updates

- Update `crates/acrux-sdk/templates/characters.ron` so newly scaffolded
  campaigns use per-character `starting_gold`, `starting_gems`, `sex`,
  `alignment`, and `description` examples (removing top-level `starting_gold`).
- Update `data/test_campaign/data/characters.ron` to move starting gold and gems
  onto characters (preserving the `120` gold / `5` gems total across starting
  members so existing gameplay expectations stay consistent) and populate `sex`,
  `alignment`, `description`, `portrait_path` (for at least two characters), and
  `lore_file` (for at least `"roland"`).
- Add test fixtures under `data/test_campaign/`:
  - `data/test_campaign/data/lore/roland.ron` containing a valid `CharacterLore`
    RON file.
  - `data/test_campaign/assets/portraits/roland.png` and
    `data/test_campaign/assets/portraits/seraphine.png` (minimal valid PNG
    fixtures) so SDK validation, portrait picker scanning, packager, and client
    HUD portrait loading all run against real fixture files.

#### 2.4 Testing Requirements

- In `crates/acrux-sdk/tests/campaign_validation_tests.rs`:
  - `test_validate_party_portraits_and_lore_with_various_inputs_returns_expected`
    (table-driven: valid PNG portrait, unsupported extension `.bmp`, missing
    portrait file, traversal `../evil.png`, valid lore RON, malformed lore RON,
    missing lore file, and recruit-only invalid portrait/lore).
- In `crates/acrux-sdk/tests/sdk_builder_tests.rs`:
  - `test_party_document_round_trips_new_character_fields` (verifies `sex`,
    `alignment`, `portrait_path`, `description`, `lore_file`, `starting_gold`,
    `starting_gems` survive `Table::Party.parse` -> `Table::Party.render`).

#### 2.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `MEMBER`, `PARTY`, `CHARACTER_PROFILE`, `CHARACTER_LORE`, and
      `Table::Party` updated in `crates/acrux-sdk/src/editor/schema/world.rs`
      and `crates/acrux-sdk/src/editor/document.rs` (completed)
- [x] `validate_party` extended to validate `recruits`, `portrait_path`, and
      `lore_file` in `crates/acrux-sdk/src/validation_session.rs` and
      `crates/acrux-sdk/src/validation_error.rs` (completed)
- [x] `crates/acrux-sdk/templates/characters.ron` and `data/test_campaign/`
      fixtures updated with per-character currency, portraits, and lore files (completed)
- [x] Table-driven SDK validation and document round-trip tests passing (completed)

#### 2.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk` passes with 0 failures.
- `cargo run -p acrux-cli -- validate data/test_campaign` reports 0 errors.

---

### Phase 3: SDK Campaign Builder Character Inspector and Portrait Picker Window

#### 3.1 Feature Work

Add a dedicated Characters tab experience matching `models_tab.rs`, plus an
Antares-style modal Portrait Grid Picker window so authors can browse and pick
portraits visually, preview the 3D game model, and author lore inline:

- Dependency update for portrait thumbnail decoding in the SDK GUI only:
  - Add `image` (`0.25`, `default-features = false`, features `png`, `jpeg`,
    `webp`) to `[workspace.dependencies]` in `Cargo.toml` and as an optional
    dependency under the `gui` feature in `crates/acrux-sdk/Cargo.toml` (line
    16). Run `cargo audit --deny warnings` to verify zero advisories.
- Create `crates/acrux-sdk/src/gui/portrait_picker.rs` (Antares-style visual
  portrait selector window):
  - Define constants:
    - `PORTRAITS_DIR: &str = "assets/portraits";`
    - `THUMBNAIL_SIZE: f32 = 80.0;`
    - `MIN_COLUMNS: usize = 3;`
    - `MAX_COLUMNS: usize = 8;`
    - `CELL_WIDTH: f32 = THUMBNAIL_SIZE + 18.0;`
    - `WINDOW_MARGIN: f32 = 48.0;`
    - `DEFAULT_WIDTH: f32 = 640.0;`
    - `DEFAULT_HEIGHT: f32 = 560.0;`
    - `MIN_WIDTH: f32 = 360.0;`
    - `MIN_HEIGHT: f32 = 320.0;`
  - Pure scanning & import helpers (headlessly testable without `egui`):
    - `scan_campaign_portraits(campaign_root: &Path) -> Vec<String>`:
      recursively scans `<campaign_root>/assets/portraits/`, filters by
      `PORTRAIT_EXTENSIONS`, validates each path with
      `validate_campaign_relative_path`, and returns deterministically sorted
      explicit campaign-relative paths (e.g. `"assets/portraits/roland.png"`).
    - `import_portrait_file(campaign_root, source)` returning
      `Result<String, String>`: if `source` is already inside `campaign_root`,
      returns its safe relative path; otherwise creates
      `<campaign_root>/assets/portraits/` as needed, copies `source` there
      (handling filename collisions cleanly), and returns the new explicit
      campaign-relative path.
  - `pub struct PortraitPickerState`:
    - `pub open: bool`
    - `pub filter: String`
    - `pub available: Vec<String>` (scanned explicit relative paths)
    - `textures`: `BTreeMap` keyed by relative path holding
      `(Option<SystemTime>, Option<egui::TextureHandle>)` (decoded thumbnail
      cache invalidated by mtime)
  - `PortraitPickerState::show` taking `(ctx, campaign_root, current_path)` and
    returning `Option<Option<String>>`:
    - Renders a non-collapsible, resizable
      `egui::Window::new("Select Portrait")` constrained to
      `ctx.content_rect()`.
    - Top bar: search filter text box (matches filename/relative path),
      `"Refresh"` button (re-scans `assets/portraits/`), and `"Import..."`
      button (`rfd::FileDialog` filtered to `png`/`jpg`/`jpeg`/`webp` calling
      `import_portrait_file` and refreshing the grid).
    - Responsive multi-column thumbnail grid
      (`columns = ((width / CELL_WIDTH).floor() as usize).clamp(MIN_COLUMNS, MAX_COLUMNS)`)
      inside `egui::ScrollArea::both().auto_shrink([false, false])`.
    - Each cell renders a clickable `80x80` `egui::Button::image(...)` thumbnail
      (or plain gray placeholder with `"Unreadable"` label on decode error,
      never using `unwrap()`/`expect()` or emojis), highlights the currently
      selected `portrait_path` border, shows the filename stem below, and shows
      a hover tooltip with the full campaign-relative path.
    - Clicking a portrait returns `Some(Some(relative_path))` and closes the
      window. Footer includes `"Clear Portrait"` (returns `Some(None)`) and
      `"Close"`.
- Create `crates/acrux-sdk/src/gui/characters_tab.rs` with
  `pub struct CharactersState`:
  - **Left Column (`LIST_WIDTH = 240.0`)**: Searchable list of characters from
    `data/characters.ron` with `(in party)` badge, `Add` / `Delete` buttons, and
    filter input.
  - **Center Column (Character Form)**: Renders the selected `MEMBER` record via
    `form::show` (including `sex`, `alignment`, `starting_gold`,
    `starting_gems`, `description`, `portrait_path`, `lore_file`, stats, items,
    spells, equipment).
  - **Right Column (`INSPECTOR_WIDTH = 380.0`) — Character Inspector**:
    1. **HUD Portrait Section**:
       - Displays a `96x96` preview frame tinted with `portrait_color` and
         overlaid with the cached decoded portrait texture when `portrait_path`
         is set.
       - `"Select Portrait..."` button that opens `PortraitPickerState` (the
         modal portrait grid window), `"Import..."` shortcut button, and
         `"Clear"` button.
    2. **3D Full Portrait Preview (Game Model)**:
       - Reuses the existing software 3D preview pipeline from
         `crates/acrux-sdk/src/gui/models_tab.rs`, `editor/preview.rs`,
         `editor/view3d.rs`, and `gui/viewport.rs` (extract shared helper
         `load_model_preview(root, model_def, action, phase)` into
         `crates/acrux-sdk/src/gui/model_preview.rs` so both `models_tab` and
         `characters_tab` render procedural actors, `.ahmt`, and `.glb` models
         with zero duplicated code).
       - Displays an orbit-draggable 3D preview of the character's assigned
         `model_id` (plus a warning label if `model_id` is unset or missing).
    3. **Lore / Bio Editor Section**:
       - If `lore_file` is `None`: shows a `"Create Lore File"` button that
         creates `data/lore/<character_id>.ron` with a default `CharacterLore`
         and sets `lore_file = Some("data/lore/<character_id>.ron")`.
       - If `lore_file` is `Some(path)`: loads and caches the external
         `CharacterLore` RON file, renders editable fields for `profile.title`,
         `profile.archetype`, `profile.core_motivation`, `profile.combat_style`,
         and multiline `backstory`, with an explicit `"Save Lore"` button (and
         dirty tracking flushed on project save) writing formatted RON back to
         `path` after verifying `validate_campaign_relative_path`.

#### 3.2 Integrate Feature

- In `crates/acrux-sdk/src/gui/mod.rs`:
  - Add `mod characters_tab;`, `mod model_preview;`, and `mod portrait_picker;`.
  - Add `characters: characters_tab::CharactersState` to `TabStates` (lines
    69–75).
  - Dispatch `Tab::Table(Table::Party)` to `characters_tab::show(...)` instead
    of the generic `records::show(...)`.
  - Ensure `SdkApp` save actions (`Ctrl+S` / Save button) also flush any dirty
    character lore buffer in `CharactersState`.

#### 3.3 Configuration Updates

- Create `assets/portraits` and `data/lore` directories on demand when importing
  a portrait or creating a lore file from the SDK GUI (strictly inside validated
  campaign-relative paths).

#### 3.4 Testing Requirements

- In `crates/acrux-sdk/src/gui/portrait_picker.rs`:
  - `test_scan_campaign_portraits_filters_extensions_and_sorts_relative_paths`
    (table-driven using `tempfile::tempdir()` with nested subdirectories, valid
    PNG/JPG/WebP files, and ignored `.txt`/`.bmp` files).
  - `test_import_portrait_file_copies_external_and_preserves_internal_relative`.
- In `crates/acrux-sdk/src/gui/characters_tab.rs`:
  - `test_default_lore_path_slugifies_character_id_safely`.
  - `test_lore_file_load_edit_save_round_trip`.

#### 3.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `image` crate (png/jpeg/webp only) added behind `acrux-sdk` `gui` feature
      and verified clean with `cargo audit --deny warnings` (completed)
- [x] `crates/acrux-sdk/src/gui/portrait_picker.rs` implemented with modal
      thumbnail grid picker window, search filter, refresh, and external image
      import into `assets/portraits/` (completed)
- [x] Shared 3D preview helper extracted to
      `crates/acrux-sdk/src/gui/model_preview.rs` and used by both
      `models_tab.rs` and `characters_tab.rs` (completed)
- [x] `crates/acrux-sdk/src/gui/characters_tab.rs` implemented with HUD portrait
      preview + picker launch, 3D game-model preview, and inline external Lore
      editor (completed)
- [x] `crates/acrux-sdk/src/gui/mod.rs` wired to render `Table::Party` via
      `characters_tab::show` and save dirty lore buffers (completed)
- [x] Unit tests for portrait directory scanning, import path resolution, and
      lore file round-trips passing (completed)

#### 3.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk --all-features` passes with 0 failures.
- `cargo audit --deny warnings` passes with 0 advisories.

---

### Phase 4: Client HUD Portraits, Character Creation Wizard, and Sheet Bio Panel

#### 4.1 Feature Work

Expose HUD portrait images, character sex, alignment, description, and lore in
`acrux-client`:

- **HUD Portrait Strip** (`crates/acrux-client/src/hud/portraits.rs`):
  - Update `rebuild_portraits` (lines 179–263) to accept
    `asset_server: Option<Res<AssetServer>>` (kept `Option` so headless tests
    without `AssetPlugin` continue passing unchanged).
  - Define `PORTRAIT_HEIGHT_PX: f32 = 64.0`.
  - When `member.portrait_path` is `Some(path)` and `asset_server` is
    `Some(server)`:
    - Spawn the portrait frame with `BackgroundColor(Color::srgb(r, g, b))` as
      fallback tint, an inner full-bleed
      `ImageNode::new(server.load(path.clone()))` sized
      `width: Val::Percent(100.0), height: Val::Percent(100.0)`, and an
      absolutely positioned hotkey badge
      (`top: Val::Px(2.0), left: Val::Px(3.0)`) with a translucent dark pill
      background so the key (`F1`–`F6`) remains legible over bright portraits.
  - When `member.portrait_path` is `None` or headless, preserve the existing
    `portrait_color` swatch rendering.
- **Character Creation Wizard** (`crates/acrux-client/src/screens/creation.rs`,
  `draw_build.rs`, `state.rs`):
  - Extend `CreationDraft` with `pub sex: Sex`, `pub description: String`,
    `pub portrait_path: Option<String>`, and `pub model_id: Option<ContentId>`.
  - Extend `CreationEdit` with `SetSex(Sex)`, `SetDescription(String)`,
    `SetPortrait(Option<String>)`, and `SetModel(Option<ContentId>)`.
  - On `CreationStep::Name`:
    - Render selectable buttons for `Sex::Male`, `Sex::Female`, `Sex::Other`.
    - Render a single-line optional `Description` text input (max
      `MAX_DESCRIPTION_CHARS: usize = 140`).
  - On `CreationStep::Confirm`: display Name, Sex, Race, Class, Alignment,
    Description (if non-empty), Attributes, and Feat.
  - Update `CreationDraft::into_command` to populate `sex`, `description`,
    `portrait_path`, and `model_id` on `BuildCommand::CreateCharacter`.
- **Character Sheet Identity and Bio Tab**
  (`crates/acrux-client/src/screens/view_items.rs`, `draw_inventory.rs`,
  `state.rs`, `egui_system.rs`):
  - Add `pub enum CharacterSheetTab { Stats, Bio }` (`#[default] Stats`) to
    `crates/acrux-client/src/screens/state.rs`, stored on `ScreenState`, with
    `ScreenAction::CharacterSheetTab(CharacterSheetTab)` handled in
    `ScreenState::apply`.
  - Extend `SheetSummary` (`view_items.rs`, lines 104–124) with:
    - `pub sex: Sex`
    - `pub alignment: Alignment`
    - `pub description: String`
    - `pub portrait_path: Option<String>`
    - `pub lore: Option<CharacterLore>`
  - Populate these fields in `inventory_view` (`view_items.rs`).
  - Update `draw_inventory` (`draw_inventory.rs`, lines 15–75):
    - Show a compact identity subtitle under the character's name:
      `"{sex} {race} {class} - Level {level} ({alignment})"` plus italicized
      `description` when non-empty.
    - Add a `Stats & Gear` / `Bio` segmented toggle at the top of the sheet
      column.
    - When `CharacterSheetTab::Bio` is active:
      - Display `lore.profile` (`title`, `archetype`, `core_motivation`,
        `combat_style`) in a clean two-column grid when non-empty.
      - Display `lore.backstory` as wrapped multi-paragraph body text (or a
        muted `"No biography recorded."` fallback when `lore` is `None`).

#### 4.2 Integrate Feature

- Wire `ScreenAction::CharacterSheetTab` in `ScreenState::apply`
  (`crates/acrux-client/src/screens/state.rs`) and preserve tab selection
  cleanly when switching party members.
- Verify headless startup verification (`acrux-client --headless-verify`) passes
  with `data/test_campaign` including characters with `portrait_path` and
  `lore_file`.

#### 4.3 Configuration Updates

- No new CLI flags or config keys required; Bevy `AssetPlugin` already resolves
  explicit campaign-relative paths under `--campaign`
  (`crates/acrux-client/src/main.rs`, lines 200–203).

#### 4.4 Testing Requirements

- In `crates/acrux-client/src/hud/tests.rs`:
  - `test_portraits_spawn_fallback_without_asset_server_and_preserve_clicks`
    (ensures existing HUD tests pass with `portrait_path: Some(...)` even
    headlessly).
- In `crates/acrux-client/src/screens/creation.rs`:
  - `test_creation_draft_propagates_sex_alignment_and_description_to_command`.
- In `crates/acrux-client/src/screens/view_items.rs`:
  - `test_inventory_view_populates_identity_alignment_description_and_lore`.
  - `test_equip_status_enforces_character_alignment_restrictions` (table-driven
    over `Good`, `Neutral`, `Evil`).
- In `crates/acrux-client/src/screens/state.rs`:
  - `test_character_sheet_tab_action_switches_between_stats_and_bio`.

#### 4.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `crates/acrux-client/src/hud/portraits.rs` renders `ImageNode` portraits
      with `portrait_color` fallback and legible hotkey overlay (completed)
- [x] `CreationDraft`, `CreationEdit`, `draw_build.rs`, and `state.rs` support
      `sex` and `description` during character creation (completed)
- [x] `SheetSummary`, `view_items.rs`, `draw_inventory.rs`, and `state.rs`
      display `sex`, `alignment`, `description`, and the `Stats` / `Bio` lore
      panel (completed)
- [x] Client unit tests for HUD fallback, creation draft, alignment equip
      preview, and sheet view-model passing (completed)

#### 4.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-client --lib` passes with 0 failures.
- `cargo run -p acrux-client -- --campaign data/test_campaign --headless-verify`
  exits 0.

---

### Phase 5: Live 3D Game-Model Full Portrait on the Client Character Sheet

#### 5.1 Feature Work

Reuse each character's actual 3D game model (and currently equipped items) as
the full-length portrait on the in-game Character Sheet, avoiding the need to
author and maintain separate 2D full-body portrait illustrations:

- Create `crates/acrux-client/src/screens/portrait_studio.rs`:
  - Define constants:
    - `pub const PORTRAIT_STUDIO_LAYER: usize = 31;` (verified unused in
      `acrux-client`)
    - `pub const PORTRAIT_STUDIO_WIDTH: u32 = 384;`
    - `pub const PORTRAIT_STUDIO_HEIGHT: u32 = 512;`
    - `pub const PORTRAIT_STUDIO_ORIGIN: Vec3 = Vec3::new(0.0, -500.0, 0.0);`
      (isolated far beneath gameplay geometry; additionally isolated by
      `RenderLayers::layer(PORTRAIT_STUDIO_LAYER)`)
    - `pub const PORTRAIT_CAMERA_ORDER: isize = -10;`
  - Define `#[derive(Resource)] pub struct PortraitStudioState`:
    - `pub image_handle: Handle<Image>` (offscreen `Bgra8UnormSrgb` render
      target with `RENDER_ATTACHMENT`, `TEXTURE_BINDING`, and `COPY_DST` usages)
    - `pub egui_texture_id: Option<egui::TextureId>`
    - `pub displayed_member: Option<EntityUid>`
    - `pub displayed_model_id: Option<ContentId>`
    - `pub displayed_equipment: BTreeMap<String, ContentId>`
    - `pub yaw_rad: f32` (interactive turntable rotation, default `0.25` rad
      three-quarter hero pose)
    - `pub camera_entity: Option<Entity>`
    - `pub mannequin_entity: Option<Entity>`
  - Pure helper functions (headlessly testable):
    - `studio_camera_transform(origin, yaw_rad, target_height, distance)`
      returning `Transform`.
    - `mannequin_needs_rebuild(state, member, visible_equipment)` returning
      `bool`.
  - Bevy systems registered in `ScreensPlugin`
    (`crates/acrux-client/src/screens/mod.rs`), guarded so headless test apps
    without `RenderPlugin`/`AssetPlugin` skip GPU setup cleanly:
    1. `setup_portrait_studio`: creates the offscreen `Image`, spawns the studio
       `Camera3d` (`RenderTarget::Image`, inactive by default with
       `order: PORTRAIT_CAMERA_ORDER` and dark backdrop clear color
       `srgba(0.08, 0.09, 0.12, 1.0)`, tagged with
       `RenderLayers::layer(PORTRAIT_STUDIO_LAYER)`), and spawns key + rim
       `DirectionalLight` entities on the same layer.
    2. `sync_portrait_studio`:
       - Checks whether `Screen::Inventory` is currently open in `ScreenState`.
       - When closed: sets `camera.is_active = false` so the offscreen pass
         incurs zero GPU cost during gameplay.
       - When open: sets `camera.is_active = true`; reads the currently selected
         party member and `member.visible_equipment(&rules.items)`; if
         `mannequin_needs_rebuild` is true, despawns the old mannequin and
         spawns a fresh preview entity at `PORTRAIT_STUDIO_ORIGIN` using the
         same `attach_model_visual` / `attach_actor_visual` + `AvatarEquipment`
         pipeline used by live party avatars (`procedural_models.rs`,
         `gltf_avatar.rs`), recursively tagging its hierarchy with
         `RenderLayers::layer(PORTRAIT_STUDIO_LAYER)`.
       - Updates the mannequin's `Transform` rotation from `state.yaw_rad` (or
         orbit camera transform).
- Update `crates/acrux-client/src/screens/egui_system.rs`:
  - Register `studio.image_handle` with `contexts.add_image(...)` before opening
    the egui pass, and pass `Option<egui::TextureId>` into `DrawCtx` for
    `draw_inventory`.
  - Increase `default_size(&Screen::Inventory)` (line 45) from `[720.0, 460.0]`
    to `[920.0, 540.0]` to comfortably accommodate the 3-column layout.
- Update `crates/acrux-client/src/screens/draw_inventory.rs`:
  - Switch `layout::columns` from 2 columns to 3 columns (`&[1.0, 1.35, 1.45]`):
    1. **Left column (3D Full Portrait)**: Displays the live 3D render-target
       `egui::Image` scaled to column width preserving the `3:4` aspect ratio,
       supports horizontal pointer drag to spin the character model
       (`ScreenAction::RotatePortrait(f32)`), and shows a `"Reset View"` button.
       When running without a GPU studio texture, falls back gracefully to a
       colored portrait card.
    2. **Center column (Identity, Stats/Equipment or Bio/Lore)**: Existing sheet
       summary + `Stats & Gear` / `Bio` toggle from Phase 4.
    3. **Right column (Backpack)**: Existing backpack items and actions.

#### 5.2 Integrate Feature

- Register `PortraitStudioState` and studio systems in
  `crates/acrux-client/src/screens/mod.rs` (`ScreensPlugin`), running
  `sync_portrait_studio` after `AcruxSet::Sync` and before egui rendering so
  equipment changes made in the inventory immediately update the 3D mannequin on
  the next frame.
- Ensure any newly spawned child meshes (from async `.glb` scene loads or
  equipped socket attachments under the mannequin) inherit
  `RenderLayers::layer(PORTRAIT_STUDIO_LAYER)` via a lightweight propagation
  system (`propagate_portrait_studio_layer`).

#### 5.3 Configuration Updates

- Update `docs/explanation/implementation.md` per `AGENTS.md` Rule 6 with a
  concise summary of all character features added across Phases 1–5.

#### 5.4 Testing Requirements

- In `crates/acrux-client/src/screens/portrait_studio.rs`:
  - `test_mannequin_needs_rebuild_on_member_model_or_equipment_change`
    (table-driven over same member, switched member, changed `model_id`, and
    changed `visible_equipment`).
  - `test_studio_camera_transform_faces_target_at_requested_distance`.
- In `crates/acrux-client/src/screens/state.rs`:
  - `test_rotate_portrait_action_updates_yaw_without_sim_commands`.

#### 5.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `crates/acrux-client/src/screens/portrait_studio.rs` implemented with
      isolated `RenderLayers::layer(31)` camera, offscreen `Image` target,
      lighting, equipment-synced 3D mannequin, and layer propagation (completed)
- [x] `crates/acrux-client/src/screens/egui_system.rs` and
      `crates/acrux-client/src/screens/draw_inventory.rs` upgraded to 3-column
      Character Sheet layout with interactive 3D full-model portrait and
      headless fallback (completed)
- [x] Pure unit tests for mannequin rebuild detection, camera framing, and
      portrait rotation action passing (completed)
- [x] `docs/explanation/implementation.md` updated and passing `markdownlint`
      and `prettier` (completed)

#### 5.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test --workspace --all-features` passes with 0 failures.
- `cargo run -p acrux-client -- --campaign data/test_campaign --headless-verify`
  exits 0.
- Manual visual check: opening Inventory (`I`) shows the live 3D character model
  wearing current equipment, dragging rotates it, equipping/unequipping updates
  the mannequin live, switching to `Bio` shows lore, and the HUD displays the 2D
  portrait image.
