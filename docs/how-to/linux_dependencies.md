# Linux System Dependencies

This project uses Bevy (game engine), egui/eframe (GUI), rodio (audio), and rfd
(file dialogs). These crates link against several system libraries that must be
present before `cargo build` will succeed on Linux.

## Fedora / RHEL / CentOS Stream

Run the Makefile target to install all required packages in one step:

```bash
make install-deps-fedora
```

This is equivalent to:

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

## Ubuntu / Debian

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

## Package to crate mapping

| System package        | Crate         | Purpose                         |
| --------------------- | ------------- | ------------------------------- |
| `alsa-lib-devel`      | `alsa-sys`    | ALSA audio backend for `rodio`  |
| `libudev-devel`       | `libudev-sys` | Input device enumeration (Bevy) |
| `vulkan-loader-devel` | `ash`         | Vulkan rendering backend (Bevy) |
| `libxkbcommon-devel`  | `xkbcommon`   | Keyboard layout (Wayland/X11)   |
| `wayland-devel`       | `wayland-sys` | Wayland windowing               |
| `libX11-devel`        | `x11`         | X11 windowing                   |
| `libXcursor-devel`    | `x11-dl`      | X11 cursor support              |
| `libXrandr-devel`     | `x11-dl`      | X11 display configuration       |
| `libXi-devel`         | `x11-dl`      | X11 input extension             |
| `fontconfig-devel`    | `fontconfig`  | System font discovery           |
| `dbus-devel`          | `dbus`        | D-Bus portals for `rfd` dialogs |

## Verification

After installing, confirm pkg-config can locate ALSA before building:

```bash
pkg-config --modversion alsa
```

Expected output: a version string such as `1.2.16`.

Then build normally:

```bash
cargo build --workspace
```
