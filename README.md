# Antares: Acrux

A party-based computer role-playing game (CRPG) with turn based combat. Data
driven with an SDK that is used to create custom campaigns. Users are able to
completely customize the campaign from characters to monsters to environments.
The successor to Antares it features improved graphics and NPC pathing.

- **Turn-based tactical combat** with party-based gameplay
- **Third-person, gridless exploration** with a free orbit camera and NavMesh
  movement
- **Character customization** with multiple races and classes
- **Campaign system** supporting modular, data-driven content
- **Per-campaign configuration** for graphics, audio, controls, and camera
  settings

## Requirements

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

## Building

```bash
cargo build --workspace
```

See `make help` for all available targets.
