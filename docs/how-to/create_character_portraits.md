# Create Character Portraits

Step-by-step recipes for adding 2D HUD portrait images, lore files, and
per-character identity fields to Acrux characters. For the full character data
schema see `crates/acrux-domain/src/party.rs`.

## 1. Place the Portrait Image in the Campaign

Portrait images must live under `assets/portraits/` inside the campaign root.
Supported formats are PNG, JPEG, and WebP.

```text
my_campaign/
  assets/
    portraits/
      roland.png
      wren.jpg
  data/
    characters.ron
```

The path stored in `characters.ron` is always campaign-relative and must not
contain `..` traversal segments.

## 2. Set `portrait_path` on the Character Definition

Open `data/characters.ron` and add `portrait_path` to the character entry. The
optional `portrait_color` RGB tuple is kept as a tint fallback when the image is
missing or the client runs headlessly.

```ron
(
    id: "roland",
    in_party: true,
    sex: Male,
    alignment: Good,
    portrait_path: Some("assets/portraits/roland.png"),
    portrait_color: (0.24, 0.34, 0.54),
    description: "Sworn knight-errant of the frontier watch.",
    // ...remaining fields
)
```

Omit `portrait_path` (or write `portrait_path: None`) to use only the color
swatch.

## 3. Use the SDK Portrait Picker (Recommended)

The SDK Characters tab provides a visual portrait picker that handles path
validation automatically.

1. Open the campaign in `acrux-sdk`.
2. Navigate to the **Party** tab (Characters list on the left).
3. Select the character you want to edit.
4. In the right **Character Inspector** panel, under **HUD Portrait**, click
   **Select Portrait...**
5. The portrait picker window opens and scans `assets/portraits/` for supported
   images. Use the search box to filter by filename.
6. Click an image thumbnail to select it; the campaign-relative path is written
   to `portrait_path` immediately.
7. Use **Import...** to copy an external file into `assets/portraits/` and
   select it in one step.
8. Use **Clear** to remove the portrait and fall back to the color swatch.

The picker never allows absolute paths or traversal outside the campaign root.

## 4. Set Character Identity Fields

The following optional fields appear alongside `portrait_path` in
`characters.ron` and in the SDK Characters form:

| Field         | Type                            | Purpose                                     |
| ------------- | ------------------------------- | ------------------------------------------- |
| `sex`         | `Male`, `Female`, or `Other`    | Displayed in character sheet identity line  |
| `alignment`   | `Good`, `Neutral`, or `Evil`    | Enforced by equipment restriction checks    |
| `description` | String, max 140 characters      | Short bio shown in the character sheet      |
| `lore_file`   | Optional campaign-relative path | Path to an external RON file with full lore |

```ron
(
    id: "seraphine",
    in_party: true,
    sex: Female,
    alignment: Good,
    portrait_path: Some("assets/portraits/seraphine.png"),
    portrait_color: (0.86, 0.80, 0.55),
    description: "Devoted healer of the Dawnward Sanctuary.",
    lore_file: Some("data/lore/seraphine.ron"),
    // ...remaining fields
)
```

## 5. Create a Lore File

Lore files are stored separately from `characters.ron` so long backstory prose
does not clutter the main data file. The conventional path is
`data/lore/<character_id>.ron`.

```ron
// data/lore/roland.ron
(
    backstory: "Born to a garrison family along the Silver March, Sir Roland
swore his knightly oath before the eastern watchtowers fell silent. He leads
the expedition to reclaim lost outposts and keep faith with the frontier
settlements.",
    profile: (
        title: "Knight-Errant of the Silver March",
        archetype: "Stalwart Guardian",
        core_motivation: "Protect the frontier settlements and restore the watch.",
        combat_style: "Shield-and-longsword frontline anchor.",
    ),
)
```

In the SDK, with `lore_file` set, the **Character Inspector** shows inline
editors for each `profile` field and the `backstory` text area, with an explicit
**Save Lore** button that writes the file when dirty.

To create a lore file for a character that does not have one yet, click **Create
Lore File** in the **Lore / Bio Editor** section of the inspector. The SDK
creates `data/lore/<character_id>.ron` with default values and sets `lore_file`
automatically.

## 6. Verify the Portrait in-Game

The HUD portrait strip renders each party member's 2D portrait (or color swatch)
at 64 px height, overlaid with an `F1`-`F6` hotkey badge.

The Character Sheet (press `I`, then switch to the **Bio** tab) shows:

- Left column: live 3D render of the character's game model wearing current
  equipment. Drag horizontally to rotate.
- Center column: identity line (`Sex Race Class - Level N (Alignment)`) plus the
  `description` and a **Stats / Bio** toggle.
- **Bio** tab: lore `profile` fields in a two-column grid, then the `backstory`
  as wrapped prose.

## 7. Validate and Package

```bash
cargo run -p acrux-cli -- validate data/test_campaign
```

A missing portrait file referenced by `portrait_path` is reported as an error.
An unset `portrait_path` is not an error; the color swatch is a valid fallback.

```bash
cargo run -p acrux-sdk -- package data/test_campaign dist/my_campaign.zip
```

The packager recursively archives all non-hidden files under the campaign root,
including everything under `assets/portraits/` and `data/lore/`.
