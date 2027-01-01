# Antares: Acrux

A party-based, data-driven 3D computer role-playing game (CRPG) and campaign
creation platform written in Rust on Bevy `0.20`. As the successor to Antares,
Acrux combines classic party RPG progression with gridless 3D exploration,
Recast NavMesh pathfinding, turn-based tactical combat, sandboxed Rhai
scripting, and a visual Campaign Builder SDK.

## Features

- **Party-based exploration and dual cameras**: Control a lead character and up
  to five companions, switching live between a Third-Person follow/orbit camera
  and an Isometric Tactical camera with occluder cutaway.
- **Gridless turn-based tactical combat**: Continuous meter/foot movement
  budgets (`1.5 m = 5 ft`), Action / Bonus Action / Reaction economy,
  Opportunity Attacks, 3D Line-of-Sight raycasts, feats, maneuvers, metamagic,
  ally/hostile/AoE spell targeting, and searchable defeated bodies.
- **Procedural worlds, objects, and WFC dungeons**: Deterministic chunked
  heightmap terrain with triplanar PBR WESL splatmaps, multi-layer GPU-instanced
  wind-swaying grass with party trampling, genre-agnostic procedural trees,
  shrubs, boulders, buildings, and articulated characters/monsters (`Biped`,
  `MultiLegged`, `Serpentine`, `Amorphous`) sharing `wind_common.wesl` with
  per-model `.glb` overrides, day/night sky cycles, authorial terrain stamps
  (flattened pads, roads, water), and 3D Wave Function Collapse (WFC) `.glb`
  dungeons.
- **3D NavMesh pathfinding and ambient AI**: Tiled Recast NavMesh baking from
  Avian3D colliders, `landmass` crowd steering, companion formation following,
  and wandering/patrolling NPCs and monsters with sight and hearing perception.
- **Data-driven RPG rules and campaigns**: Author races, classes, multiclassing,
  feats, skills, proficiencies, items, spells, quests, skill-check dialogues,
  companion approval and banter, strongholds, calendars, stat/level curves, and
  per-campaign key maps in RON (`campaign.ron`, `config.ron`, `data/*.ron`).
- **Sandboxed Rhai scripting**: Event hooks for area triggers, interactables,
  dialogues, quests, and stronghold sieges executed inside a sandboxed `rhai`
  runtime.
- **Visual Campaign Builder SDK and CLI**: Desktop Campaign Builder
  (`acrux-sdk --features gui`) with schema-driven forms, 3D area preview and
  NavMesh overlay, GLTF `.glb` inspector, and Rhai script editor/wizard,
  alongside `acrux-cli` for scaffolding, validation, and `.tar.gz` campaign
  packaging.

## Workspace Layout

| Crate                                   | Purpose                                                                                                                   |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| [acrux-domain](crates/acrux-domain)     | Engine-independent RPG rules, RON content schemas, and path security.                                                     |
| [acrux-protocol](crates/acrux-protocol) | Authoritative `GameCommand`, `GameEvent`, and `GameSnapshot` types.                                                       |
| [acrux-script](crates/acrux-script)     | Sandboxed Rhai scripting engine and campaign hook dispatch.                                                               |
| [acrux-sim](crates/acrux-sim)           | Deterministic RPG, combat, quest, dialogue, economy, and stronghold simulation.                                           |
| [acrux-terrain](crates/acrux-terrain)   | Deterministic heightmap terrain, stamps, biome scatter, and WFC dungeon layouts.                                          |
| [acrux-nav](crates/acrux-nav)           | Tiled Recast NavMesh baking and `landmass` crowd steering.                                                                |
| [acrux-sdk](crates/acrux-sdk)           | Campaign loader, validator, scaffolder, packager, fixture builders, and optional GUI Campaign Builder (`--features gui`). |
| [acrux-client](crates/acrux-client)     | Bevy `0.20` 3D game client and `--headless-verify` gameplay verifier.                                                     |
| [acrux-cli](crates/acrux-cli)           | CLI for campaign `init`, `validate`, `package`, `install`, and fixture generation.                                        |

## Requirements

- Rust toolchain supporting edition `2024` and Cargo resolver `3`

### Linux

Several system development libraries must be installed before building.

**Fedora / RHEL / CentOS Stream:**

```bash
make install-deps-fedora
```

or manually:

```bash
sudo dnf install -y \
    alsa-lib-devel \
    libudev-devel \
    vulkan-loader-devel \
    libxkbcommon-devel \
    wayland-devel \
    libX11-devel \
    libXcursor-devel \
    libXrandr-devel \
    libXi-devel \
    fontconfig-devel \
    dbus-devel
```

**Ubuntu / Debian:**

```bash
sudo apt-get install -y \
    libasound2-dev \
    libudev-dev \
    libvulkan-dev \
    libxkbcommon-dev \
    libwayland-dev \
    libx11-dev \
    libxcursor-dev \
    libxrandr-dev \
    libxi-dev \
    libfontconfig-dev \
    libdbus-1-dev
```

See [docs/how-to/linux_dependencies.md](docs/how-to/linux_dependencies.md) for
the full package-to-crate mapping.

## Building and Running

```bash
cargo build --workspace
```

Common `Makefile` targets (run `make help` for the full list):

| Command                | Description                                                                                                    |
| ---------------------- | -------------------------------------------------------------------------------------------------------------- |
| `make run-outdoor`     | Launch `acrux-client` in `data/test_campaign` (`outdoor_meadow`).                                              |
| `make run-dungeon`     | Launch `acrux-client` in `data/test_campaign` (`dungeon_crypt`).                                               |
| `make run-sdk`         | Launch the visual Campaign Builder (`acrux-sdk`) on `data/test_campaign`.                                      |
| `make validate`        | Validate `data/test_campaign` with `acrux-cli`.                                                                |
| `make verify-headless` | Run headless NavMesh and gameplay verification on both test areas.                                             |
| `make megalint`        | Run `fmt`, `check`, `clippy -D warnings`, `nextest`, doctests, campaign validation, and headless verification. |

## Campaign CLI

```bash
# Scaffold a new playable campaign
cargo run -p acrux-cli -- campaign init my_campaign --name "My Campaign"

# Validate a campaign directory (add --deny-warnings for strict CI)
cargo run -p acrux-cli -- campaign validate data/test_campaign

# Package a campaign archive with SHA-256 manifest
cargo run -p acrux-cli -- campaign package data/test_campaign test_campaign.tar.gz
```

Workspace settings for the Campaign Builder can be customized via
[sdk_config.yaml](sdk_config.yaml), `ACRUX_SDK_*` environment variables, or CLI
flags.

## Documentation

- [Tutorial: Create a Campaign with the CLI](docs/tutorials/create_a_campaign_with_the_cli.md)
- [Tutorial: Create a Campaign with the SDK UI](docs/tutorials/create_a_campaign_with_the_sdk_ui.md)
- [Linux Dependencies](docs/how-to/linux_dependencies.md)
- [Implementation Log](docs/explanation/implementation.md)
- [Acrux Implementation Plan](docs/explanation/acrux_implementation_plan.md)
- [Unified Procedural Object and WESL Wind Plan](docs/explanation/unified_procedural_objects_and_wind_plan.md)
- [Next Plans](docs/explanation/next_plans.md)

## License

Licensed under the Apache License, Version 2.0 (`Apache-2.0`).
