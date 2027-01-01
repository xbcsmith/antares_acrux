# NPC Combat Trigger Implementation Plan

## Overview

**Prerequisite**: Execute this plan **after**
[dialogue_sdk_and_campaign_implementation_plan.md](dialogue_sdk_and_campaign_implementation_plan.md)
is complete. Phase 4 (SDK NPC Combat Configuration Panel) and Phase 5
(`data/test_campaign` showcase) build directly on `dialogue_ops.rs`,
`npcs_tab.rs`, and the wired `wayfarer` NPC dialogue introduced by the dialogue
plan.

This plan ports Antares's flag-triggered NPC-to-combat switch and peaceful NPC
removal system into Acrux's authoritative simulation architecture, adding boss
no-flee enforcement, optional support monsters, and full SDK configuration:

1. **Domain Data Model (`NpcCombatSwitch`, `CombatEventType`,
   `suppress_flag`)**: Data-driven combat trigger configuration (`trigger_flag`,
   `monster_id`, `support_monsters`, `defeat_flag`, `combat_type`) and peaceful
   removal (`suppress_flag`) on `NpcDefinition` in `acrux-domain`.
2. **Authoritative Simulation Swap, Support Spawning, Boss No-Flee, and Defeat
   Flag**: Deterministic flag monitoring inside `acrux-sim::Simulation::step`
   that despawns the NPC, spawns the primary `monster_id` plus any
   `support_monsters` on navmesh-projected flanking positions, starts tactical
   combat, forbids `CombatCommand::Flee` when `combat_type == Boss`, and writes
   `defeat_flag` to `Flags` on `CombatOutcome::Victory` (automatically advancing
   `CustomFlag` quest objectives).
3. **Client Area-Load Spawn Guard, Boss HUD Hint, and Live Visual Sync**:
   Suppresses spawning any area NPC whose `suppress_flag`,
   `combat_switch.trigger_flag`, or `combat_switch.defeat_flag` is already set
   on area entry or save/load reload, hides/disables the flee hint during boss
   fights, and reuses existing `ScriptNotice::ActorDespawned` / `ActorSpawned`
   visual handlers for live mid-area swaps.
4. **SDK Schema, Validation, and NPC Combat Trigger UI**: Exposes
   `combat_switch` (including `support_monsters`) and `suppress_flag` in
   `schema/story.rs`, validates all monster references and flag integrity in
   `validation_rules.rs`, and adds a Combat Trigger configuration panel with a
   one-click `"Add Combat Branch to Dialogue"` helper in `npcs_tab.rs`.
5. **Test Campaign Showcase and End-to-End Verification**: Configures a live
   combat-or-peaceful encounter with support monsters on `wayfarer` in
   `data/test_campaign/` so combat swap, support spawning, `defeat_flag`, boss
   no-flee, and peaceful removal (`suppress_flag`) are playable and
   regression-tested end-to-end.

## Current State Analysis

### Existing Infrastructure

| Subsystem                                      | File(s) & Line References                                                                                                                                                                 | Current Capabilities                                                                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Domain NPC & flags                             | `crates/acrux-domain/src/npc.rs` (lines 114–152), `crates/acrux-domain/src/quest.rs`                                                                                                      | `NpcDefinition` holds `id`, `name`, `description`, `model_id`, `dialogue_id`, `quest_ids`, `faction`, `features`, `stock_template`, `service_catalog`, `economy`, `training_fee_base`, `scripts`. Global `Flags` (`get`/`set`) is owned by `Simulation` (`economy.flags`) and serialized in `SaveGame` (`crates/acrux-sim/src/save_game.rs`, line 254). |
| Simulation step & dialogue flags               | `crates/acrux-sim/src/simulation.rs` (lines 620–626), `crates/acrux-sim/src/dialogue/mod.rs` (lines 68, 154–156), `crates/acrux-sim/src/scripting/apply.rs` (lines 231–292, 376–390, 500) | `DialogueAction::SetFlag` sets `self.economy.flags`; `self.dialogue.npc_defs` maps live NPC `EntityUid`s to `NpcDefinition` IDs; `apply.rs` already implements actor spawn/despawn (`ScriptNotice::ActorSpawned` / `ActorDespawned`) and `start_combat`.                                                                                                |
| Simulation combat flee & finish                | `crates/acrux-sim/src/combat/mod.rs` (lines 49–76, 343), `crates/acrux-sim/src/combat/movement.rs` (lines 233–258), `crates/acrux-sim/src/combat/finish.rs` (lines 46–88)                 | `Encounter` tracks participants, round, and initiative; `cmd_flee` currently allows fleeing from every encounter; `Simulation::finish` awards loot, marks defeated monsters, leaves searchable bodies, and emits `CombatEvent::Ended`.                                                                                                                  |
| Client actor spawn, combat HUD, & live notices | `crates/acrux-client/src/party.rs` (lines 382–434, 547–646), `crates/acrux-client/src/combat/hud.rs` (line 414)                                                                           | `spawn_party` already suppresses defeated monsters via the `buried` list on area entry/reload; `apply_script_notices` spawns/despawns 3D actor visuals on `ActorSpawned`/`ActorDespawned`; combat HUD always displays `B Flee`.                                                                                                                         |
| SDK NPC schema, validation, & tab              | `crates/acrux-sdk/src/editor/schema/story.rs` (lines 415–430), `crates/acrux-sdk/src/validation_rules.rs` (lines 400–425), `crates/acrux-sdk/src/gui/npcs_tab.rs` (from dialogue plan)    | `NPC_RECORD` edits `NpcDefinition`; `validate_npcs` checks cross-references; `npcs_tab.rs` provides the right-hand NPC inspector panel.                                                                                                                                                                                                                 |

### Identified Issues

1. **No combat-trigger, support-monster, or spawn-suppression fields on
   `NpcDefinition`**: Authors cannot declare that an NPC turns hostile into a
   primary monster plus support escorts on a flag, or departs permanently on a
   peaceful-resolution flag.
2. **No simulation flag monitor for NPC swaps**: Setting a flag in dialogue or a
   script cannot automatically despawn an NPC, spawn its monster counterpart and
   support monsters, and begin tactical combat without custom Rhai scripts.
3. **No boss no-flee or encounter-level `defeat_flag`**: `cmd_flee`
   (`crates/acrux-sim/src/combat/movement.rs`, lines 233–258) permits fleeing
   from boss fights, and `Simulation::finish`
   (`crates/acrux-sim/src/combat/finish.rs`, lines 46–88) does not record a
   post-victory story flag for combat-switch encounters.
4. **No NPC spawn guard on area entry/reload**:
   `crates/acrux-client/src/party.rs` (lines 383–402) suppresses defeated
   monsters (`fallen`) on area load but has no check for flag-suppressed or
   combat-switched NPCs, so a defeated or departed NPC would reappear on reload.
5. **No SDK configuration or validation for NPC combat switches**: Authors have
   no schema fields, monster/support-monster validation, or one-click dialogue
   combat-branch helper in `acrux-sdk`.

## Implementation Phases

### Phase 1: Domain Model — `CombatEventType`, `NpcCombatSwitch`, and `suppress_flag`

#### 1.1 Foundation Work

Add the domain types and constants in `crates/acrux-domain/src/npc.rs`:

- Define `pub const MAX_SUPPORT_MONSTERS: usize = 8;` (maximum support monsters
  spawned alongside an NPC combat-switch boss/leader).
- Define `pub enum CombatEventType` deriving `Debug`, `Clone`, `Copy`,
  `PartialEq`, `Eq`, `Default`, `Serialize`, and `Deserialize`:
  - `#[default] Normal` — standard tactical encounter (flee allowed).
  - `Boss` — major boss encounter (flee disallowed).
  - `Ambush` — surprise encounter (flee allowed).
  - `Scripted` — story-driven encounter (flee allowed).
  - Add `pub const fn allows_flee(self) -> bool` returning
    `!matches!(self, Self::Boss)`.
- Define `pub struct NpcCombatSwitch` deriving `Debug`, `Clone`, `PartialEq`,
  `Eq`, `Serialize`, and `Deserialize`:
  - `pub trigger_flag: String` — `Flags` key whose `true` value activates the
    NPC-to-monster swap (e.g. `"wayfarer_combat_triggered"`).
  - `pub monster_id: ContentId` — primary monster entry in `monsters.ron`
    spawned at the NPC's exact position.
  - `#[serde(default)] pub support_monsters: Vec<ContentId>` — optional list of
    additional monster entries in `monsters.ron` (up to `MAX_SUPPORT_MONSTERS`)
    spawned in flanking positions around the primary monster when provoked.
  - `#[serde(default)] pub defeat_flag: Option<String>` — optional `Flags` key
    automatically set to `true` when the party wins the encounter.
  - `#[serde(default)] pub combat_type: CombatEventType` — encounter category,
    defaulting to `CombatEventType::Normal`.
- Extend `NpcDefinition` (`crates/acrux-domain/src/npc.rs`, lines 114–152) with
  two optional fields using `#[serde(default)]`:
  - `pub combat_switch: Option<NpcCombatSwitch>`
  - `pub suppress_flag: Option<String>`

#### 1.2 Add Foundation Functionality

- Add helper method on `NpcDefinition` in `crates/acrux-domain/src/npc.rs`:
  - `pub fn is_suppressed(&self, is_flag_set: impl Fn(&str) -> bool) -> bool`:
    returns `true` when any of the following holds:
    1. `self.suppress_flag` is `Some(flag)` and `is_flag_set(flag)` is `true`.
    2. `self.combat_switch` is `Some(sw)` and `is_flag_set(&sw.trigger_flag)` is
       `true`.
    3. `self.combat_switch` is `Some(sw)` and `sw.defeat_flag` is `Some(flag)`
       and `is_flag_set(flag)` is `true`.

#### 1.3 Integrate Foundation Work

- Export `CombatEventType`, `NpcCombatSwitch`, and `MAX_SUPPORT_MONSTERS` from
  `crates/acrux-domain/src/npc.rs`.
- Add `///` doc comments with runnable doctests on `CombatEventType`,
  `CombatEventType::allows_flee`, `NpcCombatSwitch`, and
  `NpcDefinition::is_suppressed`.

#### 1.4 Testing Requirements

- In `crates/acrux-domain/src/npc.rs`:
  - `test_npc_combat_switch_ron_round_trip_and_defaults` (table-driven: minimal
    NPC without `combat_switch`/`suppress_flag`, minimal `combat_switch`
    defaulting `support_monsters` to empty, `combat_type` to `Normal`, and
    `defeat_flag` to `None`, and full Boss `combat_switch` with multiple
    `support_monsters` + `suppress_flag`).
  - `test_combat_event_type_allows_flee_blocks_boss_only` (table-driven over
    `Normal`, `Boss`, `Ambush`, `Scripted`).
  - `test_npc_is_suppressed_with_various_flag_combinations_returns_expected`
    (table-driven over no flags, `suppress_flag`, `trigger_flag`, `defeat_flag`,
    and unrelated flags).

#### 1.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `MAX_SUPPORT_MONSTERS`, `CombatEventType` (with `allows_flee`), and
      `NpcCombatSwitch` (with `support_monsters`) defined with `///` docs and
      runnable doctests in `crates/acrux-domain/src/npc.rs` (completed)
- [x] `combat_switch: Option<NpcCombatSwitch>` and
      `suppress_flag: Option<String>` added to `NpcDefinition` along with
      `NpcDefinition::is_suppressed` (completed)
- [x] Table-driven unit tests for RON round-trip, flee policy, and suppression
      logic passing (completed)

#### 1.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-domain --lib` passes with 0 failures.

---

### Phase 2: Authoritative Simulation — NPC Swap, Support Monsters, Boss No-Flee, and Defeat Flag

#### 2.1 Feature Work

Implement the full NPC-to-monster swap, support-monster placement, boss no-flee
enforcement, and post-combat defeat flag inside `acrux-sim`:

- In `crates/acrux-sim/src/combat/mod.rs` (lines 49–56):
  - Extend `Encounter` with:
    - `pub(crate) defeat_flag: Option<String>`
    - `pub(crate) combat_type: CombatEventType`
  - Initialize both to `None` / `CombatEventType::Normal` in normal encounters
    (`cmd_start`).
  - Add public query `Simulation::can_flee(&self) -> bool` returning
    `self.combat.encounter.as_ref().is_some_and(|e| e.combat_type.allows_flee())`.
- In `crates/acrux-sim/src/combat/movement.rs` (`cmd_flee`, lines 233–258):
  - Before spending `ActionCost::Action`, check `if !self.can_flee()` and return
    `Err("cannot flee from a boss encounter".to_string())`, so the player keeps
    their Action and receives a clear rejection reason.
- In `crates/acrux-sim/src/combat/finish.rs` (lines 46–88):
  - Inside `Simulation::finish`, when `outcome == CombatOutcome::Victory`:
    - If `encounter.defeat_flag` is `Some(flag)`, call
      `self.economy.flags.set(&flag, true)`.
    - Because `Simulation::step` runs `self.update_quests(...)` after combat
      commands (`crates/acrux-sim/src/simulation.rs`, line 625), any active
      quest with `QuestObjective::CustomFlag { flag, value: true }` advances
      automatically on the same step.
  - On `CombatOutcome::Defeat` or `CombatOutcome::Fled`, do not set
    `defeat_flag`.
- Create `crates/acrux-sim/src/combat/npc_switch.rs` (included from
  `crates/acrux-sim/src/combat/mod.rs`):
  - Define `pub const SUPPORT_SPAWN_RADIUS_M: f32 = 2.2;` (nominal flanking ring
    radius around the primary monster).
  - Add pure positioning helper
    `support_spawn_positions(center, yaw_rad, count, world)` returning
    `Vec<WorldPos>`: distributes `count` support monsters evenly on a flanking
    arc behind/beside `center` relative to `yaw_rad` at
    `SUPPORT_SPAWN_RADIUS_M`, projecting each candidate onto the navmesh via
    `world.project_to_nav(candidate).unwrap_or(center)` so support monsters
    never spawn inside walls or geometry.
  - Add
    `Simulation::should_suppress_npc(&self, definition_id: &ContentId) -> bool`:
    looks up `self.rules.npcs.get(definition_id)` and returns
    `npc.is_suppressed(|f| self.economy.flags.get(f))`.
  - Add `Simulation::despawn_npc_entity` (taking `uid` and `events`): removes
    `uid` from `self.actors`, `self.interactables`, `self.dialogue.npc_defs`,
    `self.orders`, `self.velocities`, and `self.scripts`, and pushes
    `GameEvent::Script(ScriptNotice::ActorDespawned { uid })`.
  - Add `Simulation::spawn_combat_monster` (taking `monster_id`, `position`,
    `yaw_rad`, `events`) returning `Result<EntityUid, String>`: validates
    `self.rules.monsters.get(monster_id)`, registers the interactable and actor,
    calls `bind_monster`, and emits `ScriptNotice::ActorSpawned`.
  - Add `Simulation::process_npc_combat_switches` (taking `world` and `events`):
    1. Guard: return immediately if `self.dialogue_active()` or
       `self.combat_active()` or `self.party.is_none()`.
    2. Snapshot bound NPC actors from `self.dialogue.npc_defs` (ordered by
       `EntityUid` for determinism).
    3. **Peaceful removal pass**: for any live NPC whose `suppress_flag` is
       `Some(flag)` and `self.economy.flags.get(flag)` is `true` (and whose
       `combat_switch.trigger_flag` is not firing): call
       `self.despawn_npc_entity(npc_uid, events)`.
    4. **Combat switch pass** (at most one combat start per step): find the
       first live NPC whose `combat_switch` is `Some(sw)` where
       `self.economy.flags.get(&sw.trigger_flag)` is `true` and
       `sw.defeat_flag.as_deref().is_none_or(|f| !self.economy.flags.get(f))`:
       - Verify `self.rules.monsters.get(&sw.monster_id)` exists (if missing,
         emit `ScriptNotice::Failed` diagnostic and skip cleanly without
         panicking).
       - Capture the NPC's `(position, yaw_rad)`.
       - Call `self.despawn_npc_entity(npc_uid, events)`.
       - Spawn the primary monster via `spawn_combat_monster` at
         `(position, yaw_rad)` and collect its `EntityUid` into `hostiles`.
       - Compute flanking positions via `support_spawn_positions` for
         `sw.support_monsters` (capped at `MAX_SUPPORT_MONSTERS`), spawn each
         valid support monster facing `yaw_rad`, and append each `EntityUid` to
         `hostiles` (emitting `ScriptNotice::Failed` for any unknown support ID
         without aborting the primary fight).
       - Start combat via `self.cmd_start(world, &hostiles, &mut out)`.
       - Set `encounter.defeat_flag = sw.defeat_flag.clone()` and
         `encounter.combat_type = sw.combat_type` on the newly started
         `Encounter`.
       - Flush combat events via `self.finish_combat_events(out, events)` and
         break.

#### 2.2 Integrate Feature

- In `crates/acrux-sim/src/simulation.rs` (lines 620–626):
  - Call `self.process_npc_combat_switches(world, &mut events);` right after
    `self.dispatch_scripts(...)` and before `self.update_quests(...)`.
  - Ordering guarantee: when a dialogue choice runs `SetFlag` and ends the
    dialogue (`target: None`), `dialogue_active()` becomes `false` inside
    `handle_dialogue`, so `process_npc_combat_switches` triggers on that exact
    step. When `trigger_flag` is set on a non-terminal node, it waits until the
    dialogue closes before starting combat.

#### 2.3 Configuration Updates

- None required; `Flags` already persists across save/load in
  `crates/acrux-sim/src/save_game.rs` (line 254).

#### 2.4 Testing Requirements

- In `crates/acrux-sim/src/combat/npc_switch.rs` (or `combat/tests.rs`):
  - `test_npc_combat_switch_spawns_primary_and_support_monsters_into_one_encounter`
    (verifies `ActorDespawned` for NPC, `ActorSpawned` for primary + all support
    monsters at distinct navmesh-projected positions, and all hostiles present
    in `Encounter::participants`).
  - `test_boss_combat_switch_rejects_flee_without_spending_action` (verifies
    `CombatCommand::Flee` returns rejected on `Boss` encounters and leaves
    `Action` unspent, while `Normal` encounters still permit flee).
  - `test_npc_combat_switch_waits_until_dialogue_ends_before_starting_combat`.
  - `test_npc_combat_switch_victory_sets_defeat_flag_and_advances_quest`
    (verifies victory after defeating primary + support monsters sets
    `defeat_flag` and completes a `CustomFlag` quest stage; fleeing a `Normal`
    fight does not set `defeat_flag`).
  - `test_npc_suppress_flag_despawns_npc_without_starting_combat`.

#### 2.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `Encounter` extended with `defeat_flag` and `combat_type` in
      `crates/acrux-sim/src/combat/mod.rs`, `Simulation::can_flee` added, and
      `cmd_flee` updated in `combat/movement.rs` to block fleeing `Boss`
      encounters (completed)
- [x] `Simulation::finish` updated in `crates/acrux-sim/src/combat/finish.rs` to
      set `defeat_flag` on victory (completed)
- [x] `crates/acrux-sim/src/combat/npc_switch.rs` implemented with
      `support_spawn_positions`, `should_suppress_npc`, `despawn_npc_entity`,
      `spawn_combat_monster`, and `process_npc_combat_switches` (completed)
- [x] `Simulation::step` wired to run `process_npc_combat_switches` in
      `crates/acrux-sim/src/simulation.rs` (completed)
- [x] Simulation unit tests covering support-monster spawning, boss no-flee,
      dialogue handoff, victory `defeat_flag`, and peaceful `suppress_flag`
      passing (completed)

#### 2.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sim --lib` passes with 0 failures.

---

### Phase 3: Client Spawn Guard, Boss HUD Hint, and Live Visual Swap Integration

#### 3.1 Feature Work

Prevent defeated or peacefully departed NPCs from respawning on area entry or
save/load reload, preserve facing on live spawns, and reflect boss no-flee in
the combat HUD:

- In `crates/acrux-client/src/party.rs` (lines 383–402, inside `spawn_party`):
  - Right after checking `if fallen.contains(&&def.id)`, add the NPC spawn
    guard:
    - When `def.kind == ActorKind::Npc` and `def.definition_id` is
      `Some(npc_id)` and `session.0.should_suppress_npc(npc_id)` is `true`: log
      at `debug!` level, push `entity` to `buried`, and `continue` (reusing the
      existing `buried` despawn loop on lines 431–433).
- In `crates/acrux-client/src/party.rs` (`apply_script_notices`, lines 572–640):
  - When handling `ScriptNotice::ActorSpawned { uid, definition_id, position }`:
    copy the simulated actor's `yaw_rad` (from `session.0.actor(*uid)`) onto
    `spawn.yaw_deg` instead of hardcoded `0.0` (line 601), so the primary
    monster and all support monsters face the exact direction configured by the
    simulation.
  - When handling `ScriptNotice::ActorDespawned { uid }`: also remove `*uid`
    from `ScreenTargets::npcs` (`crates/acrux-client/src/screens/systems.rs`,
    line 144) so stale NPC entries do not accumulate across swaps.
- In `crates/acrux-client/src/combat/hud.rs` (line 414):
  - Check `session.0.can_flee()`: when `false` (Boss encounter), render
    `"Boss - No Flee"` in place of `"B Flee"` on the combat action bar so the
    player has immediate visual clarity.

#### 3.2 Integrate Feature

- Verify `apply_script_notices` spawns both the primary monster and every
  support monster with `InteractableEntity { kind: InteractableKind::Monster }`
  so tactical combat targeting, hover tooltips, initiative ribbon, and attack
  animations work identically to authored area monsters.

#### 3.3 Configuration Updates

- None required.

#### 3.4 Testing Requirements

- In `crates/acrux-client/tests/dialogue_integration.rs` (or a focused client
  integration test):
  - `test_area_reload_suppresses_npc_when_trigger_or_suppress_flag_set`
    (verifies headless Bevy app buries/despawns a combat-switched or
    peacefully-suppressed NPC on area spawn while keeping unaffected NPCs
    alive).

#### 3.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] NPC spawn guard added to `spawn_party` in
      `crates/acrux-client/src/party.rs` (completed)
- [x] `apply_script_notices` preserves spawned actor yaw and cleans
      `ScreenTargets::npcs` on `ActorDespawned` (completed)
- [x] Combat HUD action bar updated in `crates/acrux-client/src/combat/hud.rs`
      to show `"Boss - No Flee"` when `!session.0.can_flee()` (completed)
- [x] Client integration test verifying reload suppression passes (completed)

#### 3.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-client` passes with 0 failures.

---

### Phase 4: SDK Schema, Validation, and NPC Combat Trigger Configuration UI

#### 4.1 Feature Work

Make NPC combat switches (including `support_monsters` and boss `combat_type`)
and peaceful suppression first-class, validated, and easy to configure in
`acrux-sdk` (extending `npcs_tab.rs` and `dialogue_ops.rs` from the dialogue
plan):

- **SDK Schema** (`crates/acrux-sdk/src/editor/schema/story.rs`, lines 415–430):
  - Add `COMBAT_EVENT_TYPE` (`Shape::Choice` over `"Normal"`, `"Boss"`,
    `"Ambush"`, `"Scripted"`).
  - Add `MONSTERS` (`Shape::List(&MONSTER)`).
  - Add `NPC_COMBAT_SWITCH` (`Shape::Struct` with `trigger_flag`, `monster_id`,
    `support_monsters`, `defeat_flag`, and `combat_type`).
  - Add `OPT_NPC_COMBAT_SWITCH` (`Shape::Optional(&NPC_COMBAT_SWITCH)`).
  - Add `("combat_switch", &OPT_NPC_COMBAT_SWITCH)` and
    `("suppress_flag", &OPT_TEXT)` to `NPC_RECORD`.
- **SDK Validation** (`crates/acrux-sdk/src/validation_error.rs` and
  `crates/acrux-sdk/src/validation_rules.rs`, lines 400–425):
  - Add validation findings:
    - `InvalidNpcCombatSwitch { npc_id: ContentId, reason: String }` (`Error`
      for empty `trigger_flag`, empty `defeat_flag`, empty `suppress_flag`, or
      `support_monsters.len() > MAX_SUPPORT_MONSTERS`).
    - `UntriggeredNpcCombatSwitch` (`Warning`) with `npc_id: ContentId`,
      `dialogue_id: ContentId`, `trigger_flag: String` (when an NPC has both
      `combat_switch` and `dialogue_id`, and no reachable node or choice in
      `dialogue_id` sets `trigger_flag` to `true`).
  - Inside `validate_npcs`:
    - Check `combat_switch.monster_id` with
      `refs.monster("combat_switch.monster_id", &sw.monster_id)` (`Error` if
      missing).
    - Check every entry in `combat_switch.support_monsters` with
      `refs.monster("combat_switch.support_monsters", support_id)` (`Error` if
      missing) and validate `sw.support_monsters.len() <= MAX_SUPPORT_MONSTERS`.
    - Check non-empty `trigger_flag`, non-empty `defeat_flag` (if `Some`), and
      non-empty `suppress_flag` (if `Some`).
    - Flag `InvalidNpcCombatSwitch` if
      `defeat_flag.as_deref() == Some(sw.trigger_flag.as_str())`.
    - When `npc.dialogue_id` resolves in `rules.dialogues`, check via
      `dialogue_ops::dialogue_sets_flag(tree, &sw.trigger_flag, true)` and emit
      `UntriggeredNpcCombatSwitch` (`Warning`) if no reachable action sets it.
- **Headless SDK Helper** (`crates/acrux-sdk/src/editor/dialogue_ops.rs`):
  - Add `dialogue_sets_flag(tree, flag, expected)` returning `bool`: scans
    reachable nodes, choices, and check success/failure actions for
    `DialogueAction::SetFlag { flag, value }`.
  - Add `default_combat_switch_for_npc(npc_id, monster_id)` returning `Value`:
    builds a starter `NpcCombatSwitch` with
    `trigger_flag: "<npc_id>_combat_triggered"`, `support_monsters: []`,
    `defeat_flag: Some("<npc_id>_defeated")`, and `combat_type: "Normal"`.
  - Add `append_combat_trigger_branch(project, npc_index)` returning
    `Result<String, EditorError>`:
    - Reads the NPC's `combat_switch.trigger_flag` (erroring cleanly if
      `combat_switch` is not configured or `trigger_flag` is empty).
    - If `npc.dialogue_id` is `None`, creates a starter dialogue
      `<npc_id>_dialogue` and assigns it to `npc.dialogue_id`.
    - Appends a combat choice (e.g. `"Prepare to fight!"` with `target: None`
      and `actions: [SetFlag { flag: trigger_flag, value: true }]`) to the
      dialogue's root node (before any trailing `"Farewell."` choice) in a
      single atomic undo step.
  - Add `repair_all_combat_triggers(project)` returning
    `Result<usize, EditorError>`: iterates over every NPC with a valid
    `combat_switch` whose assigned dialogue does not set `trigger_flag = true`
    (or is missing), calls `append_combat_trigger_branch`, and returns the count
    of repaired NPCs.
- **SDK NPC Combat Configuration Panel**
  (`crates/acrux-sdk/src/gui/npcs_tab.rs`):
  - Below the Service Dialogue section in the right-hand NPC Inspector, add a
    **"Combat Trigger & Removal"** section:
    - Enable/disable checkbox for `combat_switch` (enabling auto-fills sensible
      flag names via `default_combat_switch_for_npc` and picks the first
      available monster from `Table::Monsters`).
    - Inline editors for `Primary Monster` (`RefKind::Monster` ComboBox),
      `Support Monsters` list (monster picker + `"+ Add Support"` / remove
      controls, capped at `MAX_SUPPORT_MONSTERS`), `Combat Type` (`Normal` /
      `Boss (No Flee)` / `Ambush` / `Scripted`), `Trigger Flag`, `Defeat Flag`
      (optional), and `Suppress Flag` (peaceful removal).
    - Live status indicator checking `dialogue_sets_flag`:
      - Green `"Dialogue triggers combat"` when a reachable choice/node sets
        `trigger_flag = true`.
      - Amber `"No dialogue choice sets trigger_flag"` with a one-click
        `"Add Combat Branch to Dialogue"` button calling
        `dialogue_ops::append_combat_trigger_branch`.
- **SDK Validation Tab Bulk Repair**
  (`crates/acrux-sdk/src/gui/validation_tab.rs`):
  - When `UntriggeredNpcCombatSwitch` findings are present, show a
    `"Repair Combat Triggers"` button beside `"Repair Service Dialogues"` that
    invokes `dialogue_ops::repair_all_combat_triggers(project)` and refreshes
    validation findings.

#### 4.2 Integrate Feature

- Confirm `schema/mod.rs`'s exhaustive round-trip test
  (`test_render_every_shape_variant_of_every_document_succeeds`) covers the new
  `NPC_COMBAT_SWITCH` (including `support_monsters`) and `suppress_flag` fields
  on `Table::Npcs` automatically.

#### 4.3 Configuration Updates

- None required.

#### 4.4 Testing Requirements

- In `crates/acrux-sdk/src/editor/dialogue_ops.rs`:
  - `test_dialogue_sets_flag_checks_reachable_nodes_choices_and_check_actions`
    (table-driven: node action, choice action, check failure action, unreachable
    node ignored, false value ignored).
  - `test_append_combat_trigger_branch_creates_or_updates_dialogue_atomically`
    (verifies single undo step reverses both `npcs.ron` and `dialogues.ron`).
  - `test_repair_all_combat_triggers_fixes_untriggered_npcs_and_clears_warnings`.
- In `crates/acrux-sdk/tests/campaign_validation_tests.rs`:
  - `test_validate_npc_combat_switch_with_various_inputs_returns_expected`
    (table-driven: valid switch with support monsters + dialogue branch ->
    clean, unknown primary `monster_id` -> Error, unknown `support_monsters`
    entry -> Error, > `MAX_SUPPORT_MONSTERS` -> Error, empty `trigger_flag` ->
    Error, `defeat_flag == trigger_flag` -> Error, dialogue missing
    `SetFlag(trigger_flag, true)` -> Warning).

#### 4.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `COMBAT_EVENT_TYPE`, `MONSTERS`, `NPC_COMBAT_SWITCH` (with
      `support_monsters`), `combat_switch`, and `suppress_flag` added to
      `NPC_RECORD` in `crates/acrux-sdk/src/editor/schema/story.rs` (completed)
- [x] Combat-switch and support-monster validation rules added to
      `crates/acrux-sdk/src/validation_error.rs` and `validation_rules.rs`
      (completed)
- [x] `dialogue_sets_flag`, `default_combat_switch_for_npc`,
      `append_combat_trigger_branch`, and `repair_all_combat_triggers`
      implemented in `crates/acrux-sdk/src/editor/dialogue_ops.rs` (completed)
- [x] Combat Trigger & Removal section (with `Support Monsters` editor and Boss
      no-flee label) added to `crates/acrux-sdk/src/gui/npcs_tab.rs`, plus
      `"Repair Combat Triggers"` button in
      `crates/acrux-sdk/src/gui/validation_tab.rs` (completed)
- [x] Table-driven SDK unit and validation tests passing (completed)

#### 4.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk --all-features` passes with 0 failures.

---

### Phase 5: Test Campaign Showcase and Documentation

#### 5.1 Feature Work

Wire a complete playable combat-or-peaceful NPC encounter (with support
monsters) into `data/test_campaign/`, extending the `wayfarer` NPC placed in the
dialogue plan:

- In `data/test_campaign/data/monsters.ron`:
  - Add a `"wayfarer_ambusher"` monster definition (reusing the same humanoid
    `model_id` as the `wayfarer` NPC so the visual transition from NPC to
    combatant is seamless, with balanced level-1 stats and loot).
- In `data/test_campaign/data/npcs.ron`:
  - Extend `wayfarer` with:
    - `combat_switch` with `trigger_flag: "wayfarer_combat_triggered"`,
      `monster_id: "wayfarer_ambusher"`, `support_monsters: ["goblin"]`,
      `defeat_flag: Some("wayfarer_defeated")`, and `combat_type: Boss` (or
      `Normal` if preferred; using `Boss` lets testers immediately verify
      no-flee in-game alongside support spawning).
    - `suppress_flag: Some("wayfarer_pacified")`
- In `data/test_campaign/data/dialogues.ron`:
  - Update `wayfarer_challenge` so:
    - Node `2` (peaceful resolution reached via `[Persuasion DC 12]` success,
      `[Knight]`, or `[Elf]`) runs
      `actions: [SetFlag(flag: "wayfarer_pacified", value: true)]` (NPC departs
      and stays gone on reload).
    - Node `3` (hostile failure reached via failed check, plus a direct
      `"Draw your weapon!"` choice on Node `1`) runs
      `actions: [SetFlag(flag: "wayfarer_combat_triggered", value: true)]`
      (dialogue ends, NPC despawns, `wayfarer_ambusher` plus its `goblin`
      support spawn in place, and tactical combat begins with fleeing disabled;
      winning sets `wayfarer_defeated = true`).

#### 5.2 Integrate Feature

- Update `docs/explanation/implementation.md` per `AGENTS.md` Rule 6 with a
  concise summary of the NPC combat trigger system, support-monster spawning,
  boss no-flee enforcement, spawn guard, and SDK configuration support.

#### 5.3 Configuration Updates

- Verify `data/test_campaign` passes `acrux-cli validate` with 0 errors and 0
  warnings and `acrux-client --headless-verify` with exit code 0.

#### 5.4 Testing Requirements

- In `crates/acrux-sim/src/simulation_tests.rs` (or `crates/acrux-sdk/tests/`):
  - `test_test_campaign_wayfarer_combat_and_peaceful_paths_end_to_end` (loads
    `data/test_campaign`, runs the combat branch -> verifies NPC despawns,
    `wayfarer_ambusher` + support `goblin` spawn, combat starts with
    `can_flee() == false`, victory sets `wayfarer_defeated`, and
    `should_suppress_npc("wayfarer") == true`; separately runs the peaceful
    branch -> verifies `wayfarer_pacified` suppresses the NPC without combat).

#### 5.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `wayfarer_ambusher` monster added to
      `data/test_campaign/data/monsters.ron` (completed)
- [x] `wayfarer` NPC updated with `combat_switch` (including `support_monsters`)
      and `suppress_flag` in `data/test_campaign/data/npcs.ron` (completed)
- [x] `wayfarer_challenge` updated with combat and peaceful resolution flags in
      `data/test_campaign/data/dialogues.ron` (completed)
- [x] End-to-end test covering combat (with support monsters + boss no-flee) and
      peaceful paths passing (completed)
- [x] `docs/explanation/implementation.md` updated and passing `markdownlint`
      and `prettier` (completed)

#### 5.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test --workspace --all-features` passes with 0 failures.
- `cargo run -p acrux-cli -- validate data/test_campaign` reports 0 errors and 0
  warnings.
- `cargo run -p acrux-client -- --campaign data/test_campaign --headless-verify`
  exits 0.
