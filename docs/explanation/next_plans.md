# Next Plans

Features we want to add. Items marked done are implemented; the rest are not.

## Camera and movement

- **Rotate the camera with Q and E (done).** Q rotates left and E rotates right,
  so the player can see what the party is getting into. WASD movement stays as
  it is, and R still opens rest. Dragging with the middle mouse button still
  works.
- **Key bindings are configurable per campaign (done).** The campaign's key map
  is part of the campaign metadata and is saved to disk with the campaign. It
  includes the two rotation keys and the combat keys for dash, disengage, end
  turn, and flee. The keys no longer live in the `controls` section of
  `config.ron`.

COMPLETE

## Bodies

- **Bodies stay after a fight (done).** Slain monsters remain where they fell,
  held on the last frame of the death clip so they look dead. Bodies are
  remembered across area visits and saves.
- **Bodies can be searched for loot (done).** The party can search a body and
  take what it carries.
- **Searchable loot is a campaign setting (done).** Each campaign chooses in its
  configuration whether loot is searched for on bodies or goes to the party when
  the fight is won.

## Characters file

Do this before the SDK navigation work, because the Characters tab edits this
file.

- **Rename `party.ron` to `characters.ron` (done).** The file lists every
  character the campaign has, not only the party, so the name should say so. The
  game, the campaign builder, the scaffold for new campaigns, the validator, and
  the test campaign all use the new name.
- **One list with an "in party" flag (done).** Today the file has a `members`
  list (the starting party) and a separate `recruits` list. Replace both with
  one `characters` list where each character has `in_party`. Those marked in
  party, in file order, are the starting party and the first is the Lead
  Character. The rest are recruitable. `starting_gold` and `starting_gems` stay
  in the file.
- **Old files (done).** A campaign that still has `party.ron` is converted when
  it is loaded.

COMPLETE

## SDK navigation

Most of the campaign builder is consistent and feels clean, so leave the other
tabs alone. Only the Party and Stronghold tabs break the convention: each is one
long form instead of two columns.

- **Characters tab (done).** Rename the Party tab to Characters. List every
  available character in the left column and edit the selected one in the right.
  Each character has an "in party" check box that puts them in the starting
  party, as on the Antares characters tab. The others are recruitable: the
  player meets them in the world, and the party is managed at inns.
- **Stronghold tab (done).** Use the same two-column layout as the other tabs: a
  list on the left and the selected item on the right.

## Pause menu

- **Exit game button (done).** The Esc menu can save and load but cannot quit
  the game. Ask for confirmation before quitting.
- **Audio settings (done).** The player can set master, music, ambient, effects,
  and interface volume from the Esc menu, and the choice is remembered. The
  campaign's `config.ron` sets the starting volumes.
- **Display settings (done).** The player can choose fullscreen or windowed, the
  window size, and the interface scale, and the choice is remembered.
- **Controls screen (done).** List what each key does and let the player change
  it in game. A new game starts with the campaign's key map. The player's
  changes are stored in the save game, and loading that save restores them. They
  never change the campaign on disk.
- **Pause stops time (done).** Game time, movement, and combat hold still while
  the pause menu is open.
- **Main menu button (done).** The pause menu can return to the title screen.

## Time system

- **Time system (done).** Similar to Antares: a calendar with years and months,
  a campaign-set clock speed, and the date on the HUD.
- **Clock seconds (done).** `GameTime` gains a `second` (0 to 59, default 0 so
  old saves load). The clock runs in seconds: the real-time rate
  (`minutes_per_second`) is converted to game seconds, and conditions and spell
  durations still count down on whole minutes crossed. The HUD keeps showing
  minutes, because seconds would change every frame.
- **Month names (done).** The calendar can list a name for each month
  (`month_names` in `rules.time.calendar`). When the list is empty the HUD shows
  `M2`; when it is set it shows the name, for example `Y1 Frostfall D3 07:05`.
  The validator requires the list to be empty or to have exactly
  `months_per_year` names. `Calendar` stops being `Copy`, because it owns the
  names.
- **Combat rounds cost time (done).** Each combat round that begins spends
  `combat_seconds_per_round` game seconds (default 6, the usual tabletop round).
  The real-time clock is stopped during combat today, so a long fight used to
  cost nothing. Setting it to 0 keeps the old behavior.
- **Travel costs time (done).** Walking already moves the clock at the real-time
  rate. Crossing from one area to another now also spends `travel_minutes`
  (default 10; 0 turns it off). The first area of a new game and loading a save
  cost nothing. Conditions and spell durations count down for the time spent,
  and the stronghold and shops see the new day if midnight is passed.
- **Both are settings (done).** `combat_seconds_per_round` and `travel_minutes`
  sit beside `minutes_per_second` in `rules.time`, and the builder edits them.

COMPLETE

## Stat and level rules

We want the engine to support as many tabletop variants as it can, so the
numbers that are fixed in code today become campaign settings. They live in a
`rules` section of `campaign.ron`, and every default matches today's behavior,
so existing campaigns play the same. The stat names stay the Might and Magic
ones (Might, Intellect, Personality, Endurance, Speed, Accuracy, Luck) and are
not renamed to the Dungeons and Dragons names.

### Stats

- **Stat limits (done).** The campaign sets the smallest and largest value an
  attribute can have and the default for a new character. The default range is 0
  to 255 with a default of 10. Racial modifiers, buffs, debuffs, and level-up
  changes stay inside the range.
- **Stat modifier formula (done).** The modifier is
  `floor((value - base) / divisor)`. The default base is 10 and the default
  divisor is 2, which is the formula used today. A divisor of 0 means stats give
  no modifier. This covers games that use the raw value or no bonus at all.
- **Validation (done).** The validator warns when a character's authored stats
  fall outside the campaign's range.

### Leveling

- **Starting level (done).** New characters begin at the campaign's starting
  level (default 1). Hit points and spell points are worked out for that level.
- **Maximum level (done).** The campaign sets the highest level (default 200).
- **Level-up mode (done).** The campaign chooses automatic level-ups or an NPC
  trainer, and sets the trainer's base cost.
- **Experience curve (done).** The fallback curve for classes with no table in
  `levels.ron` uses the campaign's base experience and multiplier (defaults 1000
  and 1.5). A class table still wins.
- **Hit points per level (done).** The campaign chooses whether a level-up rolls
  the hit die, takes the average, or takes the maximum, and whether the
  Endurance modifier is added (default: roll, with the modifier).
- **Builder (done).** The campaign builder edits all of this on the Metadata
  tab.

## Main menu and saving

- **Main menu (done).** A title screen with New Game, Load, and Quit. It used to
  start directly in the world.
- **New Game starts over (done).** New Game used to only close the title. It now
  puts the game back to its opening state, so it also works after returning to
  the title from play, where the first button resumes the game in progress. It
  is refused during combat.
- **Autosave and quicksave (done).** Save automatically when entering an area,
  and let the player save and load with one key each, so a defeat does not cost
  much progress.

## Combat

- **Advance after Character 0 HP (done)** During combat a character during its
  turn was reduced to 0 hit points, fell, and now I cannot move to the next
  character to continue the battle

## Grass

The outdoor meadow in the test campaign currently reads like a washed-out desert
with stray blades of grass, making passable ground and steep cliffs hard to tell
apart. We will keep zero new rendering dependencies and upgrade the native Bevy
0.20 WESL terrain and grass pipelines:

- **Terrain contrast and passability readability (done).** Sharpen biome splat
  scoring so flat meadow, dirt roads, shore sand, and granite cliffs separate
  cleanly instead of averaging into beige. Resolve the cliff rock layer
  dynamically instead of hardcoding layer 1, align the cliff slope transition
  with `NavConfig::max_slope_deg` (42 deg), convert authored sRGB colors to
  linear albedo, remove the duplicate `meadow_sun` directional light in
  `outdoor_meadow.ron`, boost triplanar detail contrast, and shade impassable
  slopes on the outdoor minimap.
- **Dense native WESL grass fields (done).** Replace the single scattered blade
  mesh with a dense curved multi-blade grass patch mesh (deep root ambient
  occlusion to sunlit tips), fix the per-frame CPU clone and GPU buffer
  re-upload bug in `GrassInstancingPlugin`, scale chunk density with distance
  LOD and stratified grid coverage while keeping roads, pads, water, and steep
  slopes clear, and upgrade `grass_instanced.wgsl` with sRGB-to-linear tinting,
  world-noise color variation, rolling wind gusts, distance fade, and
  party-position trampling.

## Trees

We will use **Pattern A**: a shared, genre-agnostic, pure-Rust procedural object
codebase where the engine defines generalized object categories (`Tree`,
`Shrub`, `Boulder`, `Building`, `Grass`) and each campaign configures their
traits directly in `models.ron` and `areas/*.ron` (no extra catalog file, with
optional `.glb` overrides per model entry, zero new rendering dependencies, and
`data/test_campaign` remaining the single example campaign so repo size stays
small and we avoid duplicate campaign maintenance):

- **Generalized procedural specs + `.glb` overrides (done).** Extend
  `ModelAssetDef` in `models.ron` with `procedural: Option<ProceduralModelSpec>`
  using setting-neutral geometric traits (so campaigns can author Tolkien
  fantasy, Herbert/Dune, Sci-Fi, Wild West, or Modern Earth without hardcoded
  genre enums), while non-empty `glb_path` always overrides `procedural`.
  Replace `StrongholdKind` with a campaign-authored `ContentId` (deferring
  stronghold `StaffRole` customization as a follow-up). Build a shared Bevy-free
  procedural mesh builder (multi-material geometry, UVs, normals, vertex AO, and
  cached seed-variant pools + LODs) that `acrux-client` renders natively while
  `headless_app` keeps identical deterministic `ColliderSpec` and `Occluder`
  components.
- **Weighted scatter variants (done).** Replace `ScatterRule::model_id` in
  `acrux-domain` and `acrux-terrain` with required `variants`
  (`Vec<ScatterVariant>`) plus deterministic per-instance variant indices,
  enabling mixed trees, shrubs, and boulders (procedural or `.glb`) per biome
  rule.
- **High-craft procedural trees, flora, and grass (done).** Avoid Antares's
  primitive cone/sphere silhouettes by generating organic tapered spline trunks
  with root flare, multi-level branching (fork radius conservation), gnarled
  bare skeletal dead trees, dense clustered leaf cards with radial normal
  smoothing and interior crown ambient occlusion, procedural bark/leaf shading,
  and a native Bevy 0.20 WESL foliage wind shader driven by dedicated required
  `WindConfig`, `GrassConfig` (with selectable `GroundcoverShape` traits), and
  `TreeConfig` sections sharing `wind_common.wesl` (used by grass, trees, and
  future flags/cloaks). Convert `test_campaign`'s outdoor meadow scatter props
  to procedural oak, pine, birch, dead tree, shrub, and boulder models (keeping
  only minimal `.glb` test fixtures).

## Buildings

Outdoor buildings will share the same **Pattern A** genre-agnostic procedural
object codebase and `ModelAssetDef` pipeline as trees, with optional `.glb`
overrides whenever custom architectural models are preferred:

- **Generalized building traits and `BuildingConfig` (done).** Add required
  `BuildingConfig` on `OutdoorGeneratorConfig` (mirroring `GrassConfig` and
  `TreeConfig`) plus `ProceduralModelSpec::Building` in `models.ron` built from
  setting-neutral architectural traits (`massing`, `roof_style`, `wall_trim`,
  surface palettes, roughness/metallic, window emissive) using the same
  multi-material mesh builder, deterministic `ColliderSpec`/`Occluder`
  derivation, and `acrux-sdk` authoring/validation as trees.
- **Seamless campaign overrides (done).** Placed structures and stronghold tiers
  continue referencing `model_id` in `models.ron`, so any outdoor building can
  start procedural to keep campaigns compact and be swapped for a custom `.glb`
  without changing area layouts.
- **Stronghold staff follow-up (deferred).** Keep the Stronghold concept and
  allow minimal setting customization (`kind: ContentId` now; customizable
  `StaffRole` labels/titles deferred to a follow-up task).

## Faction System

We need a faction system like Antares.

## Dialogue System

In Antares we have a full dialogue system for talking to NPCs. In Acrux how do
we handle the dialogues for NPCs.

## NPC Combat

## Bugs

- **Unused `workspace.package` fields (`authors`, `repository`) in `Cargo.toml`
  (done).** Inherited `authors.workspace = true` and
  `repository.workspace = true` across all workspace member crates so
  `cargo::unused_workspace_package_fields` is resolved without dropping package
  metadata.

- (done) Heal spell does not let you select a character in combat and only lets
  you select a monster. A player should be able to cast heal in combat and
  select someone in the party to heal.

- **Linker warning `__eh_frame section too large` on `acrux-client` (done).**
  Apple `ld` warns when the Bevy client binary exceeds 16MB of unwind data. It
  only affects exception-handling performance, which Rust code does not rely on,
  so `linker_messages = "allow"` was added to `[workspace.lints.rust]`.

- Starting a freash acrux-client at the opening screen Title and New Game are
  not centered in the window they are cut off
- Grass disappears as characters step on it.

- (done) Iron Sword and other weapons are embeded in the arm of the actor when
  not equiped.
- (done) Gleric Robes and Mage Robes sleeves cover the hands of the actors
- (done) Gloves are not displayed when equiped
- (done) Belts are not displayed when equiped

- (done) None of the armor, boots, gloves, are form fitting. They all look like
  sacks of potatoes. They should fit the actor almost like a second skin

- Use arrow keys for camera forward, backward, rotate left and right.

- Steel plate pauldrons are ridicualously large on Sir Roland but are appropriate on the humanoid male stout

- Auto Journal and Automap
- Fog of War

- Barrelmancy
