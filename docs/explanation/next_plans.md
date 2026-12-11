# Next Plans

Features we want to add. Nothing here is implemented yet.

## Camera and movement

- **Rotate the camera with Q and E.** Q rotates left and E rotates right, so the
  player can see what the party is getting into. WASD movement stays as it is,
  and R still opens rest. Today the view is rotated by dragging with the middle
  mouse button.
- **Key bindings are configurable per campaign.** The campaign's key map is part
  of the campaign metadata and is saved to disk with the campaign. It includes
  the two rotation keys. Today the keys are in the `controls` section of
  `config.ron`, so they move to the metadata. The combat keys for dash,
  disengage, end turn, and flee are fixed in code and join the key map too.

## Bodies

- **Bodies stay after a fight.** Slain monsters remain where they fell, held on
  the last frame of the death clip so they look dead. Today they are removed
  when the fight ends.
- **Bodies can be searched for loot.** The party can search a body and take what
  it carries. Today experience, coin, and items go to the party as soon as the
  fight is won.
- **Searchable loot is a campaign setting.** Each campaign chooses in its
  configuration whether loot is searched for on bodies or goes to the party when
  the fight is won.

## SDK navigation

Most of the campaign builder is consistent and feels clean, so leave the other
tabs alone. Only the Party and Stronghold tabs break the convention: each is one
long form instead of two columns.

- **Characters tab.** Rename the Party tab to Characters. List every available
  character in the left column and edit the selected one in the right. Each
  character has an "in party" check box that puts them in the starting party, as
  on the Antares characters tab. The others are recruitable: the player meets
  them in the world, and the party is managed at inns.
- **Stronghold tab.** Use the same two-column layout as the other tabs: a list
  on the left and the selected item on the right.

## Pause menu

- **Exit game button.** The Esc menu can save and load but cannot quit the game.
  Ask for confirmation before quitting.
- **Audio settings.** The player can set master, music, ambient, effects, and
  interface volume from the Esc menu, and the choice is remembered. Today the
  volumes come only from the campaign's `config.ron`.
- **Display settings.** The player can choose fullscreen or windowed, the window
  size, and the interface scale, and the choice is remembered.
- **Controls screen.** List what each key does and let the player change it in
  game. A new game starts with the campaign's key map. The player's changes are
  stored in the save game, and loading that save restores them. They never
  change the campaign on disk.

## Main menu and saving

- **Main menu.** A title screen with New Game, Load, and Quit. Today the game
  starts directly in the world.
- **Autosave and quicksave.** Save automatically when entering an area, and let
  the player save and load with one key each, so a defeat does not cost much
  progress.
