# Create Dialogue Trees

Step-by-step recipes for authoring branching conversations, skill-check choices,
service-NPC dialogues, and quest-starter dialogues in Acrux campaigns. Dialogue
trees are stored in `data/dialogues.ron` and linked to NPCs via the
`dialogue_id` field on `NpcDefinition` in `data/npcs.ron`.

## 1. Understand the Dialogue Tree Structure

A `DialogueTree` has three required fields:

| Field     | Type                         | Purpose                                             |
| --------- | ---------------------------- | --------------------------------------------------- |
| `id`      | String                       | Unique identifier referenced by NPCs and other data |
| `speaker` | String                       | Default speaker name shown in the dialogue UI       |
| `root`    | u16 node ID                  | First node displayed when the conversation opens    |
| `nodes`   | Map of u16 to `DialogueNode` | All conversation nodes indexed by their numeric ID  |

A `DialogueNode` has:

| Field     | Type                     | Purpose                                               |
| --------- | ------------------------ | ----------------------------------------------------- |
| `text`    | String                   | NPC text displayed to the player                      |
| `actions` | List of `DialogueAction` | Actions run when the node is first entered            |
| `choices` | List of `DialogueChoice` | Player reply options shown below the node text        |
| `speaker` | Optional String          | Overrides the tree-level `speaker` for this node only |

A `DialogueChoice` has:

| Field        | Type                        | Purpose                                            |
| ------------ | --------------------------- | -------------------------------------------------- |
| `text`       | String                      | Reply text shown to the player                     |
| `target`     | Optional u16                | Node to jump to; `None` ends the conversation      |
| `conditions` | List of `DialogueCondition` | Player-side gates; choice is hidden when not met   |
| `actions`    | List of `DialogueAction`    | Actions run when the player selects this choice    |
| `check`      | Optional `ChoiceCheck`      | d20 skill or stat check replacing a fixed `target` |

## 2. Write a Simple Linear Dialogue

Add entries directly to `data/dialogues.ron`. Node IDs start at `1` by
convention; `root` must reference a key that exists in `nodes`.

```ron
// data/dialogues.ron
[
    (
        id: "crypt_keeper_dialogue",
        speaker: "Crypt Keeper",
        root: 1,
        nodes: {
            1: (
                text: "The stones below stir with restless dead. Dare you uncover what lies sealed beneath?",
                choices: [
                    (text: "We will investigate.", target: Some(2), actions: [StartQuest("crypt_secrets")]),
                    (text: "Not today."),
                ],
            ),
            2: (text: "Then tread carefully. The old seals weaken by the hour."),
        },
    ),
]
```

A choice with no `target` field (or `target: None`) ends the conversation. A
node with no `choices` list is a terminal node; the conversation ends after it
is displayed.

## 3. Add Conditional Choices

Use `conditions` to show a choice only when the player meets a requirement.
Hidden choices are never displayed, so the player cannot see gated options they
do not qualify for.

```ron
choices: [
    // shown only when the party has at least 50 gold
    (
        text: "Here is a donation.",
        target: Some(2),
        conditions: [HasGold(50)],
        actions: [TakeGold(50)],
    ),
    // shown only when "dagna_sent" flag is false
    (
        text: "Have Dagna wait at the inn.",
        conditions: [Flag(flag: "dagna_sent", value: false)],
        actions: [
            RecruitToInn(character_id: "dagna", innkeeper_id: "innkeeper_mara"),
            SetFlag(flag: "dagna_sent", value: true),
        ],
    ),
    // shown only to characters of class "knight"
    (text: "[Knight] By my oath, stand aside.", target: Some(2), conditions: [Class("knight")]),
    // shown only to characters of race "elf"
    (text: "[Elf] The old tongue speaks for me.", target: Some(2), conditions: [Race("elf")]),
    (text: "Farewell."),
],
```

Available `DialogueCondition` variants:

| Variant                          | Meaning                                 |
| -------------------------------- | --------------------------------------- |
| `HasGold(u32)`                   | Party gold is at least the given amount |
| `Flag { flag, value }`           | Named flag equals the given bool        |
| `Class(id)`                      | Active party member's class matches     |
| `Race(id)`                       | Active party member's race matches      |
| `Script { script_id, function }` | Calls a Rhai function returning bool    |

## 4. Add a Skill or Stat Check

A `ChoiceCheck` replaces the fixed `target` with a d20 roll. Provide both
`on_success` and `on_failure` node IDs (either can be `None` to end the
conversation on that outcome).

```ron
(
    text: "[Persuasion DC 12] We mean no harm.",
    check: Some((
        kind: Skill(skill_id: "persuasion"),
        dc: 12,
        on_success: Some(2),
        on_failure: Some(3),
        success_actions: [ModifyApproval(companion_id: "seraphine_arc", delta: 2)],
        failure_actions: [ModifyApproval(companion_id: "seraphine_arc", delta: -1)],
    )),
),
```

Stat checks use `kind: Stat(stat: Might)` (or `Intellect`, `Personality`,
`Endurance`, `Speed`, `Accuracy`, `Luck`).

Convention: prefix check choice text with `[Skill DC N]` so the player can see
the requirement before committing.

## 5. Add Service-Opening Choices

Merchants, innkeepers, priests, and trainers open their service screens via
dedicated `DialogueAction` variants. The dialogue closes cleanly when the player
selects the choice.

```ron
(
    id: "smith_oren_dialogue",
    speaker: "Oren the Smith",
    root: 1,
    nodes: {
        1: (
            text: "The forge burns hot today. Need steel, or repairs?",
            choices: [
                (text: "Show me what you have forged.", actions: [OpenMerchant("smith_oren")]),
                (text: "Tell me about your craft.", target: Some(2)),
                (text: "Farewell."),
            ],
        ),
        2: (
            text: "Good iron is hard to come by. Bring me coin and I will keep your blades sharp.",
            choices: [
                (text: "Let me see your wares.", actions: [OpenMerchant("smith_oren")]),
                (text: "Farewell."),
            ],
        ),
    },
),
```

Service actions and the NPC IDs they accept:

| Action                      | NPC feature required |
| --------------------------- | -------------------- |
| `OpenMerchant(npc_id)`      | `is_merchant: true`  |
| `OpenInn(npc_id)`           | `is_innkeeper: true` |
| `OpenTemple(npc_id)`        | `is_priest: true`    |
| `OpenTraining(npc_id)`      | `is_trainer: true`   |
| `OpenSkillTraining(npc_id)` | `is_trainer: true`   |

## 6. Link the Dialogue to an NPC

Set `dialogue_id` in `data/npcs.ron` to the dialogue `id`. When the player
interacts with the NPC, the dialogue opens first; `Screen::Npc` (the service
screen) only opens once the player selects a service-opening choice.

```ron
// data/npcs.ron
[
    (
        id: "smith_oren",
        name: "Oren the Smith",
        features: (is_merchant: true),
        stock_template: Some("smith_stock"),
        economy: (buy_rate: 0.8, sell_rate: 1.2),
        dialogue_id: Some("smith_oren_dialogue"),
    ),
]
```

An NPC without `dialogue_id` (or `dialogue_id: None`) opens the service screen
directly on interact.

## 7. Use the SDK Dialogue Editor

The SDK provides a dedicated **Dialogues** tab that replaces the raw map form
with a three-column editor.

### Left column: Dialogue List

- Lists all dialogues in `data/dialogues.ron` with error/warning badges.
- **Add** creates a new dialogue from the `Simple Greeting` template (a valid
  root node `1` with a `"Hello."` starter and a `"Farewell."` choice).
- **New from Template** menu offers `Simple Greeting`, `Branching Skill Check`,
  and `Quest Giver` starters.

### Center column: Tree and Nodes Panel

- Displays nodes ordered numerically.
- Each row shows `#N`, a `[ROOT]` badge for the root node, an `[UNREACHABLE]`
  badge for nodes not reachable from root, the first 36 characters of node text,
  and a compact transition summary (`-> #2`, `[Check -> #2 / #3]`, `[End]`, or
  `[Broken -> #99]` in red).
- **+ Node** appends a new blank node. **Delete** is disabled when only one node
  exists or when the node is the current root.

### Right column: Node Inspector and Preview

- **Edit Node** mode: multiline text editor, node conditions and actions, and a
  Choices section. Each choice has a **Target Node Picker** ComboBox and a **+
  New Node** button that creates a linked node in one click.
- **Preview Flow** mode: interactive conversation simulator starting at root.
  For checked choices, **Simulate Success** and **Simulate Failure** buttons
  walk both branches. A breadcrumb trail shows the visited path.

## 8. Use the SDK Auto-Create for Service NPCs

For any NPC with one or more service features (`is_merchant`, `is_innkeeper`,
etc.) that lacks a dialogue or is missing service choices:

1. Open the **NPCs** tab and select the NPC.
2. In the right-hand inspector, under **Service Dialogue**, the status indicator
   shows the current state (`Missing Dialogue`, `Missing Actions`, or `Ok`).
3. Click **Create / Repair Service Dialogue** to generate or patch the dialogue
   automatically in a single undo step.

To repair all service NPCs at once, go to the **Validation** tab and click
**Repair Service Dialogues**.

## 9. Validate the Dialogue Graph

The CLI validates cross-references, root reachability, and broken node links:

```bash
cargo run -p acrux-cli -- validate data/test_campaign
```

Common errors:

| Error                    | Cause                                                                               |
| ------------------------ | ----------------------------------------------------------------------------------- |
| `missing root`           | `root` ID does not exist in `nodes`                                                 |
| `broken target`          | A `choice.target` or check `on_success`/`on_failure` references a non-existent node |
| `unreachable node`       | A node has no path from `root` (warning, not error)                                 |
| `missing dialogue ref`   | An NPC's `dialogue_id` does not exist in `dialogues.ron`                            |
| `missing service action` | A service NPC has a dialogue but no reachable service choice                        |
