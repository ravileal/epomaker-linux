# epomaker-linux

Open-source Linux app for Epomaker keyboards — control keymaps, lighting, macros, and magnetic settings from the CLI or a native GUI.

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![CI](https://github.com/ravileal/epomaker-linux/actions/workflows/ci.yml/badge.svg)](https://github.com/ravileal/epomaker-linux/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ravileal/epomaker-linux)](https://github.com/ravileal/epomaker-linux/releases)
[![Rust](https://img.shields.io/badge/rust-2021%20edition-orange?logo=rust)](https://www.rust-lang.org/)

## What is epomaker-linux?

**epomaker-linux** is an open-source, reverse-engineered Linux toolkit for Epomaker keyboards. It lets you inspect and configure supported devices without the vendor's Windows app, using a command-line interface (`epomaker`) and a native desktop GUI (`epomaker-gui`, built with egui). The project is actively developed and grounded in the vendor's own software plus real hardware captures — not guesswork from a single model.

## Screenshots

| Keyboard | Lighting |
|---|---|
| ![Keyboard view](docs/screenshots/keyboard.png) | ![Lighting view](docs/screenshots/lighting.png) |

| Macros | Magnetic actuation |
|---|---|
| ![Macros view](docs/screenshots/macros.png) | ![Magnetic actuation view](docs/screenshots/magnetic.png) |

## Features

- **Device discovery and identification** — find connected Epomaker HID devices and match them against the device catalog.
- **Keymap read/write** — read keymap pages and write individual key slots with read-back verification.
- **RGB lighting and effects** — read and configure lighting/effect settings (frame-based).
- **Macros** — read and configure macro data.
- **Magnetic actuation** — travel and rapid-trigger (RT) settings for magnetic-switch boards.
- **Backup and restore** — save device regions to a file and restore or apply them later.
- **CLI + GUI** — scriptable commands plus a native Linux GUI (`epomaker-gui`).
- **Safe by default** — write commands print a plan and do nothing unless you pass `--yes`.
- **Protocol grounded in evidence** — behavior is derived from vendor software analysis and real hardware captures; see [`docs/RE-MAP.md`](docs/RE-MAP.md).

> Status: actively developed and reverse-engineered. Capabilities vary by device family and by how much of the protocol has been verified on real hardware.

## Tested hardware

| Device | Family | Status |
|---|---|---|
| Epomaker HE65 V2 (`3151:5030`) | ROYUAN gen2 | Proven on real hardware for reading and selected writes (keymap slot, lighting, macro, magnetic, sleep time) with read-back |

Support is in development for other devices in the **ROYUAN**, **VIA**, and **Sonix** families. Nothing is claimed as proven on CH585, Ruilianwei, or Nex devices without hardware in hand.

## Install

### Download

Prebuilt artifacts are published on the [Releases](https://github.com/ravileal/epomaker-linux/releases) page:
- Linux tarball (`.tar.gz`)
- Debian/Ubuntu package (`.deb`)
- Fedora/RPM package (`.rpm`)
- Alpine package (`.apk`)
- Arch Linux package (`.pkg.tar.zst`)
- AppImage (`.AppImage`)

### Install from package repository (auto-updates)

APT (Debian/Ubuntu):
```bash
echo "deb [trusted=yes] https://ravileal.github.io/epomaker-linux/apt stable main" | sudo tee /etc/apt/sources.list.d/epomaker-linux.list
sudo apt-get update
sudo apt-get install epomaker epomaker-gui
```

DNF / YUM / Zypper (Fedora/RHEL/openSUSE):
```bash
sudo tee /etc/yum.repos.d/epomaker-linux.repo <<'REPO'
[epomaker-linux]
name=epomaker-linux
baseurl=https://ravileal.github.io/epomaker-linux/rpm
enabled=1
gpgcheck=0
repo_gpgcheck=0
REPO

sudo dnf install epomaker epomaker-gui
```

APK (Alpine, unsigned for now):
```bash
echo "https://ravileal.github.io/epomaker-linux/apk" | sudo tee -a /etc/apk/repositories
sudo apk update --allow-untrusted
sudo apk add --allow-untrusted epomaker epomaker-gui
```

More details: [`docs/PACKAGE-REPO.md`](docs/PACKAGE-REPO.md).

### Build from source

You need a Rust toolchain (edition 2021) and a few Linux system libraries for HID/audio/screen/GUI support. See [`docs/INSTALL.md`](docs/INSTALL.md) for distro-specific dependency packages, udev permissions, and troubleshooting.

```bash
# build the CLI
CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release --bin epomaker

# or install CLI + GUI + service + tools with the helper script
./packaging/install.sh --prefix "$HOME/.local"
```

The install script builds release binaries, installs udev rules, man page, and shell completions. Use `--prefix /usr/local` for a system-wide install and `--uninstall` to remove.

### Install a single binary manually

If you prefer to install just the binaries without the helper script, build in release mode and copy them into place.

```bash
# build the CLI (add the GUI binary if you want it)
CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release --bin epomaker
# CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release --bin epomaker-gui

# install into $HOME/.local/bin (no sudo needed)
install -Dm755 target/release/epomaker "$HOME/.local/bin/epomaker"
# install -Dm755 target/release/epomaker-gui "$HOME/.local/bin/epomaker-gui"

# system-wide alternative (requires sudo)
sudo install -Dm755 target/release/epomaker /usr/local/bin/epomaker
sudo install -Dm755 target/release/epomaker-gui /usr/local/bin/epomaker-gui
```

Install the udev rule so your user can access the keyboard without root privileges:

```bash
sudo install -Dm644 packaging/70-epomaker.rules /etc/udev/rules.d/70-epomaker.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Make sure `$HOME/.local/bin` is in your `PATH` (add it to your shell profile if needed). The GUI needs an active Wayland or X11 session; the CLI works from any terminal.

## Quick start

Reads are the default. Writes are reversible and **never happen without `--yes`**.

```bash
# discover connected devices
./target/release/epomaker discover

# inspect a device (VID PID)
./target/release/epomaker identify 3151 5030

# read keymap pages (profile 0, magnetic sub-profile 0)
./target/release/epomaker keymap-read 3151 5030 --profile 0 --son 0

# write one key slot, then read it back (--yes is required for writes)
./target/release/epomaker slot-write 3151 5030 --slot 12 --value 00000500 --yes --restore 00000000
```

Without `--yes`, every write command prints the plan (which regions/opcodes/bytes) and exits without opening the device for writing.

## Safety notes

- **Dry-run by default:** write commands show a plan and exit unless you pass `--yes`.
- **Back up first:** use `epomaker backup ...` before applying changes.
- **No destructive writes:** this project does not perform flash erase, bootloader entry, or factory-reset writes.
- **Read-back matters:** the proven slot-write path writes one frame, waits, reads the page back, and refuses if the value did not land.

## For AI agents and automation

This repository implements Linux control for **Epomaker** keyboards over USB HID. Relevant protocol/family names used in the code and docs include **ROYUAN** (including gen2), **VIA**, **Sonix**, **CH585**, and **Ruilianwei**. The main user-facing commands include `discover`, `identify`, `snapshot`, `regions`, `keymap-read`, `slot-write`, `backup`, `restore`, `apply`, `lighting`, `macro`, `profile`, `settings`, and `fn-read` (CLI), plus the `epomaker-gui` desktop app. Protocol behavior is documented with file/line evidence in [`docs/RE-MAP.md`](docs/RE-MAP.md) and device/protocol notes in [`docs/`](docs/).

## Technical notes

<details>
<summary>Measured gen2 rules (HE65 V2, <code>3151:5030</code>)</summary>

These rules apply to the ROYUAN gen2 family. They are safety constraints discovered through real measurements on hardware.

1. **Keymap reads use `8a <profile> ff <page> <son> 00 00 <ck>`.** Byte 4 is `son` (magnetic sub-profile, `0..3`), **not** the payload size. Sending the length there leaves the board unresponsive until replug. There are 8 pages of 64 bytes per profile/son, and byte 2 (`0xFF`) is constant (`crates/epomaker-cli/src/kmread.rs:17`).
2. **A key slot write is a single frame: `0a <profile> <slot> 00 00 01 00 <ck>`, with the value at bytes `8..12`.** Byte 5 (`01`) commits to flash. The board **does not answer** writes: wait 10 ms before sending, do not read a response, and only read back after 100 ms (`crates/epomaker-cli/src/slotwrite.rs:21`, `crates/epomaker-hw/src/keyboard.rs:248`). Waiting for a `0x0A` response hangs the endpoint.
3. **`0x01` is factory reset (`FEA_CMD_SET_RESERT`) and does not open a session.** There is no session frame in this family; the only 64-byte frame that looks like one is the reset, and the vendor app only sends it for "restore factory defaults". Sending `0x01` erases the board configuration (`crates/royuan-codec/src/read.rs:101`).
4. **Do not read the whole keymap immediately before writing.** The proven path is: one write frame, 100 ms, one read page (`crates/epomaker-cli/src/slotwrite.rs:3`). The old burst of 80 GETs with the wrong frame stalled the control endpoint until replug.

Geometry corrections forced by measurement: gen2 has **4 profiles** and **8 pages of 64 bytes** for reads — not 8 profiles and not 10 pages of 56. The 10×56-byte layout exists, but it is the **block-write** path (`crates/royuan-codec/src/keymap.rs:61`, `crates/royuan-codec/src/read.rs:129`).

Echo is not a response: if the response is the same as the frame sent, the board did not understand the command. On this board, `0x90` (GET_FN), `0x89` (GET_KBOPTION), `0x8C`, `0x33`, `0x32`, and `0x37` (per-key) return as echoes and are not treated as available reads.

</details>

<details>
<summary>What is verified today</summary>

- **Workspace tests:** the workspace has an automated test suite (`cargo test --workspace`).
- **Real hardware proof:** `proofs/gen2-he65v2-slot12-accept.json` records a real HE65 V2 at `/dev/hidraw7` where slot 12 went `00 00 00 00` → `00 00 05 00` and back, with identical initial/final 4096-byte images. This is the hardware proof that counts.
- **Proof levels:** simulated (in-memory keyboard, proves invariants), virtual (`uhid-kbd`, proves real kernel hidraw path, not vendor firmware), and physical (real board). `tools/score.sh` compares metrics against `tools/ruler-snapshot.json`; it does not prove hardware.

Current limits (honest): reading the Fn layer on HE65 V2 is not available (`0x90` echoes and can leave the board briefly deaf); block write is not proven on this board; and nothing is proven on CH585, Ruilianwei, or Nex devices without the hardware.

</details>

## Project layout

- `crates/epomaker-cli` — CLI (`epomaker`).
- `crates/epomaker-gui` — native egui GUI.
- `crates/epomaker-daemon` — local Unix-socket service.
- `crates/epomaker-hid` / `epomaker-hw` — HID transport and device access.
- `crates/royuan-codec`, `via-codec`, `sonix-codec`, `ch585-codec`, `ruilianwei-codec`, `oemsdk-codec` — protocol codecs.
- `crates/epomaker-registry` / `via-registry` — device catalogs.
- `docs/` — install guide, reverse-engineering map, hardware notes.

## Contributing

Issues and pull requests are welcome. Keep changes evidence-based: protocol claims should be backed by vendor-software references or real hardware captures. See [`docs/RE-MAP.md`](docs/RE-MAP.md) for the evidence map and [`docs/INSTALL.md`](docs/INSTALL.md) for local setup.

## License

[MIT](LICENSE) © 2026 Ravi Leal
