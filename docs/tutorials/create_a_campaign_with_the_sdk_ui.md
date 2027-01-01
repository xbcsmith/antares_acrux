# Create a Campaign with the SDK UI

In this tutorial you will use the visual Campaign Builder (`acrux-sdk`) to
create a new campaign, edit its content, place objects in the starting area,
validate it, playtest it, and package it. If you prefer a terminal, see
[Create a Campaign with the CLI](create_a_campaign_with_the_cli.md).

## What You Will Build

A small campaign called "Lantern Hollow" with an outdoor meadow that you
decorate yourself, a renamed party member, and a packaged archive.

## Before You Start

- A checkout of this repository that builds with `cargo build --workspace`. On
  Linux, install the system libraries first. See
  [Linux Dependencies](../how-to/linux_dependencies.md).
- A desktop session. The Campaign Builder is a native window.
- For playtesting, build the game client once so the builder can find it:

  ```bash
  cargo build -p acrux-client
  ```

## Step 1: Launch the Campaign Builder

The builder is behind the `gui` feature, so it is not built by default.

```bash
cargo run -p acrux-sdk --features gui
```

A window titled "Acrux Campaign Builder" opens with the message "Create a new
campaign or open a campaign folder."

Optional launch flags:

| Flag                     | Meaning                                         |
| ------------------------ | ----------------------------------------------- |
| `--campaign <dir>`       | Open this campaign at startup.                  |
| `--tab <title>`          | Start on a tab, for example `--tab Areas`.      |
| `--ui-scale <0.5-3.0>`   | Zoom the interface.                             |
| `--preview-radius <0-2>` | Terrain preview radius in chunks.               |
| `--client <path>`        | The `acrux-client` binary used for playtesting. |

Defaults can also be set in `sdk_config.yaml` or `ACRUX_SDK_*` environment
variables. Flags override environment variables, which override the file.

## Step 2: Create the Campaign

1. Click **New campaign...** in the top toolbar.
2. In the **New campaign** window, fill in:
   - **Name**: `Lantern Hollow`
   - **Id**: leave blank to derive it from the name (`lantern_hollow`), or type
     your own slug.
   - **Author**: your name.
3. Click **Choose...** next to **Folder** and pick the parent directory, for
   example `campaigns`. A line appears beneath the form:
   `Creates .../campaigns/lantern_hollow`.
4. Click **Create**.

**Create** stays disabled until you have a name and a folder. If the target
folder already has content, the window shows an error and nothing is written. On
success the new campaign opens automatically. It is the same template the CLI
creates, so it is already valid and playable.

## Step 3: Find Your Way Around

- The top toolbar has **New campaign...**, **Open...**, **Save**, **Undo**,
  **Redo**, and **Playtest From Cursor**. An orange `unsaved` marker appears
  when you have pending changes.
- The left column lists tabs: **Areas**, **Scripts**, one tab per content table
  (for example **Metadata**, **Config**, **Models**, **Characters**, **Items**,
  **Monsters**, **Classes**), and **Validation**.
- The centre shows the selected tab.

Shortcuts: `Ctrl`/`Cmd`+`S` saves, `Ctrl`/`Cmd`+`Z` undoes, and
`Ctrl`/`Cmd`+`Shift`+`Z` redoes. Closing the window or opening another campaign
with unsaved changes asks you to confirm first.

## Step 4: Edit Campaign Details

1. Open the **Metadata** tab. Change the description. Fields are generated from
   the schema, so you get text boxes, drop-downs, and pickers for ids instead of
   free-form RON.
2. Open the **Characters** tab. Select the second party member and change their
   name.
3. Click **Save** (or press `Ctrl`/`Cmd`+`S`).

Record tabs such as **Items** and **Models** have **Add**, **Duplicate**, and
**Delete** buttons for managing entries. References such as a character's model
or class are chosen from the ids that exist, which prevents most broken links.

## Step 5: Decorate the Starting Area

1. Open the **Areas** tab. Select `start` in the area list. A 3D preview of the
   terrain appears.
2. Navigate the view: left click uses the current tool, right drag orbits, and
   middle drag (or `Shift` + right drag) pans.
3. Pick a tool from the **Tool** list on the left:

   | Tool           | What it does                                              |
   | -------------- | --------------------------------------------------------- |
   | Select / move  | Select and drag placed objects; sets the playtest cursor. |
   | Flatten pad    | Level a circle of ground, with radius and falloff.        |
   | Road spline    | Click to lay a road of a chosen width.                    |
   | Pin WFC cell   | Pin a cell for dungeon (WFC) areas.                       |
   | Place asset    | Put a model into the area.                                |
   | Waypoint       | Add a waypoint.                                           |
   | Patrol route   | Draw a patrol route for a wandering actor.                |
   | Trigger volume | Draw a trigger volume with two clicks.                    |

4. To add scenery, find `boulder` or `oak_tree` in the **Models** list under the
   tools and drag it into the view, or click it and use **Place asset**.
5. Select **Flatten pad**, set a radius, and click to level a spot for a
   building or camp.
6. Use **Delete** in the right-hand panel to remove a selected object, or
   **Delete area** to remove the whole area.

Every change is undoable. Save when you are happy.

## Step 6: Validate

1. Open the **Validation** tab and click **Validate**.
2. The summary line shows the counts, such as `0 error(s), 0 warning(s)`.
   Findings are listed below it. Validation checks the campaign as it would be
   once saved, so you can run it before saving.

Fix errors before packaging. Common causes are an id that points at a model,
class, or area that no longer exists.

## Step 7: Playtest

1. In the **Areas** tab, use **Select / move** and click where you want the
   party to start. Every click sets the playtest cursor.
2. Click **Playtest From Cursor** in the toolbar, or the same button in the area
   panel.

The builder saves first, because the client reads from disk, then launches
`acrux-client` in that area at the cursor. The status bar shows
`Playtesting start`. If it reports `Could not start ...`, build the client
(`cargo build -p acrux-client`) or point `--client` or `client_path` at it.

## Step 8: Package

On the **Validation** tab:

- **Save and package...** saves, validates, and writes a `.tar.gz` archive with
  a SHA-256 manifest to a location you choose.
- **Install package...** unpacks someone else's archive into a campaigns folder.

## Where to Go Next

- Add procedural trees, boulders, and `.glb` overrides:
  [Author Procedural Objects and GLB Overrides](../how-to/author_procedural_objects_and_glb_overrides.md).
- Work on the same files from a terminal:
  [Create a Campaign with the CLI](create_a_campaign_with_the_cli.md). Both
  tools read and write the same files, so you can switch freely.
