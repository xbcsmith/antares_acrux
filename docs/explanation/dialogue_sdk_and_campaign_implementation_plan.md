# Dialogue SDK Editor, Auto-Create Service Dialogues, and Test Campaign Implementation Plan

## Overview

Acrux already has a complete runtime dialogue engine (`acrux-domain::dialogue`,
`acrux-sim::dialogue`, `acrux-client::dialogue` with skill/stat check tags, d20
roll overlay, speaker switching, and shot/reverse-shot camera), but three gaps
prevent authoring and seeing it in practice:

1. **In-game runtime wiring bugs and missing `test_campaign` bindings**:
   interacting with a service NPC who has a `dialogue_id` opens `Screen::Npc` on
   top of the dialogue instead of letting the dialogue drive service opening;
   `DialogueAction::OpenSkillTraining` is a no-op; 5 of 6 NPCs in
   `data/test_campaign/data/npcs.ron` have no `dialogue_id`; and
   `wayfarer_challenge` is not placed on any NPC in `outdoor_meadow.ron`.
2. **No dedicated SDK Dialogue Editor**: `Table::Dialogues` currently uses the
   generic nested map form (`records.rs` + `form.rs`), with no node tree, target
   node dropdowns, broken-link/unreachable diagnostics, dialogue templates, or
   conversation stepper.
3. **No Antares-style auto-create and validation for service NPC dialogues**:
   `acrux-sdk` lacks one-click generation, syncing, repair, and validation of
   dialogues for merchants (`OpenMerchant`), trainers and skill trainers
   (`OpenTraining` / `OpenSkillTraining`), innkeepers (`OpenInn`), and priests
   (`OpenTemple`).

This five-phase plan fixes the runtime and `test_campaign` first so dialogues
can be played immediately in-game, then builds the headless dialogue/service
operations, validation rules, dedicated SDK Dialogue Editor tab, and NPC
Service-Dialogue inspector.

## Current State Analysis

### Existing Infrastructure

| Subsystem                            | File(s) & Line References                                                                                                                                                                                                                                                                    | Current Capabilities                                                                                                                                                                                                                                                                                               |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Domain dialogue & NPC models         | `crates/acrux-domain/src/dialogue.rs`, `crates/acrux-domain/src/npc.rs` (lines 97–152)                                                                                                                                                                                                       | `DialogueTree`, `DialogueNode`, `DialogueChoice`, `DialogueCondition`, `DialogueAction` (including `OpenInn`, `OpenMerchant`, `OpenTemple`, `OpenTraining`, `OpenSkillTraining`), `ChoiceCheck`, `NpcDefinition`, `NpcFeatures` (`is_merchant`, `is_innkeeper`, `is_priest`, `is_trainer`, `trainable_skill_ids`). |
| Simulation dialogue & script actions | `crates/acrux-sim/src/dialogue/mod.rs` (lines 154–156, 471–513), `crates/acrux-sim/src/scripting/apply.rs` (lines 514–528), `crates/acrux-sim/src/scripting/mod.rs` (lines 307–331)                                                                                                          | `Simulation::start_dialogue_from_events` begins `npc.dialogue_id` on `GameEvent::Interacted { kind: Npc }`; `apply.rs` emits `ScriptNotice::ServiceRequested` for `OpenInn`, `OpenMerchant`, `OpenTemple`, and `OpenTraining`.                                                                                     |
| Client dialogue UI & screen routing  | `crates/acrux-client/src/dialogue/mod.rs`, `crates/acrux-client/src/dialogue/draw.rs` (lines 17–164), `crates/acrux-client/src/dialogue/systems.rs` (lines 50–150), `crates/acrux-client/src/screens/systems.rs` (lines 227–275), `crates/acrux-client/src/screens/routing.rs` (lines 13–68) | `DialoguePlugin` is mounted in `main.rs` (line 242) with speaker strip, check DC preview, d20 roll overlay, and camera director. `open_from_interactions` already opens `Screen::Npc` on `ScriptNotice::ServiceRequested` (lines 239–251).                                                                         |
| SDK schema, documents, & validation  | `crates/acrux-sdk/src/editor/document.rs` (lines 270–273), `crates/acrux-sdk/src/editor/schema/story.rs` (lines 121–420), `crates/acrux-sdk/src/validation_rules.rs` (lines 173–214, 400–525)                                                                                                | `Table::Dialogues` (`data/dialogues.ron`) and `Table::Npcs` (`data/npcs.ron`) edit via generic `form::show`; `validation_rules.rs` validates cross-references (quests, items, NPCs, skills) in dialogue conditions and actions.                                                                                    |
| Test campaign data                   | `data/test_campaign/data/dialogues.ron` (lines 1–105), `data/test_campaign/data/npcs.ron` (lines 1–47), `data/test_campaign/data/areas/outdoor_meadow.ron` (lines 353–486)                                                                                                                   | Defines `elder_greeting`, `wayfarer_challenge`, and `seraphine_confession`; spawns `elder_maren`, `smith_oren`, `innkeeper_mara`, `priest_halden`, and `master_ilse` near `party_spawn` `(0, 2.5, 0)`.                                                                                                             |

### Identified Issues

1. **Service screen clobbers NPC dialogue on interact**: In
   `crates/acrux-client/src/screens/systems.rs` (lines 252–274),
   `open_from_interactions` opens `Screen::Npc` immediately whenever the player
   interacts with a merchant/innkeeper/priest/trainer, even when
   `npc.dialogue_id.is_some()` or `session.0.dialogue_active()`.
2. **`OpenSkillTraining` is a silent no-op**: In
   `crates/acrux-sim/src/scripting/apply.rs` (lines 514–516),
   `DialogueAction::OpenSkillTraining(_)` returns `Ok(())` without emitting
   `ScriptNotice::ServiceRequested`.
3. **Opening a service screen from a dialogue does not dismiss the dialogue if a
   non-terminal node triggered it**: Service choices should end the conversation
   (or transition cleanly) so the dialogue overlay and service window never
   overlap.
4. **Test campaign barely exercises dialogues**: Only `elder_maren` has a
   `dialogue_id` in `data/test_campaign/data/npcs.ron`; all 4 town vendors skip
   dialogue entirely, and `wayfarer_challenge` (the only dialogue showcasing d20
   skill checks and class/race tags) has no NPC or area placement.
5. **No dedicated SDK Dialogue Editor**: Authoring branching trees through raw
   integer `nodes` map keys in `form.rs` provides no node list, no target node
   dropdown, no graph validation preview, and no dialogue templates.
6. **No SDK auto-create / sync / repair for service NPC dialogues**: Unlike
   Antares (`sdk/campaign_builder/src/npc_editor/mod.rs`, lines 1379–1992),
   `acrux-sdk` has no generator or validator ensuring merchant, trainer,
   innkeeper, or priest NPCs have matching dialogue trees with `OpenMerchant` /
   `OpenTraining` / `OpenSkillTraining` / `OpenInn` / `OpenTemple` actions.
7. **Missing dialogue graph validation**: `validation_rules.rs` checks external
   IDs inside dialogues but does not validate that `tree.root` exists in
   `tree.nodes`, that `choice.target` / `check.on_success` / `check.on_failure`
   point to existing nodes, or that nodes are reachable from `root`.

## Implementation Phases

### Phase 1: Runtime Dialogue-to-Service Wiring and Test Campaign Dialogues

#### 1.1 Foundation Work

Fix the two runtime gaps blocking service NPC dialogues:

- In `crates/acrux-sim/src/scripting/apply.rs` (lines 514–526):
  - Move `DialogueAction::OpenSkillTraining(npc)` out of the no-op arm and emit
    `request(events, npc, ServiceKind::Training)` (matching `OpenTraining(npc)`
    so both level training and skill/spell training open the NPC's training
    screen cleanly).
- In `crates/acrux-client/src/screens/systems.rs` (`open_from_interactions`,
  lines 227–275):
  - When handling `GameEvent::Interacted { target_uid, .. }`, check whether the
    resolved `NpcDefinition` has `npc.dialogue_id.is_some()` or whether
    `session.0.dialogue_active()` is true. If so, skip opening `Screen::Npc`
    directly so the conversation runs first and `ScriptNotice::ServiceRequested`
    (lines 239–251) opens the service screen when the player selects the service
    choice.
  - When `ScriptNotice::ServiceRequested` opens `Screen::Npc` while a dialogue
    is still active, emit `GameCommand::Dialogue(DialogueCommand::End)` so the
    dialogue window closes cleanly before the service screen appears.

#### 1.2 Add Foundation Functionality

Wire playable dialogues across `data/test_campaign/` so every dialogue mechanic
can be seen immediately after spawning at `party_spawn` `(0.0, 2.5, 0.0)`:

- In `data/test_campaign/data/dialogues.ron`:
  - Keep `elder_greeting`, `wayfarer_challenge`, and `seraphine_confession`.
  - Add service dialogues for the four meadow vendors plus the crypt keeper:
    - `smith_oren_dialogue` (speaker `"Oren the Smith"`, root `1`, choice
      `"Show me what you have forged."` with `[OpenMerchant("smith_oren")]`,
      lore question branching to node `2`, and `"Farewell."`).
    - `innkeeper_mara_dialogue` (speaker `"Mara"`, root `1`, choice
      `"We need rooms or lodging."` with `[OpenInn("innkeeper_mara")]`,
      rumor/guidance branch to node `2`, and `"Farewell."`).
    - `priest_halden_dialogue` (speaker `"Brother Halden"`, root `1`, choice
      `"We seek healing and blessings."` with `[OpenTemple("priest_halden")]`,
      blessing lore branch to node `2`, and `"Farewell."`).
    - `master_ilse_dialogue` (speaker `"Master Ilse"`, root `1`, choice
      `"Train our party."` with `[OpenTraining("master_ilse")]`, choice
      `"Tutor us in spells and craft."` with
      `[OpenSkillTraining("master_ilse")]`, and `"Farewell."`).
    - `crypt_keeper_dialogue` (speaker `"Crypt Keeper"`, root `1`, introduces
      `crypt_secrets` quest via `[StartQuest("crypt_secrets")]`).
- In `data/test_campaign/data/npcs.ron`:
  - Assign `dialogue_id` on `smith_oren`, `innkeeper_mara`, `priest_halden`,
    `master_ilse`, and `crypt_keeper`.
  - Add `wayfarer` (`id: "wayfarer"`, `name: "Wary Wayfarer"`,
    `model_id: Some("npc_elder")` or a hero/humanoid model from `models.ron`,
    `dialogue_id: Some("wayfarer_challenge")`).
- In `data/test_campaign/data/areas/outdoor_meadow.ron` (lines 353–486):
  - Place a `wayfarer` actor (`id: "meadow_wayfarer"`,
    `definition_id: Some("wayfarer")`, `kind: Npc`) near the road approach (e.g.
    `position: ((3.5, 2.5, -2.5))`, `snap_to_terrain: true`) so players can walk
    4 meters from spawn and immediately test skill checks, class/race tags,
    speaker switching, and the d20 roll overlay.

#### 1.3 Integrate Foundation Work

- Verify existing client integration tests (`crates/acrux-client/tests/`) still
  pass when interacting with `smith_oren`, `innkeeper_mara`, `priest_halden`,
  and `master_ilse` (any test that interacts with a vendor directly to open the
  merchant screen should either use a dialogue-less test NPC fixture or choose
  the `OpenMerchant` reply, verifying both paths).

#### 1.4 Testing Requirements

Follow `AGENTS.md` Testing Standards (table-driven tests for logic that maps or
decides):

- In `crates/acrux-sim/src/scripting/tests.rs`:
  - `test_dialogue_service_actions_emit_expected_service_kind` (table-driven
    covering `OpenInn`, `OpenMerchant`, `OpenTemple`, `OpenTraining`, and
    `OpenSkillTraining`).
- In `crates/acrux-client/src/screens/systems.rs` (or existing screen tests):
  - `test_open_from_interactions_defers_to_dialogue_when_npc_has_dialogue_id`
    (verifies vendor without `dialogue_id` opens `Screen::Npc` directly, vendor
    with `dialogue_id` defers to dialogue, and `ServiceRequested` opens
    `Screen::Npc` and closes active dialogue).

#### 1.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `DialogueAction::OpenSkillTraining` wired to emit `ServiceKind::Training`
      in `crates/acrux-sim/src/scripting/apply.rs` (completed)
- [x] `open_from_interactions` updated in
      `crates/acrux-client/src/screens/systems.rs` so NPCs with `dialogue_id`
      open their dialogue first and `ServiceRequested` transitions cleanly to
      `Screen::Npc` (completed)
- [x] `data/test_campaign/data/dialogues.ron`, `npcs.ron`, and
      `areas/outdoor_meadow.ron` updated with service dialogues and a placed
      `wayfarer` NPC using `wayfarer_challenge` (completed)
- [x] Table-driven simulation and client interaction tests passing (completed)

#### 1.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sim -p acrux-client -p acrux-sdk` passes with 0 failures.
- `cargo run -p acrux-cli -- validate data/test_campaign` exits 0.
- `cargo run -p acrux-client -- --campaign data/test_campaign --headless-verify`
  exits 0.

---

### Phase 2: Headless Dialogue Graph Operations and Service-NPC Auto-Create Engine

#### 2.1 Feature Work

Create `crates/acrux-sdk/src/editor/dialogue_ops.rs` (outside `gui` so all logic
runs headlessly in unit tests and CLI/tools) and export it from
`crates/acrux-sdk/src/editor/mod.rs`:

- **Dialogue Templates and Node Operations**:
  - `pub enum DialogueTemplateKind { SimpleGreeting, BranchingCheck, QuestGiver }`
    with `ALL`, `label(self)`, and `slug(self)`.
  - `new_dialogue_from_template(kind, id_slug, speaker) -> Result<Value, String>`:
    builds a valid `DialogueTree` JSON `Value` with populated `root: 1`, starter
    nodes, and sample choices/checks/quest action.
  - `allocate_next_node_id(record: &Value) -> u16`: returns `max_existing + 1`
    (starting at `1`), returning an error if `u16::MAX` is exhausted.
  - `add_node(record: &mut Value, text: &str) -> Result<u16, String>`: inserts a
    new `DialogueNode` at the next free `NodeId` and returns its ID.
  - `duplicate_node(record: &mut Value, source_id: u16) -> Result<u16, String>`:
    clones `source_id` under a fresh `NodeId`.
  - `delete_node(record: &mut Value, node_id: u16) -> Result<(), String>`:
    refuses deleting the sole remaining node or `root` (requiring root to be
    reassigned first), removes `node_id`, and clears any `choice.target`,
    `check.on_success`, or `check.on_failure` pointing to `node_id`.
  - `add_linked_target_node(record, from_node, choice_index)` returning
    `Result<u16, String>`: creates a new node and assigns
    `choices[choice_index].target = Some(new_id)` in one step.
- **Graph Reachability and Link Diagnostics**:
  - `pub struct DialogueGraphReport`:
    - `pub missing_root: bool`
    - `pub reachable: BTreeSet<NodeId>`
    - `pub unreachable: Vec<NodeId>`
    - `pub broken_targets: Vec<BrokenTarget>` (`from_node: NodeId`,
      `choice_index: usize`, `slot: TargetSlot` (`Choice`, `CheckSuccess`,
      `CheckFailure`), `missing_target: NodeId`)
    - `pub depths: BTreeMap<NodeId, usize>`
  - `analyze_dialogue_graph(tree: &DialogueTree) -> DialogueGraphReport`: BFS
    from `tree.root` across `choice.target`, `check.on_success`, and
    `check.on_failure`.
- **Service-NPC Auto-Create, Status, Sync, and Cleanup** (matching Antares's
  merchant and skill-trainer workflows across all Acrux service roles):
  - `pub enum NpcServiceKind` with variants `Merchant`, `Trainer`,
    `SkillTrainer`, `Innkeeper`, and `Priest`, plus `label(self)` and
    `default_choice_text(self)`.
  - `required_services(npc: &NpcDefinition) -> Vec<NpcServiceKind>`: inspects
    `npc.features` (`is_merchant`, `is_trainer`,
    `!trainable_skill_ids.is_empty()`, `is_innkeeper`, `is_priest`).
  - `service_action_for(kind: NpcServiceKind, npc_id: &ContentId) -> DialogueAction`:
    maps each kind to `OpenMerchant`, `OpenTraining`, `OpenSkillTraining`,
    `OpenInn`, or `OpenTemple`.
  - `pub enum ServiceDialogueStatus`:
    - `NotApplicable` (NPC offers no services)
    - `MissingDialogue` (service NPC has `dialogue_id: None`)
    - `BrokenDialogueRef(ContentId)` (`dialogue_id` does not exist in
      `dialogues.ron`)
    - `MissingActions(Vec<NpcServiceKind>)` (dialogue exists but lacks one or
      more reachable service actions targeting `npc.id`)
    - `Ok`
  - `service_dialogue_status(npc, dialogues)` returning `ServiceDialogueStatus`:
    checks only reachable nodes from `tree.root` so orphaned actions do not
    produce false positives.
  - `generate_service_dialogue(npc, dialogue_id)` returning `DialogueTree`:
    creates a root node (`1`) with speaker `npc.name`, role-appropriate greeting
    prose, one choice per required service with its `DialogueAction`, and a
    `"Farewell."` choice.
  - `create_or_repair_service_dialogue(project, npc_index)` returning
    `Result<String, EditorError>`:
    - If `npc.dialogue_id` is `None` or points to a missing tree: creates a new
      unique dialogue ID (`<npc_id>_dialogue`), appends the generated
      `DialogueTree` to `Table::Dialogues`, sets `npc.dialogue_id`, and commits
      both tables atomically in one `project.apply(...)` undo step.
    - If `npc.dialogue_id` exists but is missing one or more service actions:
      appends only the missing service choice(s) onto the root node (before any
      trailing `"Farewell."` choice) while preserving all author-written nodes
      and text, committed atomically.
  - `remove_service_actions_for_npc(project, npc_index)` returning
    `Result<String, EditorError>`: removes choices whose actions open a service
    for `npc.id` that is no longer enabled on `npc.features` (matching Antares's
    cleanup when unchecking merchant/trainer roles).
  - `repair_all_service_dialogues(project)` returning
    `Result<usize, EditorError>`: repairs every service NPC in the campaign that
    has a broken ref or missing service actions, returning the count of repaired
    NPCs.

#### 2.2 Integrate Feature

- Export `pub mod dialogue_ops;` in `crates/acrux-sdk/src/editor/mod.rs`.
- In `crates/acrux-sdk/src/editor/project.rs` (`add_record`, lines 376–390):
  - When `table == Table::Dialogues`, default new records to
    `dialogue_ops::new_dialogue_from_template` with
    `DialogueTemplateKind::SimpleGreeting` so clicking `"Add"` produces a valid
    tree with root node `1` instead of an empty `nodes: {}` map that fails
    validation immediately.

#### 2.3 Configuration Updates

- No new campaign config files or environment variables required; all operations
  read and write `data/dialogues.ron` and `data/npcs.ron` through
  `EditorProject`.

#### 2.4 Testing Requirements

- In `crates/acrux-sdk/src/editor/dialogue_ops.rs`:
  - `test_analyze_dialogue_graph_detects_missing_root_broken_targets_and_unreachable`
    (table-driven over valid tree, missing root, broken `choice.target`, broken
    `check.on_success`/`on_failure`, and unreachable island node).
  - `test_delete_node_cleans_dangling_references_and_protects_root`.
  - `test_service_dialogue_status_and_create_or_repair_covers_all_npc_roles`
    (table-driven over merchant, trainer, skill trainer, innkeeper, priest, and
    combined merchant+trainer NPCs; verifies single undo step reverses both
    `npcs.ron` and `dialogues.ron`, and verifies existing prose is preserved on
    repair).
  - `test_remove_service_actions_strips_disabled_roles_only`.

#### 2.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `crates/acrux-sdk/src/editor/dialogue_ops.rs` implemented with dialogue
      templates, node CRUD, `analyze_dialogue_graph`, and service-NPC
      auto-create / sync / repair / cleanup (completed)
- [x] `EditorProject::add_record(Table::Dialogues)` defaults to a valid starter
      dialogue tree with root node `1` (completed)
- [x] Table-driven unit tests for graph analysis, node deletion cleanup, and
      service-NPC dialogue lifecycle passing (completed)

#### 2.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk --lib` passes with 0 failures.

---

### Phase 3: SDK Validation Rules for Dialogue Graphs and Service-NPC Contracts

#### 3.1 Feature Work

Extend `acrux-sdk` campaign validation so structural dialogue mistakes and
misconfigured merchant/trainer dialogues are caught before playtest or
packaging:

- In `crates/acrux-sdk/src/validation_error.rs`:
  - Add error/warning variants:
    - `MissingDialogueRoot { dialogue_id: ContentId, root: u16 }` (`Error`)
    - `BrokenDialogueTarget` (`Error`) with `dialogue_id: ContentId`,
      `from_node: u16`, `target: u16`, `slot: &'static str`
    - `UnreachableDialogueNode` (`Warning`) with `dialogue_id: ContentId`,
      `node_id: u16`
    - `MissingNpcServiceAction` (`Warning`) with `npc_id: ContentId`,
      `dialogue_id: ContentId`, `missing_services: String`
  - Map `UnreachableDialogueNode` and `MissingNpcServiceAction` to
    `Severity::Warning` and missing root / broken target to `Severity::Error` in
    `CampaignValidationError::severity()`.
- In `crates/acrux-sdk/src/validation_rules.rs`:
  - Inside `validate_story` (lines 491–525): call
    `dialogue_ops::analyze_dialogue_graph(tree)` for every `DialogueTree` and
    emit `MissingDialogueRoot`, `BrokenDialogueTarget`, and
    `UnreachableDialogueNode`.
  - Inside `validate_npcs` (lines 400–425): for every `NpcDefinition` with a
    `Some(dialogue_id)` that resolves in `rules.dialogues`, call
    `dialogue_ops::service_dialogue_status(npc, ...)` and emit
    `MissingNpcServiceAction` when a merchant, trainer, skill trainer,
    innkeeper, or priest's dialogue omits a reachable action for one of its
    enabled services.

#### 3.2 Integrate Feature

- Ensure `acrux-cli validate <campaign>` and the SDK **Validation** tab display
  the new findings automatically through the existing `Validator::validate_all`
  pipeline.

#### 3.3 Configuration Updates

- Update `crates/acrux-sdk/templates/` if a starter `dialogues.ron` or
  `npcs.ron` template is scaffolded so new campaigns validate with zero errors
  and zero warnings.

#### 3.4 Testing Requirements

- In `crates/acrux-sdk/tests/campaign_validation_tests.rs`:
  - `test_validate_dialogue_graph_and_service_npc_contracts_returns_expected`
    (table-driven: missing root -> Error, broken choice target -> Error, broken
    check failure target -> Error, unreachable node -> Warning, merchant NPC
    with dialogue missing `OpenMerchant` -> Warning, trainer NPC with dialogue
    containing `OpenTraining` -> clean).

#### 3.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] Dialogue graph and service-NPC contract variants added to
      `crates/acrux-sdk/src/validation_error.rs` with appropriate severities (completed)
- [x] `validate_story` and `validate_npcs` extended in
      `crates/acrux-sdk/src/validation_rules.rs` (completed)
- [x] Table-driven validation tests in
      `crates/acrux-sdk/tests/campaign_validation_tests.rs` passing (completed)

#### 3.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk` passes with 0 failures.
- `cargo run -p acrux-cli -- validate data/test_campaign` reports 0 errors and 0
  dialogue/NPC service warnings.

---

### Phase 4: Dedicated SDK Dialogue Editor Tab

#### 4.1 Feature Work

Create `crates/acrux-sdk/src/gui/dialogues_tab.rs` with
`pub struct DialoguesState` to replace the raw generic map form for
`Table::Dialogues`:

- **Three-column layout** (pre-computing widths before `ui.horizontal`, using
  `allocate_ui_with_layout` and `.auto_shrink([true, false])` per column):
  1. **Left Column (`LIST_WIDTH = 220.0`) — Dialogues List**:
     - Search filter box.
     - `"Add"`, `"New from Template..."` menu (`Simple Greeting`,
       `Branching Skill Check`, `Quest Giver`), `"Duplicate"`, `"Delete"`.
     - Selectable list of dialogues (`id - speaker`) with warning/error count
       badges from `analyze_dialogue_graph`.
  2. **Center Column (`NODES_WIDTH = 250.0`) — Tree & Nodes Panel**:
     - Dialogue header editor: `id` (`slugify`), `speaker`, and `root` ComboBox
       selecting among existing node IDs (highlights missing root in error
       color).
     - Toolbar: `"+ Node"`, `"Duplicate"`, `"Delete"` (disabled on `root` or
       when only one node exists).
     - Scrollable node list ordered numerically by `NodeId`:
       - Shows `#N`, `[ROOT]` badge, `[UNREACHABLE]` warning badge, first ~36
         chars of `node.text`, and compact outgoing transition summary (`-> #2`,
         `[Check -> #2 / #3]`, or `[End]`; red `[Broken -> #99]` if dangling).
  3. **Right Column — Selected Node Inspector & Conversation Simulator**:
     - Mode toggle at top: **`Edit Node`** | **`Preview Flow`**.
     - In **`Edit Node`** mode:
       - Node `text` multiline editor (4 rows) and optional `speaker` override.
       - Collapsible `Node Conditions` and `Node Actions` (delegating to
         `form::show` so every condition/action variant stays automatically in
         sync with `schema/story.rs`).
       - **Choices section** (`"+ Add Choice"` + reorder up/down + delete per
         choice):
         - Choice `text` single-line editor.
         - **Target Node Picker ComboBox** listing `"(End conversation)"` plus
           every existing node `"#N: <snippet>"`, accompanied by a
           `"+ New Node"` button that calls
           `dialogue_ops::add_linked_target_node` and selects the new node on
           demand.
         - Collapsible `Conditions` and `Actions` (via `form::show`).
         - Collapsible `Skill / Stat Check` toggle with `kind`, `dc`, `scope`,
           `on_success` target node ComboBox, `on_failure` target node ComboBox,
           `success_actions`, and `failure_actions`.
     - In **`Preview Flow`** mode:
       - Interactive conversation simulator starting at `tree.root`, displaying
         current speaker, node text, choice condition/check summaries, and
         clickable reply buttons (for checked replies, shows both
         `"Simulate Success"` and `"Simulate Failure"` buttons so the author can
         walk every branch), plus a `"Restart"` button and visited breadcrumb
         trail.

#### 4.2 Integrate Feature

- In `crates/acrux-sdk/src/gui/mod.rs`:
  - Add `mod dialogues_tab;`.
  - Add `dialogues: dialogues_tab::DialoguesState` to `TabStates` (lines 69–75).
  - Dispatch `Tab::Table(Table::Dialogues)` to `dialogues_tab::show(...)`.
  - Add helper `DialoguesState::select_by_id(&mut self, project, dialogue_id)`
    so Phase 5's `"Open in Dialogue Editor"` button on the NPCs tab can jump
    directly to a specific dialogue tree.

#### 4.3 Configuration Updates

- None required.

#### 4.4 Testing Requirements

- Extract pure preview-stepper state (`ConversationPreview`) into
  `crates/acrux-sdk/src/editor/dialogue_ops.rs` (or `dialogues_tab.rs` pure
  submodule) and add a table-driven test:
  - `test_conversation_preview_walks_targets_checks_and_restart`.

#### 4.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `crates/acrux-sdk/src/gui/dialogues_tab.rs` implemented with 3-column
      dialogue tree editor, template creation menu, target node ComboBoxes,
      `"+ New Node"` choice linking, and `Preview Flow` stepper (completed)
- [x] `crates/acrux-sdk/src/gui/mod.rs` wired to dispatch
      `Tab::Table(Table::Dialogues)` to `dialogues_tab::show` (completed)
- [x] Unit test for `ConversationPreview` branch/check stepping passing (completed)

#### 4.6 Success Criteria

- `cargo fmt --all -- --check` exits 0.
- `cargo check --all-targets --all-features` exits 0.
- `cargo clippy --all-targets --all-features -- -D warnings` exits 0.
- `cargo test -p acrux-sdk --all-features` passes with 0 failures.

---

### Phase 5: SDK NPC Service-Dialogue Auto-Create Panel and Validation Repair

#### 5.1 Feature Work

Add an Antares-style Service Dialogue Inspector beside the NPCs tab so campaign
authors can generate, sync, inspect, and repair merchant/trainer/inn/temple
dialogues with one click:

- Create `crates/acrux-sdk/src/gui/npcs_tab.rs`:
  - Renders `records::show(..., Table::Npcs, ...)` on the left/center and a
    `SERVICE_INSPECTOR_WIDTH = 340.0` **Service Dialogue Inspector** on the
    right (matching the `Table::Models` split layout in `gui/mod.rs`, lines
    295–334):
    1. **Detected Roles Summary**: Lists active service flags (`Merchant`,
       `Trainer`, `Skill Trainer (N skills)`, `Innkeeper`, `Priest`) for the
       selected NPC.
    2. **Dialogue Status Indicator**: Calls
       `dialogue_ops::service_dialogue_status` and displays color-coded status:
       - Green `"Dialogue synced"` when all enabled service actions exist on
         reachable nodes.
       - Amber `"No dialogue assigned"` or `"Missing actions: ..."` when a
         service NPC has no dialogue or lacks required actions.
       - Red `"Broken dialogue reference"` when `dialogue_id` does not exist.
    3. **One-Click Actions**:
       - `"Auto-Create Service Dialogue"` (when `MissingDialogue` or
         `BrokenDialogueRef`) -> calls
         `dialogue_ops::create_or_repair_service_dialogue`.
       - `"Add Missing Service Choices"` (when `MissingActions`) -> calls
         `dialogue_ops::create_or_repair_service_dialogue`.
       - `"Clean Up Disabled Service Choices"` (when dialogue contains service
         actions for roles no longer enabled on this NPC) -> calls
         `dialogue_ops::remove_service_actions_for_npc`.
       - `"Open in Dialogue Editor"` (when `dialogue_id` resolves) -> returns a
         navigation request switching `SdkApp.tab` to
         `Tab::Table(Table::Dialogues)` and selecting that dialogue tree.
    4. **Auto-Sync Toggle (optional per session)**: Checkbox
       `"Auto-create/sync dialogue when toggling service roles"` — when enabled,
       detecting a change in `features.is_merchant`, `is_trainer`,
       `is_innkeeper`, `is_priest`, or `trainable_skill_ids` immediately calls
       `create_or_repair_service_dialogue` (or `remove_service_actions_for_npc`
       when unchecked), matching Antares's merchant/skill-trainer UX.
- In `crates/acrux-sdk/src/gui/validation_tab.rs`:
  - When `MissingNpcServiceAction` findings exist, display a
    `"Repair Service Dialogues"` button that invokes
    `dialogue_ops::repair_all_service_dialogues(project)` and refreshes
    validation.

#### 5.2 Integrate Feature

- In `crates/acrux-sdk/src/gui/mod.rs`:
  - Add `mod npcs_tab;` and `npcs: npcs_tab::NpcsState` to `TabStates`.
  - Dispatch `Tab::Table(Table::Npcs)` to `npcs_tab::show(...)`, handling any
    returned `"Open in Dialogue Editor"` navigation request cleanly.
- Update `docs/explanation/implementation.md` per `AGENTS.md` Rule 6 with a
  summary of all dialogue runtime, test campaign, validation, and SDK changes
  across Phases 1–5.

#### 5.3 Configuration Updates

- None required.

#### 5.4 Testing Requirements

- In `crates/acrux-sdk/tests/sdk_builder_tests.rs`:
  - `test_repair_all_service_dialogues_fixes_merchant_and_trainer_findings`
    (loads a temporary campaign with a merchant and trainer missing dialogue
    service actions, verifies `Validator` flags them, runs
    `repair_all_service_dialogues`, saves, and verifies `Validator` reports 0
    service-dialogue findings).

#### 5.5 Deliverables

Rule: As each deliverable is completed, update its checkbox from `- [ ]` to
`- [x]` and append `(completed)`.

- [x] `crates/acrux-sdk/src/gui/npcs_tab.rs` implemented with Service Dialogue
      Inspector, one-click auto-create/sync/cleanup, optional auto-sync on role
      toggle, and jump-to-dialogue-editor navigation (completed)
- [x] `crates/acrux-sdk/src/gui/validation_tab.rs` wired with
      `"Repair Service Dialogues"` bulk action (completed)
- [x] `crates/acrux-sdk/src/gui/mod.rs` wired to dispatch
      `Tab::Table(Table::Npcs)` through `npcs_tab` (completed)
- [x] Integration test verifying end-to-end validate -> repair -> re-validate
      workflow passing (completed)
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
