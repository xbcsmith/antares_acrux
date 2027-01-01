# Create a Campaign with the CLI

In this tutorial you will scaffold a new Acrux campaign with `acrux-cli`, make
your first edits to its RON files, validate it, play it, and package it for
sharing. No GUI is needed. If you prefer a visual editor, see
[Create a Campaign with the SDK UI](create_a_campaign_with_the_sdk_ui.md).

## What You Will Build

A small campaign called "Lantern Hollow" with one outdoor meadow, a two-member
party, a villager, and starter items, all of which pass validation and can be
played immediately.

## Before You Start

- A checkout of this repository that builds with `cargo build --workspace`. On
  Linux, install the system libraries first. See
  [Linux Dependencies](../how-to/linux_dependencies.md).
- A terminal open in the repository root.

## Step 1: Scaffold the Campaign

`campaign init` creates a complete, playable campaign in a directory that is
empty or does not exist yet.

```bash
cargo run -p acrux-cli -- campaign init campaigns/lantern_hollow \
  --name "Lantern Hollow" \
  --author "Your Name"
```

Expected output (the path is whatever you passed):

```text
Created campaign 'lantern_hollow' (14 files) in 'campaigns/lantern_hollow'.
```

The options are:

| Option     | Meaning                                                                |
| ---------- | ---------------------------------------------------------------------- |
| `<path>`   | Directory to create. It must be empty or absent.                       |
| `--id`     | Campaign slug. Defaults to the directory name, lowercased, `-` to `_`. |
| `--name`   | Display title. Defaults to the slug.                                   |
| `--author` | Author name. Defaults to empty.                                        |

The id must be a slug: lowercase letters, digits, and underscores. Running
`init` again on a directory that already has content fails with
`already exists and is not empty`, so it never overwrites your work.

## Step 2: Look at What You Got

```text
lantern_hollow/
  campaign.ron          identity, starting area, key map, system rules
  config.ron            game tuning (movement speeds, camera, and so on)
  data/
    areas/start.ron     the starting outdoor meadow
    characters.ron      the party: "hero" and "friend"
    classes.ron  races.ron  skills.ron  proficiencies.ron  levels.ron
    items.ron  conditions.ron  monsters.ron  quests.ron
    models.ron          procedural starter models: hero, villager, boulder, oak_tree
  scripts/              empty; Rhai scripts go here
```

Everything is [RON](https://github.com/ron-rs/ron). The starter models are
procedural, so you do not need any `.glb` files to get started.

Open `campaign.ron`. The top of the file looks like this:

```ron
(
    id: "lantern_hollow",
    name: "Lantern Hollow",
    version: "0.1.0",
    author: "Your Name",
    description: "A new Acrux campaign.",
    starting_area: "start",
    ...
)
```

`starting_area` names the area the party spawns in. It must match the `id` of a
file in `data/areas/`.

## Step 3: Validate

Run the validator before and after every round of edits.

```bash
cargo run -p acrux-cli -- campaign validate campaigns/lantern_hollow
```

A fresh campaign reports:

```text
Campaign 'lantern_hollow' validated successfully (4 models, 1 areas, 2 party member(s), 0 audio clip(s), 0 errors, 0 warning(s)).
```

The command exits with status 0 on success and non-zero on any error. Add
`--deny-warnings` to also fail on warnings, which is what you want in CI.

## Step 4: Make Your First Edits

Edit the files directly in your text editor.

### Rename the description

In `campaign.ron`, change `description` to something of your own.

### Rename a party member

In `data/characters.ron`, change the second character:

```ron
(
    id: "friend",
    in_party: true,
    name: "Mira",
    class_id: Some("adventurer"),
    race_id: Some("human"),
    model_id: "hero",
    max_hp: 18,
    portrait_color: (0.54, 0.34, 0.24),
),
```

Characters with `in_party: true` start in the party and the first one is the
initial lead. Set `in_party: false` to make a character who can be recruited
later. `class_id`, `race_id`, and `model_id` must refer to ids defined in
`classes.ron`, `races.ron`, and `models.ron`.

### Add an item

Append a record to the list in `data/items.ron`, copying the shape of the
existing `short_sword` entry. Then give it to Mira with
`starting_items: ["short_sword", "your_new_item"]`.

### Change the terrain

In `data/areas/start.ron`, change `seed: 1` to another number and re-run
validation. The terrain is generated deterministically from the seed, so each
value gives a different meadow. Tree placement is controlled by the
`scatter_tables` entry, whose `model_id` must exist in `models.ron`.

## Step 5: See a Validation Error

Validation catches broken references. Temporarily change a character's
`model_id: "hero"` to `model_id: "nope"` and validate again:

```text
[ERROR] Party member 'hero' (model_id) references unknown model_id 'nope'
Campaign 'lantern_hollow' validation failed with 1 finding(s).
```

The exit status is non-zero. Restore the value and validate again until it
passes.

## Step 6: Play It

Launch the game client against your campaign:

```bash
cargo run -p acrux-client -- --campaign campaigns/lantern_hollow
```

Useful flags:

| Flag                | Meaning                                                     |
| ------------------- | ----------------------------------------------------------- |
| `--area <id>`       | Load this area instead of the campaign's starting area.     |
| `--headless-verify` | Check the area loads and bakes a NavMesh, without a window. |

Default controls are `W`/`A`/`S`/`D` to move, `Q`/`E` to rotate, `V` to switch
camera, `Tab` to cycle the lead character, and `I` to open the inventory. You
can rebind keys in the `key_map` section of `campaign.ron`.

## Step 7: Package It

When you are ready to share, create a single archive:

```bash
cargo run -p acrux-cli -- campaign package campaigns/lantern_hollow lantern_hollow.tar.gz
```

`package` validates first and refuses to archive an invalid campaign. The output
path must be outside the campaign directory. The archive includes a SHA-256
manifest.

Someone else installs it into their campaigns directory with:

```bash
cargo run -p acrux-cli -- campaign install lantern_hollow.tar.gz campaigns
```

This verifies the archive and unpacks it to `campaigns/lantern_hollow/`.

## Where to Go Next

- Add procedural trees, boulders, and `.glb` overrides:
  [Author Procedural Objects and GLB Overrides](../how-to/author_procedural_objects_and_glb_overrides.md).
- Look up every field and range:
  [Procedural Objects and Wind RON Reference](../reference/procedural_objects_and_wind_ron_reference.md).
- Edit the same campaign visually:
  [Create a Campaign with the SDK UI](create_a_campaign_with_the_sdk_ui.md).
  Both tools read and write the same files, so you can switch freely.
