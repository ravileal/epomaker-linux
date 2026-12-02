#!/usr/bin/env bash
# install.sh — build and install epomaker into a prefix.
#
#   ./packaging/install.sh                     # /usr/local, builds release
#   ./packaging/install.sh --prefix "$HOME/.local"
#   sudo ./packaging/install.sh                # system install + udev reload
#   ./packaging/install.sh --uninstall --prefix /usr/local
#
# The build always runs as the invoking user with CARGO_BUILD_JOBS=3 and
# nice -n 15. Installation copies the six shipped binaries, the udev rule, the
# man page, both shell completions and the docs. Every run writes
# $PREFIX/share/epomaker/installed-files.txt, which --uninstall consumes, so a
# half-finished install can always be removed and a second run is a no-op.
set -euo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$SCRIPT_DIR/.." && pwd)

PREFIX=/usr/local
UNINSTALL=0
DO_BUILD=1
VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/Cargo.toml" | head -1)
VERSION=${VERSION:-0.1.0}

BINS=(epomaker epomakerd epomaker-accept epomaker-gui epomaker-sensors uhid-kbd)

usage() {
    cat <<'EOF'
install.sh — build and install epomaker

  --prefix PATH   install under PATH (default: /usr/local)
  --uninstall     remove the files recorded by a previous install
  --no-build      skip `cargo build --release` (use the existing target/)
  -h, --help      show this help

Build deps: rustc + cargo, pkg-config, libudev, libpulse, libpipewire-0.3.
ImageMagick (magick or convert) is optional. The udev rule goes to
/etc/udev/rules.d for /usr and /usr/local, and to PREFIX/etc/udev/rules.d
otherwise (self-contained prefix, no system write).
EOF
}

die() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

note() {
    printf '  %s\n' "$*"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || die "--prefix needs a path"
            PREFIX=$2
            shift 2
            ;;
        --prefix=*)
            PREFIX=${1#--prefix=}
            shift
            ;;
        --uninstall)
            UNINSTALL=1
            shift
            ;;
        --no-build)
            DO_BUILD=0
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            die "unknown argument: $1 (see --help)"
            ;;
    esac
done

# Absolute, no trailing slash, so the manifest paths are stable.
PREFIX=$(readlink -f -- "$PREFIX" 2>/dev/null || printf '%s' "$PREFIX")
PREFIX=${PREFIX%/}
[ -n "$PREFIX" ] || die "prefix resolved to an empty path"
[ "$PREFIX" = "/" ] && die "refusing to install directly into / — pass --prefix"

BIN_DIR=$PREFIX/bin
MAN_DIR=$PREFIX/share/man/man1
BASH_DIR=$PREFIX/share/bash-completion/completions
ZSH_DIR=$PREFIX/share/zsh/site-functions
DOC_DIR=$PREFIX/share/doc/epomaker
STATE_DIR=$PREFIX/share/epomaker
MANIFEST=$STATE_DIR/installed-files.txt

case "$PREFIX" in
    /usr|/usr/local) UDEV_DIR=/etc/udev/rules.d ;;
    *) UDEV_DIR=$PREFIX/etc/udev/rules.d ;;
esac
RULE_DEST=$UDEV_DIR/70-epomaker.rules

find_cargo() {
    if [ -n "${CARGO:-}" ] && [ -x "${CARGO}" ]; then
        printf '%s\n' "$CARGO"
        return 0
    fi
    if command -v cargo >/dev/null 2>&1; then
        command -v cargo
        return 0
    fi
    # Under sudo, cargo usually lives in the invoking user's home.
    local home
    for home in "${HOME:-}" "${SUDO_USER:+$(getent passwd "$SUDO_USER" | cut -d: -f6)}"; do
        [ -n "$home" ] || continue
        if [ -x "$home/.cargo/bin/cargo" ]; then
            printf '%s\n' "$home/.cargo/bin/cargo"
            return 0
        fi
    done
    return 1
}

pkg_has() {
    pkg-config --exists "$1" 2>/dev/null
}

check_build_prereqs() {
    local missing=0

    local cargo
    if ! cargo=$(find_cargo); then
        note "cargo: MISSING — install rustup (https://rustup.rs) or your distro's cargo package"
        missing=1
    fi
    if ! command -v rustc >/dev/null 2>&1; then
        # rustup keeps rustc next to cargo; PATH need not include it.
        if [ -n "${cargo:-}" ] && [ -x "$(dirname -- "$cargo")/rustc" ]; then
            :
        else
            note "rustc: MISSING — install rustup (https://rustup.rs) or your distro's rust package"
            missing=1
        fi
    fi
    if ! command -v pkg-config >/dev/null 2>&1; then
        note "pkg-config: MISSING — Debian: pkg-config, Arch: pkgconf"
        missing=1
    else
        pkg_has libudev || { note "libudev: MISSING — Debian: libudev-dev, Arch: systemd-libs, Fedora: systemd-devel"; missing=1; }
        pkg_has libpulse || pkg_has libpulse-simple || { note "libpulse: MISSING — Debian: libpulse-dev, Arch: libpulse, Fedora: pulseaudio-libs-devel"; missing=1; }
        pkg_has libpipewire-0.3 || { note "libpipewire-0.3: MISSING (screen-sync) — Debian: libpipewire-0.3-dev, Arch: pipewire, Fedora: pipewire-devel"; missing=1; }
    fi
    if command -v magick >/dev/null 2>&1 || command -v convert >/dev/null 2>&1; then
        note "imagemagick: found (optional)"
    else
        note "imagemagick: not found (optional; only needed for image conversion helpers)"
    fi
    [ "$missing" -eq 0 ] || die "missing build prerequisites (see above)"
}

writable() {
    local path=$1
    while [ ! -e "$path" ]; do
        path=$(dirname -- "$path")
    done
    [ -w "$path" ]
}

SUDO=""
if [ "$(id -u)" -ne 0 ] && { ! writable "$PREFIX" || ! writable "$BIN_DIR"; }; then
    if command -v sudo >/dev/null 2>&1; then
        SUDO="sudo"
        note "prefix $PREFIX is not writable by $(id -un); using sudo for the copy"
    else
        die "prefix $PREFIX is not writable and sudo is not installed; pick --prefix"
    fi
fi

as_root() {
    if [ -n "$SUDO" ]; then
        "$SUDO" "$@"
    else
        "$@"
    fi
}

reload_udev() {
    [ "$UDEV_DIR" = /etc/udev/rules.d ] || return 0
    if ! command -v udevadm >/dev/null 2>&1; then
        note "udevadm not found; reload udev yourself after installing the rule"
        return 0
    fi
    as_root udevadm control --reload-rules || note "udevadm control failed; is udev running?"
    as_root udevadm trigger --subsystem-match=hidraw --action=change || true
    note "udev rules reloaded"
}

do_build() {
    local cargo
    cargo=$(find_cargo) || die "cargo not found"
    local args=(build --release)
    local bin
    for bin in "${BINS[@]}"; do
        args+=(--bin "$bin")
    done
    note "building ${BINS[*]} (CARGO_BUILD_JOBS=3, nice -n 15)"
    (
        cd -- "$ROOT"
        if command -v nice >/dev/null 2>&1; then
            CARGO_BUILD_JOBS=3 nice -n 15 "$cargo" "${args[@]}"
        else
            CARGO_BUILD_JOBS=3 "$cargo" "${args[@]}"
        fi
    )
}

do_uninstall() {
    local manifest=$MANIFEST
    if ! as_root test -f "$manifest"; then
        printf 'install.sh: no manifest at %s — nothing to uninstall\n' "$manifest" >&2
        note "if this was a manual install, remove the files listed in docs/INSTALL.md"
        exit 1
    fi

    note "removing files listed in $manifest"
    local file
    local removed=0
    while IFS= read -r file; do
        [ -n "$file" ] || continue
        if as_root test -e "$file" || as_root test -L "$file"; then
            as_root rm -f -- "$file"
            removed=$((removed + 1))
            note "removed $file"
        fi
    done < <(as_root cat "$manifest")

    as_root rm -f -- "$manifest"
    local dir
    for dir in "$STATE_DIR" "$DOC_DIR" "$BASH_DIR" "$ZSH_DIR" "$MAN_DIR"; do
        as_root rmdir --ignore-fail-on-non-empty -- "$dir" 2>/dev/null || true
    done
    note "$removed file(s) removed"
    reload_udev
    printf 'install.sh: uninstalled epomaker from %s\n' "$PREFIX"
}

do_install() {
    local bin
    if [ "$DO_BUILD" -eq 1 ]; then
        check_build_prereqs
        do_build
    else
        note "skipping build (--no-build)"
    fi

    for bin in "${BINS[@]}"; do
        [ -x "$ROOT/target/release/$bin" ] || die "missing $ROOT/target/release/$bin — run without --no-build"
    done
    [ -f "$ROOT/packaging/70-epomaker.rules" ] || die "missing packaging/70-epomaker.rules"
    [ -f "$ROOT/packaging/epomaker.1" ] || die "missing packaging/epomaker.1"
    [ -f "$ROOT/packaging/completions/epomaker.bash" ] || die "missing packaging/completions/epomaker.bash (run packaging/gen-completions.py)"
    [ -f "$ROOT/packaging/completions/_epomaker" ] || die "missing packaging/completions/_epomaker (run packaging/gen-completions.py)"

    as_root install -d -m 0755 -- "$BIN_DIR" "$MAN_DIR" "$BASH_DIR" "$ZSH_DIR" "$DOC_DIR" "$STATE_DIR" "$UDEV_DIR"

    local manifest
    manifest=$(mktemp "${TMPDIR:-/tmp}/epomaker-install.XXXXXX")

    for bin in "${BINS[@]}"; do
        as_root install -m 0755 -- "$ROOT/target/release/$bin" "$BIN_DIR/$bin"
        printf '%s\n' "$BIN_DIR/$bin" >>"$manifest"
    done

    as_root install -m 0644 -- "$ROOT/packaging/70-epomaker.rules" "$RULE_DEST"
    printf '%s\n' "$RULE_DEST" >>"$manifest"

    as_root install -m 0644 -- "$ROOT/packaging/epomaker.1" "$MAN_DIR/epomaker.1"
    printf '%s\n' "$MAN_DIR/epomaker.1" >>"$manifest"

    as_root install -m 0644 -- "$ROOT/packaging/completions/epomaker.bash" "$BASH_DIR/epomaker"
    printf '%s\n' "$BASH_DIR/epomaker" >>"$manifest"

    as_root install -m 0644 -- "$ROOT/packaging/completions/_epomaker" "$ZSH_DIR/_epomaker"
    printf '%s\n' "$ZSH_DIR/_epomaker" >>"$manifest"

    as_root install -m 0644 -- "$ROOT/README.md" "$DOC_DIR/README.md"
    printf '%s\n' "$DOC_DIR/README.md" >>"$manifest"
    if [ -f "$ROOT/docs/INSTALL.md" ]; then
        as_root install -m 0644 -- "$ROOT/docs/INSTALL.md" "$DOC_DIR/INSTALL.md"
        printf '%s\n' "$DOC_DIR/INSTALL.md" >>"$manifest"
    fi

    sort -u -o "$manifest" "$manifest"
    as_root install -m 0644 -- "$manifest" "$MANIFEST"

    reload_udev

    printf 'install.sh: installed epomaker %s into %s\n' "$VERSION" "$PREFIX"
    note "$(wc -l <"$manifest") files recorded in $MANIFEST"
    note "run: $BIN_DIR/epomaker --help"
    if [ "$(id -u)" -eq 0 ] && [ -n "${SUDO_USER:-}" ]; then
        note "build ran as root; to keep target/ owned by $SUDO_USER: sudo chown -R $SUDO_USER: $ROOT/target"
    fi
    rm -f -- "$manifest"
}

if [ "$UNINSTALL" -eq 1 ]; then
    do_uninstall
else
    do_install
fi
