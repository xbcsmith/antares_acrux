# Implement the NPC Combat Trigger

Step-by-step recipe for configuring an NPC that transforms into a hostile
encounter when provoked, optionally spawning support monsters, enforcing boss
no-flee, writing a defeat flag on victory, and departing peacefully when a
resolution flag is set. The system lives in `data/npcs.ron` and is wired to the
dialogue flag system in `data/dialogues.ron`.

**Prerequisite**: The NPC combat trigger builds on the dialogue system. The NPC
should already have a `dialogue_id` before adding a `combat_switch`. See
[Create Dialogue Trees](create_dialogue_trees.md).

## 1. Understand the Data Model

Two optional fields are added to `NpcDefinition` in `data/npcs.ron`:

### `combat_switch`

Declares the NPC-to-monster transition. All sub-fields:

| Field              | Type              | Required | Purpose                                                           |
| ------------------ | ----------------- | -------- | ----------------------------------------------------------------- |
| `trigger_flag`     | String            | Yes      | Flag key; when set to `true` the swap fires                       |
| `monster_id`       | ContentId         | Yes      | Primary monster from `monsters.ron` spawned at the NPC's position |
| `support_monsters` | List of ContentId | No       | Additional monsters spawned in flanking positions (max 8)         |
| `defeat_flag`      | Optional String   | No       | Flag set to `true` when the party wins the encounter              |
| `combat_type`      | `CombatEventType` | No       | `Normal` (default), `Boss` (no flee), `Ambush`, or `Scripted`     |

`support_monsters` defaults to empty. `defeat_flag` defaults to `None`.
`combat_type` defaults to `Normal`.

### `suppress_flag`

A flag key; when set to `true` the NPC is despawned without starting combat. Use
this for peaceful resolutions where the NPC departs after a successful
persuasion, bribe, or story outcome.

## 2. Add the Monster Definitions

Add entries in `data/monsters.ron` for every monster referenced by `monster_id`
or `support_monsters`.

```ron
// data/monsters.ron  (excerpt)
[
    (
        id: "wayfarer_ambusher",
        name: "Wary Wayfarer (Hostile)",
        model_id: "npc_elder",      // reuse the NPC model for a seamless swap
        level: 1,
        hp: 18,
        // ...stats, loot, etc.
    ),
    (
        id: "goblin",
        name: "Goblin",
        model_id: "goblin",
        level: 1,
        hp: 10,
        // ...
    ),
]
```

Using the same `model_id` as the NPC for the primary monster makes the visual
transition from NPC to combatant seamless.

## 3. Configure the NPC in `data/npcs.ron`

Add `combat_switch` and, for peaceful-resolution NPCs, `suppress_flag`:

```ron
// data/npcs.ron
[
    (
        id: "wayfarer",
        name: "Wary Wayfarer",
        model_id: Some("npc_elder"),
        dialogue_id: Some("wayfarer_challenge"),
        combat_switch: Some((
            trigger_flag: "wayfarer_combat_triggered",
            monster_id: "wayfarer_ambusher",
            support_monsters: ["goblin"],
            defeat_flag: Some("wayfarer_defeated"),
            combat_type: Boss,
        )),
        suppress_flag: Some("wayfarer_pacified"),
    ),
]
```

This configuration means:

- When `wayfarer_combat_triggered` becomes `true`, the NPC despawns,
  `wayfarer_ambusher` spawns at the NPC's position, one `goblin` spawns on a
  flanking position, and tactical combat begins.
- Because `combat_type: Boss`, the **Flee** action is disabled for the entire
  encounter.
- Winning the encounter sets `wayfarer_defeated = true`, which advances any
  `CustomFlag` quest objective watching that flag.
- When `wayfarer_pacified` becomes `true` (without `wayfarer_combat_triggered`
  being set), the NPC simply despawns with no combat.

## 4. Set the Trigger Flag from Dialogue

The simulation monitors flags every step. Set `trigger_flag` or `suppress_flag`
using `SetFlag` actions inside `data/dialogues.ron`.

The NPC is not removed and combat does not start until the dialogue that set the
flag finishes (the conversation window closes). Setting the flag on a
non-terminal node is safe; the swap fires on the step after the dialogue ends.

```ron
// data/dialogues.ron  (wayfarer_challenge excerpt)
(
    id: "wayfarer_challenge",
    speaker: "Wary Wayfarer",
    root: 1,
    nodes: {
        1: (
            text: "Who goes there? State your business.",
            choices: [
                (
                    text: "[Persuasion DC 12] We mean no harm.",
                    check: Some((
                        kind: Skill(skill_id: "persuasion"),
                        dc: 12,
                        on_success: Some(2),   // peaceful resolution
                        on_failure: Some(3),   // triggers combat
                        success_actions: [ModifyApproval(companion_id: "roland_arc", delta: 2)],
                    )),
                ),
                (
                    text: "[Knight] By my oath, stand aside.",
                    target: Some(2),
                    conditions: [Class("knight")],
                ),
                (
                    // direct hostile choice - no target means conversation ends
                    text: "Draw your weapon!",
                    actions: [SetFlag(flag: "wayfarer_combat_triggered", value: true)],
                ),
                (text: "Never mind."),
            ],
        ),
        // peaceful resolution: NPC departs, stays gone on reload
        2: (
            text: "Very well. The road is yours.",
            actions: [SetFlag(flag: "wayfarer_pacified", value: true)],
        ),
        // combat branch: NPC despawns and monsters spawn after this node closes
        3: (
            text: "I do not believe you. Move along.",
            actions: [SetFlag(flag: "wayfarer_combat_triggered", value: true)],
        ),
    },
),
```

## 5. Use the SDK Combat Trigger Panel

The SDK NPC Inspector provides a **Combat Trigger & Removal** section below the
Service Dialogue section:

1. Open the **NPCs** tab in `acrux-sdk`.
2. Select the NPC you want to configure.
3. Enable the **combat_switch** checkbox. The SDK pre-fills sensible flag names
   (`<npc_id>_combat_triggered` and `<npc_id>_defeated`) and selects the first
   available monster from `Table::Monsters`.
4. Use the **Primary Monster** ComboBox to pick `monster_id`.
5. Use **+ Add Support** to add entries to `support_monsters` (capped at 8).
6. Set **Combat Type**: `Normal`, `Boss (No Flee)`, `Ambush`, or `Scripted`.
7. Optionally set `Trigger Flag`, `Defeat Flag`, and `Suppress Flag` text
   fields.

The panel shows a live status indicator:

- Green **"Dialogue triggers combat"** when a reachable dialogue choice sets
  `trigger_flag = true`.
- Amber **"No dialogue choice sets trigger_flag"** when the dialogue is missing
  a trigger. Click **Add Combat Branch to Dialogue** to append a
  `"Prepare to fight!"` choice with the correct `SetFlag` action to the root
  node automatically.

To repair all NPCs with a configured `combat_switch` but a missing or broken
dialogue trigger at once, go to the **Validation** tab and click **Repair Combat
Triggers**.

## 6. Understand Spawn Guard and Save/Load Behavior

On area entry and after save/load, the client checks every NPC definition
against current flags before spawning:

- NPC is **not spawned** if `suppress_flag` is set.
- NPC is **not spawned** if `combat_switch.trigger_flag` is set (the monster
  already appeared and the fight began).
- NPC is **not spawned** if `combat_switch.defeat_flag` is set (the monster was
  defeated).

This means a departed or defeated NPC never reappears on reload.

## 7. Validate the Configuration

```bash
cargo run -p acrux-cli -- validate data/test_campaign
```

Validation checks:

| Finding                      | Severity | Cause                                                                                                                                        |
| ---------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `InvalidNpcCombatSwitch`     | Error    | Empty `trigger_flag`, unknown `monster_id`, unknown `support_monsters` entry, `support_monsters.len() > 8`, or `defeat_flag == trigger_flag` |
| `UntriggeredNpcCombatSwitch` | Warning  | The NPC has a `combat_switch` and a `dialogue_id`, but no reachable node in the dialogue sets `trigger_flag = true`                          |

## 8. Quick Reference: `CombatEventType` Behavior

| Variant    | Flee allowed | Use for                                    |
| ---------- | ------------ | ------------------------------------------ |
| `Normal`   | Yes          | Standard enemies, bandits, beasts          |
| `Boss`     | No           | Named antagonists and final-encounter NPCs |
| `Ambush`   | Yes          | Surprise encounters with initiative bonus  |
| `Scripted` | Yes          | Story-driven fights with custom scripting  |

## 9. Quick Reference: Support Monster Placement

Support monsters are distributed evenly around the primary monster at a flanking
radius of 2.2 m relative to the NPC's facing direction. Each position is
projected onto the navmesh, so support monsters never spawn inside walls or
geometry. If a `support_monsters` entry references an unknown monster ID, that
specific spawn is skipped and a diagnostic notice is emitted, but the primary
fight still starts normally.
