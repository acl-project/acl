<div align="center">
        <img src="assets/icons/launcher.svg" width="128" height="128" alt="Adwaita Craft Launcher" />
        <h1>ACL - Adwaita Craft Launcher</h1>
        <p>A native GNOME-style Minecraft launcher built with GTK 4, libadwaita, and Relm4.</p>
        <p>
            <a href="https://github.com/acl-project/acl/releases">
                <img src="https://img.shields.io/github/v/release/acl-project/acl?include_prereleases style=flat-square" alt="Release" />
            </a>
            <a href="https://github.com/acl-project/acl/actions/workflows/ci.yaml">
                <img src="https://img.shields.io/github/actions/workflow/status/acl-project/acl/ci.yaml?branch=main&style=flat-square&label=CI" alt="CI" />
            </a>
            <a href="LICENSE">
                <img src="https://img.shields.io/github/license/acl-project/acl?style=flat-square" alt="License" />
            </a>
        </p>
</div>

> **Disclaimer**  
> NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.

## Screenshots

<table>
    <tr>
        <td><img src="docs/screenshots/home-light.png" alt="Home (Light)" /></td>
        <td><img src="docs/screenshots/home-dark.png" alt="Home (Dark)" /></td>
    </tr>
    <tr>
        <td align="center">Home (Light)</td>
        <td align="center">Home (Dark)</td>
    </tr>
    <tr>
        <td><img src="docs/screenshots/download.png" alt="Download Center" /></td>
        <td><img src="docs/screenshots/instances.png" alt="Instances" /></td>
    </tr>
    <tr>
        <td align="center">Download Center (Modrinth &amp; CurseForge)</td>
        <td align="center">Instances</td>
    </tr>
</table>

## Features

### Designed for Modern Linux Desktops

- **Native GNOME & libadwaita UI**: Built from the ground up with GTK 4, libadwaita, and Relm4, following GNOME HIG with seamless light/dark theme integration and English / Simplified Chinese localization.
- **100% Non-Blocking Downloads**: Every game, loader, mod, modpack, and Java download runs asynchronously in the built-in **Tasks** view — zero blocking progress popups, so you can keep browsing and managing instances without interruption.
- **Strict Single-Window Experience**: Dialogs are intentionally restrained and strictly **in-app** (using libadwaita in-window dialogs and navigation views). ACL never spawns detached top-level popup windows outside the main window.
- **First-Class Wayland & Tiling WM Support**: Thanks to native GTK 4 Wayland support and a strict single-window architecture with no stray popup windows, ACL behaves cleanly on Wayland and tiling window managers (Hyprland, Sway, Niri, etc.) with zero floating-window chaos.
- **No Plaintext Credentials on Disk**: Microsoft OAuth tokens are stored strictly in the system keyring (Secret Service) with automatic token refresh, and are **never** written to disk in plaintext — if keyring storage is unavailable, ACL fails safely instead of falling back to plaintext files.

### Complete Minecraft Workflow

- **Mod Loaders & Modpacks**: Vanilla, Fabric, Quilt, Forge, and NeoForge support, plus Modrinth and Curseforge modpack installation.
- **Integrated Download Center**: Browse and download Mods, Modpacks, Resource Packs, and Shaders from Modrinth and CurseForge, with manual download fallback and BMCLAPI mirror support.
- **Built-in Java Management**: Auto-detect local Java runtimes or download Adoptium and Azul Zulu builds directly inside the launcher.
- **Isolated Instances**: Per-instance directories with customizable memory, JVM arguments, launch environment, discrete GPU selection, and daily file logging.

## Installation

Download the latest packages from the [GitHub Releases](https://github.com/acl-project/acl/releases) page.

> **Note**  
> ACL uses newer GTK 4 (`>= 4.22`) and libadwaita (`>= 1.9`) APIs. If you are on an older LTS Linux distribution, please use **Flatpak**.

### Flatpak (Recommended)

Works on virtually any Linux distribution with Flatpak installed:

```bash
flatpak install --user adwaita-craft-launcher-x86_64.flatpak
flatpak run io.github.acl_project.AdwaitaCraftLauncher
```

### AppImage (Portable)

No installation required and compatible across distributions:

```bash
chmod +x adwaita-craft-launcher-x86_64.AppImage
./adwaita-craft-launcher-x86_64.AppImage
```

### Arch Linux (`.pkg.tar.zst`)

```bash
sudo pacman -U adwaita-craft-launcher-*.pkg.tar.zst
```

### Debian / Ubuntu (`.deb`)

Requires Ubuntu 26.04+ or Debian Testing/Sid (GTK `>= 4.22`, libadwaita `>= 1.9`):

```bash
sudo apt install ./adwaita-craft-launcher_*.deb
```

### Fedora (`.rpm`)

Requires Fedora 44+ (GTK `>= 4.22`, libadwaita `>= 1.9`):

```bash
sudo dnf install ./adwaita-craft-launcher-*.rpm
```


## Building from Source

### 1. Install System Dependencies

Before building this project, make sure your environment meets the following requirements:

- **Rust**: latest stable toolchain (supporting `edition = "2024"`)
- **GTK 4** (`>= 4.22`) and **libadwaita** (`>= 1.9`) development libraries
- **GLib / libxml2 tools**: `glib-compile-resources` and `xmllint` (for compiling embedded icon resources)

> **Note**  
> Because ACL uses newer GTK 4.22 and libadwaita 1.9 APIs, older LTS distributions may not ship sufficiently recent versions in their default repositories.

**Arch Linux:**

```bash
sudo pacman -S --needed base-devel pkgconf gtk4 libadwaita openssl libsecret libxml2
```

**Fedora (44+):**

```bash
sudo dnf install -y gcc pkg-config gtk4-devel libadwaita-devel openssl-devel libsecret-devel libxml2
```

**Ubuntu (26.04+):**

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev libsecret-1-dev libxml2-utils
```

### 2. Build and Run

Clone the repository:

```bash
git clone https://github.com/acl-project/acl.git
cd acl
```

Run in development mode:

```bash
cargo run
```

Build the release version:

```bash
cargo build --release
```

### 3. Development and Code Quality

This project uses `pre-commit` to automatically run `cargo fmt` and `cargo clippy` checks before each commit.

Install the pre-commit hooks:

```bash
pre-commit install
```

Run the checks manually:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

This project is open source under the GPL-3.0 license. See `/LICENSE` for details.