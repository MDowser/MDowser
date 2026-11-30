#!/bin/sh
# Copyright (c) 2026 MDowser
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# deps.sh: install MDowser's build / packaging dependencies, best-effort.
#
# Usage:
#   ./scripts/deps.sh              # everything this host can use   (= make deps)
#   ./scripts/deps.sh toolchain    # Rust/cargo, nasm, python3
#   ./scripts/deps.sh cross        # zig + cargo-zigbuild (macOS, or x86_64 Linux for aarch64); macOS also mingw-w64 + rustup targets
#   ./scripts/deps.sh packaging    # desktop-file-utils, appstream(-glib), mandoc, rpm, flatpak-builder, lintian, PyYAML, pinned flatpak-cargo-generator
#   SKIP_SETUP=1 ./scripts/deps.sh # dry run: report only, install nothing
#
# Notes:
#   - macOS uses Homebrew; Debian/Ubuntu apt-get, Fedora/RHEL dnf, Arch pacman
#     (via sudo when not root).
#   - BEST-EFFORT and idempotent: a tool already on PATH is left alone, and a
#     package that cannot be installed is a SKIP with the reason, never a
#     failure. `SKIP_SETUP=1` is the same switch `make dist` honors.
#   - Rust >= 1.99 is required. On macOS `brew install rustup` + the pinned
#     toolchain; on Linux the official rustup installer is NOT run silently —
#     set ALLOW_RUSTUP=1 to let this script run it, or install rustup yourself.
#   - The Xcode Command Line Tools (the macOS C compiler) cannot be installed
#     from Homebrew: this script only reports the command to run.
# `set -u` (not `set -eu`) on purpose: best-effort means a failing probe must
# fall through to the SKIP path, never abort the script.
set -u

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

# Same toolchain PATH fixup as the rest of scripts/ (lib.sh): an existing
# install in ~/.cargo, ~/.rustup or brew is found, so `make deps` never
# reinstalls what is already there.
. "$SCRIPT_DIR/lib.sh"
ensure_toolchain_path

GROUP="${1:-all}"
SKIP_SETUP="${SKIP_SETUP:-0}"
ALLOW_RUSTUP="${ALLOW_RUSTUP:-0}"
OS="$(uname -s)"

have() { command -v "$1" >/dev/null 2>&1; }
step() { printf '\n==> %s\n' "$1"; }
ok() { printf '  ok    %s\n' "$1"; }
skip() { printf '  SKIP  %s (%s)\n' "$1" "$2"; }

# Minimum Rust line, read from the package metadata (the same value cargo
# enforces) rather than duplicated here.
required_rust_version() {
    _rrv="$(sed -n '/^\[package\]/,/^\[/s/^[[:space:]]*rust-version[[:space:]]*=[[:space:]]*"\(.*\)".*/\1/p' \
        "$ROOT/Cargo.toml" | head -1)"
    if [ -z "$_rrv" ]; then
        _rrv="$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' \
            "$ROOT/rust-toolchain.toml" | head -1)"
    fi
    printf '%s\n' "${_rrv:-1.99}"
}

# True when the resolved rustc is at least the numeric `X.Y` line in $1.
# Anything unparsable is a failure, never a false "ok".
rust_version_at_least() {
    have rustc || return 1
    _rva_ver="$(rustc --version 2>/dev/null | awk '{print $2}')"
    _rva_ver="${_rva_ver%%-*}"       # 1.99.0-nightly -> 1.99.0
    _rva_major="${_rva_ver%%.*}"
    _rva_rest="${_rva_ver#*.}"
    _rva_minor="${_rva_rest%%.*}"
    _rva_req_major="${1%%.*}"
    _rva_req_rest="${1#*.}"
    _rva_req_minor="${_rva_req_rest%%.*}"
    case "$_rva_major" in ''|*[!0-9]*) return 1 ;; esac
    case "$_rva_minor" in ''|*[!0-9]*) return 1 ;; esac
    case "$_rva_req_major" in ''|*[!0-9]*) return 1 ;; esac
    case "$_rva_req_minor" in ''|*[!0-9]*) return 1 ;; esac
    [ "$_rva_major" -gt "$_rva_req_major" ] \
        || { [ "$_rva_major" -eq "$_rva_req_major" ] \
            && [ "$_rva_minor" -ge "$_rva_req_minor" ]; }
}

# --- package manager ---------------------------------------------------------
PM=""
PM_SUDO=""
# One `apt-get update` per run (guarded lazily on first use): a container or
# fresh image with an empty /var/lib/apt/lists fails EVERY install, and each
# failure silently degrades to a SKIP.
APT_UPDATED=0
if have brew; then
    PM="brew"
elif have apt-get; then
    PM="apt"
    [ "$(id -u)" -eq 0 ] || PM_SUDO="sudo"
elif have dnf; then
    PM="dnf"
    [ "$(id -u)" -eq 0 ] || PM_SUDO="sudo"
elif have pacman; then
    PM="pacman"
    [ "$(id -u)" -eq 0 ] || PM_SUDO="sudo"
fi

# Installs one package for the detected manager and verifies the command.
#   $1 check command   $2 brew pkg   $3 apt pkg   $4 dnf pkg   $5 pacman pkg
#   $6 human note
ensure_pkg() {
    _ep_cmd="$1"
    if have "$_ep_cmd"; then
        ok "$_ep_cmd"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        skip "$_ep_cmd" "$6 (SKIP_SETUP=1)"
        return 0
    fi
    _ep_pkg=""
    case "$PM" in
        brew) _ep_pkg="$2" ;;
        apt) _ep_pkg="$3" ;;
        dnf) _ep_pkg="$4" ;;
        pacman) _ep_pkg="$5" ;;
        *)
            skip "$_ep_cmd" "no supported package manager; $6"
            return 0
            ;;
    esac
    if [ -z "$_ep_pkg" ]; then
        skip "$_ep_cmd" "not packaged here; $6"
        return 0
    fi
    printf '  get   %s (%s)\n' "$_ep_pkg" "$PM"
    case "$PM" in
        brew) brew install "$_ep_pkg" >/dev/null 2>&1 || { skip "$_ep_cmd" "brew install $_ep_pkg failed"; return 0; } ;;
        # shellcheck disable=SC2086: `$PM_SUDO` is empty (root) or `sudo`;
        # splitting is intended.
        apt)
            if [ "$APT_UPDATED" -eq 0 ]; then
                $PM_SUDO apt-get update >/dev/null 2>&1 || true
                APT_UPDATED=1
            fi
            $PM_SUDO apt-get install -y "$_ep_pkg" >/dev/null 2>&1 || { skip "$_ep_cmd" "apt-get install $_ep_pkg failed"; return 0; }
            ;;
        # shellcheck disable=SC2086: see above.
        dnf) $PM_SUDO dnf install -y "$_ep_pkg" >/dev/null 2>&1 || { skip "$_ep_cmd" "dnf install $_ep_pkg failed"; return 0; } ;;
        # shellcheck disable=SC2086: see above.
        pacman) $PM_SUDO pacman -S --noconfirm "$_ep_pkg" >/dev/null 2>&1 || { skip "$_ep_cmd" "pacman -S $_ep_pkg failed"; return 0; } ;;
    esac
    if have "$_ep_cmd"; then
        ok "$_ep_cmd"
    else
        skip "$_ep_cmd" "installed but not on PATH (open a new shell)"
    fi
}

ensure_rust() {
    _req="$(required_rust_version)"
    if have cargo && rust_version_at_least "$_req"; then
        ok "cargo (Rust $(rustc --version 2>/dev/null | awk '{print $2}') >= $_req)"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        if have cargo || have rustc; then
            _found="$(rustc --version 2>/dev/null || cargo --version 2>/dev/null)"
            skip "cargo" "Rust >= $_req required (found ${_found:-incomplete toolchain}; SKIP_SETUP=1)"
        else
            skip "cargo" "Rust >= $_req (SKIP_SETUP=1)"
        fi
        return 0
    fi
    if have cargo || have rustc; then
        if have rustup; then
            printf '  get   Rust %s toolchain (rustup)\n' "$_req"
            rustup toolchain install "$_req" --profile minimal >/dev/null 2>&1 || true
            ensure_toolchain_path
            if have cargo && rust_version_at_least "$_req"; then
                ok "cargo (Rust $(rustc --version 2>/dev/null | awk '{print $2}') >= $_req)"
                return 0
            fi
        fi
        _found="$(rustc --version 2>/dev/null || cargo --version 2>/dev/null)"
        skip "cargo" "Rust >= $_req required (found ${_found:-incomplete toolchain}); update it with rustup or your package manager"
        return 0
    fi
    if [ "$OS" = "Darwin" ] && have brew; then
        printf '  get   rustup + Rust %s toolchain (brew)\n' "$_req"
        brew install rustup >/dev/null 2>&1 || { skip "cargo" "brew install rustup failed"; return 0; }
        if have rustup; then
            rustup toolchain install "$_req" --profile minimal >/dev/null 2>&1 || true
            rustup default "$_req" >/dev/null 2>&1 || true
        elif have rustup-init; then
            rustup-init -y --profile minimal --no-modify-path \
                --default-toolchain "$_req" >/dev/null 2>&1 || true
        fi
        ensure_toolchain_path
        if have cargo && rust_version_at_least "$_req"; then
            ok "cargo (Rust $(rustc --version 2>/dev/null | awk '{print $2}') >= $_req)"
        else
            skip "cargo" "Rust $_req not on PATH yet; open a new shell (or run rustup default $_req)"
        fi
        return 0
    fi
    if [ "$ALLOW_RUSTUP" = "1" ] && have curl; then
        printf '  get   rustup + Rust %s (official installer, ALLOW_RUSTUP=1)\n' "$_req"
        # Never execute remote code straight from `curl | sh`. Download the
        # official rustup-init and check it against the SHA256 published next
        # to it before running anything.
        _arch="$(uname -m)"
        case "$OS:$_arch" in
            Darwin:arm64|Darwin:aarch64) _triple=aarch64-apple-darwin ;;
            Darwin:x86_64) _triple=x86_64-apple-darwin ;;
            Linux:x86_64) _triple=x86_64-unknown-linux-gnu ;;
            Linux:aarch64|Linux:arm64) _triple=aarch64-unknown-linux-gnu ;;
            *) _triple="" ;;
        esac
        _d=""
        if [ -n "$_triple" ]; then
            _d="$(mktemp -d 2>/dev/null)" || _d=""
        fi
        if [ -n "$_d" ]; then
            _base="https://static.rust-lang.org/rustup/dist/$_triple"
            if curl --proto '=https' --tlsv1.2 -fsSL "$_base/rustup-init" -o "$_d/rustup-init" \
                && curl --proto '=https' --tlsv1.2 -fsSL "$_base/rustup-init.sha256" -o "$_d/rustup-init.sha256" \
                && { (cd "$_d" && sha256sum -c rustup-init.sha256 >/dev/null 2>&1) \
                  || (cd "$_d" && shasum -a 256 -c rustup-init.sha256 >/dev/null 2>&1); }; then
                chmod +x "$_d/rustup-init"
                "$_d/rustup-init" -y --profile minimal --default-toolchain "$_req" >/dev/null 2>&1 || true
            else
                skip "cargo" "rustup-init download/checksum failed; refusing to run unverified code"
            fi
            rm -rf "$_d"
        else
            skip "cargo" "no verified rustup-init for $OS/$_arch (or mktemp failed)"
        fi
        ensure_toolchain_path
        if have cargo && rust_version_at_least "$_req"; then
            ok "cargo (Rust $(rustc --version 2>/dev/null | awk '{print $2}') >= $_req)"
        else
            skip "cargo" "rustup installer did not provide Rust $_req"
        fi
        return 0
    fi
    skip "cargo" "install Rust >= $_req from https://rustup.rs (verify the installer checksum) or run ALLOW_RUSTUP=1 ./scripts/deps.sh"
}

ensure_cargo_zigbuild() {
    if have cargo-zigbuild; then
        ok "cargo-zigbuild"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        skip "cargo-zigbuild" 'needed for `make dist` Linux cross (SKIP_SETUP=1)'
        return 0
    fi
    if ! have cargo; then
        skip "cargo-zigbuild" "install the Rust toolchain first (make deps toolchain)"
        return 0
    fi
    printf '  get   cargo-zigbuild %s (cargo install --locked)\n' "$CARGO_ZIGBUILD_VERSION"
    # Pinned + --locked: an unpinned install resolved transitive dependencies
    # at install time, so the linker that produced a release binary could
    # differ between builders (supply-chain and reproducibility risk).
    if cargo install cargo-zigbuild --version "$CARGO_ZIGBUILD_VERSION" --locked >/dev/null 2>&1 \
        && have cargo-zigbuild; then
        ok "cargo-zigbuild $CARGO_ZIGBUILD_VERSION"
    else
        skip "cargo-zigbuild" "cargo install cargo-zigbuild $CARGO_ZIGBUILD_VERSION --locked failed"
    fi
}

ensure_rustup_targets() {
    if ! have rustup; then
        skip "rustup targets" "rustup not installed"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        skip "rustup targets" 'cross targets for `make dist` (SKIP_SETUP=1)'
        return 0
    fi
    for _ert_t in aarch64-apple-darwin x86_64-apple-darwin \
        x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu \
        x86_64-pc-windows-gnu; do
        if rustup target list --installed 2>/dev/null | grep -qx "$_ert_t"; then
            ok "target $_ert_t"
        elif rustup target add "$_ert_t" >/dev/null 2>&1; then
            ok "target $_ert_t"
        else
            skip "target $_ert_t" "rustup target add failed"
        fi
    done
}

ensure_pyyaml() {
    if have python3 && python3 -c 'import yaml' >/dev/null 2>&1; then
        ok "PyYAML"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        skip "PyYAML" 'Flatpak YAML check in `make validate` (SKIP_SETUP=1)'
        return 0
    fi
    if have python3; then
        printf '  get   PyYAML (python3 -m pip install --user)\n'
        if python3 -m pip install --user pyyaml >/dev/null 2>&1 \
            && python3 -c 'import yaml' >/dev/null 2>&1; then
            ok "PyYAML"
        else
            skip "PyYAML" "pip refused (PEP 668?); run in a venv or skip the YAML check"
        fi
    else
        skip "PyYAML" "python3 not installed"
    fi
}

# The Flatpak build needs flatpak-cargo-generator.py to vendor Cargo.lock.
# CI fetches the script at a pinned commit AND verifies its SHA256; `make deps`
# must do the same, otherwise a fresh host has no way to run `make flatpak`
# (cargo-sources.json is gitignored and regenerated on every bump). Install it
# into a user venv so no sudo/PATH assumptions are needed.
ensure_flatpak_cargo_generator() {
    _fcg_base="${XDG_DATA_HOME:-$HOME/.local/share}/mdowser/fcg"
    _fcg_wrapper="$(flatpak_generator_path)"
    if [ -x "$_fcg_wrapper" ]; then
        ok "flatpak-cargo-generator (user venv)"
        return 0
    fi
    if have flatpak-cargo-generator || have flatpak-cargo-generator.py; then
        ok "flatpak-cargo-generator (PATH)"
        return 0
    fi
    if [ "$SKIP_SETUP" = "1" ]; then
        skip "flatpak-cargo-generator" 'needed by `make flatpak` (SKIP_SETUP=1)'
        return 0
    fi
    if ! have python3; then
        skip "flatpak-cargo-generator" "python3 not installed"
        return 0
    fi
    if ! python3 -m venv "$_fcg_base" >/dev/null 2>&1; then
        skip "flatpak-cargo-generator" "python3 -m venv failed (install python3-venv)"
        return 0
    fi
    # Exact versions: an unpinned pip resolution inside the packaging job is
    # a supply-chain risk, the same one the workflow avoids by pinning.
    if ! "$_fcg_base/bin/pip" install --disable-pip-version-check \
        aiohttp==3.9.5 PyYAML==6.0.2 tomlkit==0.13.3 >/dev/null 2>&1; then
        skip "flatpak-cargo-generator" "venv pip install failed"
        return 0
    fi
    printf '  get   flatpak-cargo-generator (pinned commit + SHA256)\n'
    if ! curl --proto '=https' --tlsv1.2 -fsSL \
        "https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/41c20aa10819cdb2a4f3ca171758a96d1955c018/cargo/flatpak-cargo-generator.py" \
        -o "$_fcg_base/flatpak-cargo-generator.py"; then
        skip "flatpak-cargo-generator" "download failed"
        return 0
    fi
    _fcg_hash="$( { sha256sum "$_fcg_base/flatpak-cargo-generator.py" 2>/dev/null \
        || shasum -a 256 "$_fcg_base/flatpak-cargo-generator.py"; } | awk '{print $1}')"
    if [ "$_fcg_hash" != "0a2db6be87d75910facef28ab46d4d6460802e8419ab850d0caa6a364d26b380" ]; then
        rm -f "$_fcg_base/flatpak-cargo-generator.py"
        skip "flatpak-cargo-generator" "SHA256 mismatch (refusing to run unverified script)"
        return 0
    fi
    {
        printf '#!/bin/sh\n'
        printf 'exec "%s/bin/python3" "%s/flatpak-cargo-generator.py" "$@"\n' "$_fcg_base" "$_fcg_base"
    } > "$_fcg_wrapper"
    chmod +x "$_fcg_wrapper"
    unset _fcg_base _fcg_wrapper _fcg_hash
    ok "flatpak-cargo-generator (pinned)"
}

# --- groups ------------------------------------------------------------------
group_toolchain() {
    step "toolchain (Rust, nasm, python3)"
    ensure_rust
    # nasm: rav1d's x86/x86_64 assembly (every x86_64 target, macOS Intel too).
    ensure_pkg nasm nasm nasm nasm nasm "required on x86/x86_64 (AVIF + rustls assembly)"
    if have python3; then
        ok "python3"
    else
        ensure_pkg python3 python3 python3 python3 python 'required for .deb/zip packaging'
    fi
    # The C compiler is not a Homebrew formula; only report it.
    if [ "$OS" = "Darwin" ]; then
        if xcode-select -p >/dev/null 2>&1; then
            ok "Xcode Command Line Tools (C compiler)"
        else
            skip "C compiler" "run: xcode-select --install"
        fi
    elif ! have cc && ! have gcc; then
        skip "C compiler" "install build-essential / gcc / base-devel for your distribution"
    else
        ok "C compiler"
    fi
}

group_cross() {
    step 'cross-build tools (multi-OS `make dist`)'
    _arch="$(uname -m)"
    if [ "$OS" = "Darwin" ]; then
        # zig as the Linux linker (with cargo-zigbuild) and mingw-w64 for Windows.
        ensure_pkg zig zig "" "" "" 'Linux cross linker for `make dist-linux`'
        ensure_pkg x86_64-w64-mingw32-gcc mingw-w64 "" "" "" 'Windows cross linker for `make dist-windows`'
        ensure_cargo_zigbuild
        ensure_rustup_targets
    elif [ "$_arch" = "x86_64" ] || [ "$_arch" = "amd64" ]; then
        # On an x86_64 Linux host `build-dist.sh --linux` still cross-compiles
        # the aarch64 slice with zig + cargo-zigbuild (see `do_linux`). The
        # old unconditional skip left the documented `deps -> dist-linux`
        # flow broken: the arm64 artifact was silently omitted as a SKIP.
        ensure_pkg zig zig zig zig zig 'aarch64 cross linker for `make dist-linux`'
        # `make dist` also packages the x86_64 Windows .exe on this host; the
        # GNU cross compiler is required (needs nasm too, installed by
        # group_toolchain). Without it do_windows SKIPs and the documented
        # `deps -> dist` flow silently omits Windows outside CI.
        ensure_pkg x86_64-w64-mingw32-gcc "" mingw-w64 mingw64-gcc mingw-w64-toolchain \
            'Windows cross linker for `make dist-windows`'
        ensure_cargo_zigbuild
        ensure_rustup_targets
    else
        skip "cross tools" "native $_arch Linux build needs no cross linker"
    fi
    unset _arch
}

group_packaging() {
    step "packaging + validation tools"
    ensure_pkg desktop-file-validate desktop-file-utils desktop-file-utils desktop-file-utils desktop-file-utils 'desktop entry check (`make validate`)'
    ensure_pkg appstreamcli appstream appstream appstream appstream 'AppStream metadata check (`make validate`)'
    ensure_pkg appstream-util appstream-glib appstream-util libappstream-glib appstream-glib 'AppStream check (legacy fallback for `make validate`)'
    ensure_pkg mandoc mandoc mandoc mandoc mandoc 'man page check (`make validate`)'
    ensure_pkg rpmspec rpm rpm rpm-build "" 'RPM spec check (`make validate`, `make dist-rpm`)'
    # Flatpak (Linux only): the tool; the freedesktop runtimes are installed
    # best-effort by `scripts/build-flatpak.sh` at build time.
    ensure_pkg flatpak-builder flatpak-builder flatpak-builder flatpak-builder flatpak-builder 'Flatpak bundle (`make dist` / `make flatpak`)'
    # lintian is Debian-only; harmless SKIP elsewhere.
    ensure_pkg lintian "" lintian "" "" 'Debian package lint (Debian only)'
    ensure_pyyaml
    ensure_flatpak_cargo_generator
}

# --- main --------------------------------------------------------------------
printf '==> deps: group=%s os=%s package-manager=%s%s\n' \
    "$GROUP" "$OS" "${PM:-none}" "$([ "$SKIP_SETUP" = "1" ] && printf ' SKIP_SETUP=1' || true)"

case "$GROUP" in
    all)
        group_toolchain
        group_cross
        group_packaging
        ;;
    toolchain) group_toolchain ;;
    cross) group_cross ;;
    packaging) group_packaging ;;
    *)
        echo "unknown group: $GROUP (use all|toolchain|cross|packaging)" >&2
        exit 2
        ;;
esac

echo ""
if [ "$SKIP_SETUP" = "1" ]; then
    echo "Dry run (SKIP_SETUP=1): nothing was installed."
fi
echo "Done. Re-read the SKIP lines for anything still missing, then:"
echo "  make            # current-OS package (builds what it packages)"
echo "  make test       # full verification pipeline"
echo "  make validate   # packaging metadata checks"
exit 0
