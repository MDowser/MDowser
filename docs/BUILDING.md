# Building MDowser

See also: [`CONTRIBUTING.md`](CONTRIBUTING.md) for standards and
[`SECURITY.md`](SECURITY.md#build-artifacts) for the release-artifact privacy
contract.

## Requirements

- Stable Rust toolchain ≥ 1.99 via `rustup` (provides `cargo` and `rustc`).
  `rust-toolchain.toml` pins the release line the project is verified against
  (`Cargo.toml` `rust-version`); it also satisfies the pure-Rust AVIF decoder
  (`avif-decode`), whose own floor is 1.98.
- System C compiler: Xcode Command Line Tools on macOS
  (`xcode-select --install`), `build-essential` on Debian/Ubuntu, MSVC or
  MinGW on Windows.
- NASM on x86/x86_64 hosts (Linux, Intel macOS, Windows), and on an Apple
  Silicon host when building the universal macOS `.app` (its x86_64 slice):
  the AVIF decoder (`rav1d`) and the rustls crypto provider (`aws-lc-sys`)
  compile assembly. Install with `brew install nasm`,
  `sudo apt-get install nasm` or, on Windows (used by `windows.ps1`),
  `winget install NASM.NASM`. ARM64-only builds (Apple Silicon, Linux arm64,
  Windows on ARM) need no NASM.
- No `PATH` setup: the `Makefile` and `scripts/lib.sh` resolve the toolchain
  from `$HOME`-relative locations (`~/.cargo/env`, `~/.cargo/bin`,
  `rustup which cargo`, `brew --prefix`, the channel pinned in
  `rust-toolchain.toml` before any other toolchain glob) and keep cargo's
  own directory on `PATH` for its sibling `rustc`. Nothing machine-specific is
  committed. Without `make`, run `export PATH="$HOME/.cargo/bin:$PATH"`.
- Crates are downloaded from crates.io into `~/.cargo/registry`, outside the
  repo.

Only for a multi-OS `make dist` from macOS (auto-installed by the script
unless `SKIP_SETUP=1`):

- macOS targets: `rustup target add x86_64-apple-darwin` on Apple Silicon (and
  `aarch64-apple-darwin` on an Intel host). Both are download-only; the script
  installs whichever the host lacks.
- x86_64 assembly for `rav1d`: `brew install nasm` (needed by every x86_64
  target, Intel macOS included).
- Linux (dockerless linker): `brew install zig` +
  `cargo install cargo-zigbuild`.
- Windows (GNU linker): `brew install mingw-w64`.
- Packaging: `python3` for the `.deb` writer, the checksum writer
  (`check-dist.sh --write-sums`) and the zip fallback (checked when used, so
  RPM/Flatpak/macOS/Windows-only runs do not need it), and `tar`. `zip` is used
  when present and falls back to `ditto` (macOS) or python3.

Native RPM and Flatpak builds run only on Linux hosts (the release jobs are
x86_64; a local build produces the host architecture); `make deps` attempts
their tools there, best-effort:

- RPM: `rpmbuild` (`rpm-build` on Fedora). `make dist-rpm` builds the package
  from the full source tree. It is not cross-built from macOS.
- Flatpak: `flatpak-builder` plus the `org.freedesktop.Platform` /
  `org.freedesktop.Sdk` 26.08 runtimes and the
  `org.freedesktop.Sdk.Extension.rust-stable` extension (`make flatpak`). The
  branch is the manifest's `runtime-version`, the single source of truth
  `scripts/build-flatpak.sh` derives the refs from. The 26.08 extension still
  ships Rust 1.98.0, so the manifest passes `--ignore-rust-version` to cargo
  (the tree compiles on 1.98.0 and every dependency supports it); remove the
  flag when the extension ships Rust 1.99. **This is a documented exception:**
  it is the one published artifact not built with the project's required 1.99
  line; every other target refuses an older toolchain, and 1.98 is not the
  verified configuration.
- Cross-linking Linux uses `zig` plus `cargo-zigbuild`, pinned to
  `CARGO_ZIGBUILD_VERSION` in `scripts/lib.sh` (currently 0.24.1) and installed
  with `cargo install --version … --locked` so the linker's dependency graph
  cannot float between builders.

## Installing dependencies

`make deps` installs what the host can use, best-effort and idempotent: Rust
(Homebrew's `rustup` + stable toolchain on macOS; on Linux the official
installer only with `ALLOW_RUSTUP=1`, never silently), `nasm`, `python3`, the
cross tools on macOS and x86_64 Linux (`zig`, `cargo-zigbuild`, `mingw-w64`,
the rustup targets) and the packaging tools (`desktop-file-utils`, `appstream`, `appstream-glib`,
`mandoc`, `rpm`, `lintian`, PyYAML). It uses Homebrew on macOS and
`apt-get`/`dnf`/`pacman` on Linux (via `sudo`).

```sh
make deps                    # everything this host can use
make deps DEPS=packaging     # one group: toolchain | cross | packaging
ALLOW_RUSTUP=1 make deps     # Linux: also install Rust via the official installer
SKIP_SETUP=1 make deps       # report only, install nothing
```

A tool already on `PATH` is left alone; anything uninstallable is a `SKIP`
with the reason, never a failure. The Xcode Command Line Tools (the macOS C
compiler) cannot come from Homebrew, so the target prints
`xcode-select --install`. `make dist` installs the cross tools through
`make deps` on macOS and x86_64 Linux (`SKIP_SETUP=1` opts out): that includes
`mingw-w64` for the Windows `.exe`, so the Linux `deps → dist` flow packages
Windows too. `cargo-zigbuild` is installed with `cargo install` on both hosts.
On other Linux architectures `make deps` skips cross tools (native builds need
none). `make deps` matters mostly for Rust itself and the packaging/validation
tools.

## Build, test and package

`make` shortcuts (delegating to cargo and `scripts/`, POSIX sh):

```sh
make              # deps + current-OS dist into dist/ (builds what it packages)
                  #   macOS: universal .app.zip ONLY
                  #   Linux: .tar.gz + .deb/.rpm + Flatpak bundle
                  #   Windows: .exe zip
make build        # host release binary only (target/release/mdowser)
make debug        # host debug (target/debug/mdowser)
make test         # pipeline: sh syntax + version consistency + fmt --check + clippy -D warnings + test + doc + debug
make audit        # supply-chain audit (cargo audit + cargo deny, best-effort)
make dist         # deps + every target this host can build into dist/ (+ SHA256SUMS.txt, latest.txt)
make dist-host | make dist-mac | make dist-linux | make dist-windows
make dist-rpm     # RPM from the full source tree (Linux host with rpmbuild)
make dist-flatpak # Flatpak bundle (needs flatpak-builder; see packaging/flatpak/)
make install      # binary + Linux desktop tree under PREFIX (DESTDIR honored; RPM %install)
make flatpak      # alias of the Flatpak bundle build (needs flatpak-builder)
make validate     # best-effort packaging metadata checks (SKIPs when tools missing)
make check-version # Cargo.toml/Cargo.lock vs metainfo/RPM changelog/CHANGELOG.md/SECURITY.md
make check-dist   # release gate over dist/ (versions, SHA256SUMS, latest.txt, privacy; fails when dist/ is absent)
make deps         # install build/packaging dependencies (SKIP_SETUP=1 dry run)
make fmt | make clippy | make run | make clean | make help | make icons | make doctor
make sync-sites   # sync curated omnibox list from MDowser-Sites (manual, network)
make check-sites  # validate one builtin-sites list file (SITES_FILE, manual, network)
```

`make doctor` prints the toolchain as the Makefile sees it (the `PATH` fixup,
the resolved `cargo`/`rustc`, whether `nasm` is present) and stays runnable
even when `cargo` cannot be found, as do the tool-free `deps` (the install
path for a missing toolchain), `install`, `help`, `validate`, `check-version`,
`check-dist`, `sync-sites` and `check-sites` targets. The cargo-driven targets
fail at parse time with the hint that points at `make doctor`. When no cargo
is resolved the Makefile does not prepend an empty PATH entry, so the current
directory is never searched for `install`/`tar`/similar tools first.

`make` (the default target) and `make dist` both run `make deps` first once
`cargo` is resolvable; `SKIP_SETUP=1 make ...` keeps it to what is already
present. A machine without Rust needs one explicit `make deps` first: the
Makefile resolves `cargo` at startup and cannot pick up a binary installed
later in the same run. On Linux that script never runs the official rustup
installer silently, so use `ALLOW_RUSTUP=1 make deps` to install Rust too (or
install rustup yourself); macOS uses Homebrew's rustup. Direct script
invocations (`./scripts/build-dist.sh`, `./scripts/build-test.sh`) skip that
bootstrap.

`make` builds the current platform's set only (macOS: the universal
`.app.zip`; Linux: `.tar.gz` + `.deb`/`.rpm` + the Flatpak bundle; Windows:
the `.exe` zip), while `make dist` builds every platform the host can.

`make icons` forces a regeneration: the build generates `assets/icons/`
from `assets/icon.svg` whenever the committed files are missing or outdated
(`build.rs` + `build_support/gen_icons.rs`), so a fresh checkout needs no
manual step.

The build Brotli-compresses the two largest embedded fonts
(`assets/fonts/NotoColorEmoji-Regular.ttf`,
`assets/fonts/NotoSansCJK-Regular.ttc`) into `OUT_DIR`
(`build_support/gen_fonts.rs`), saving ~26.5 MB (44.8 MB raw → 18.3 MB at
quality 10) with byte-identical rendering. The runtime decompresses each face
once (CJK synchronously at startup, color emoji on the background
`media::emoji::prewarm` thread `App::new` spawns), so no first emoji parses
the face mid-frame; a machine that never shows the window still pays the
one-time decompression on that thread. A hash stamp caches the
result: only the first build per profile and target triple pays the ~90 s
encoder pass. `OUT_DIR` is keyed by both, and the stamp also records the
source bytes AND the hash of this generator: changing the Brotli quality,
window, input list or encoder logic invalidates the cache instead of trusting
a warm `.br` blob produced by an older generator. Build scripts run optimized
(`[profile.*.build-override] opt-level = 3` in `Cargo.toml`, versus
`opt-level = 0` by default, at which the encoder would take minutes). Those
tables set `strip = "none"`: since Rust 1.77, build scripts are built without
debug info and cargo passes `-C strip=debuginfo`, and on macOS that strip
invokes the toolchain's `rust-objcopy`, which is broken on some installs
(missing `libLLVM.dylib` → one `SIGABRT` warning per build script).
Build scripts never ship, so their debug info costs only disk in `target/`.
The encoder is a build-dependency (`brotli`, already in the app's graph).

The Intel macOS build links `rav1d`'s NASM-assembled x86_64 objects, which
carry no `LC_BUILD_VERSION`, so `ld` prints ~46 "no platform load command
found, assuming macOS" notes. `[lints.rust] linker_messages = "allow"` in
`Cargo.toml` silences it until NASM/`rav1d` emit the load command.

Direct equivalents without make (the scripts alone skip the `make deps`
bootstrap; pass `SKIP_SETUP=1` to keep auto-install off):

```sh
./scripts/build-test.sh            # same as make test
./scripts/build-dist.sh --all      # same as make dist (every platform the host can build)
./scripts/build-dist.sh --host-only   # current-OS package (fast, no cross)
./scripts/build-dist.sh --mac | --linux | --windows | --rpm | --flatpak  # one group
./scripts/check-dist.sh --require --final  # release gate over dist/ (= make check-dist)
./scripts/check-dist.sh --require        # strict version/privacy check before metadata exists
./scripts/check-dist.sh --allow-mixed    # additive dist/ holding several versions
./scripts/check-dist.sh --allow-mixed --check-marker  # additive gate after metadata is written
./scripts/check-dist.sh --expect-all     # require EVERY advertised target before a manual upload
./scripts/validate.sh              # packaging metadata checks (= make validate)
./scripts/install.sh               # binary + Linux desktop tree under PREFIX (= make install)
./scripts/deps.sh                  # build/packaging deps (= make deps)
SKIP_SETUP=1 ./scripts/build-dist.sh --all  # without auto-installing toolchains
```

`--host-only` generates just the current OS's artifact set: on macOS the
universal `.app.zip`; on Linux `mdowser-<ver>-linux-<arch>.tar.gz`, the
matching `.deb` (and `.rpm` when `rpmbuild` is present) and the Flatpak
bundle; on Windows `mdowser-<ver>-windows-<arch>.zip`. Plain `make` produces
this current-OS artifact set; `make build` produces just the host binary in
cargo's release output (`target/release/mdowser` by default).

On Linux, `--all` reuses the native host build for the host architecture's
`.tar.gz`/`.deb` (the same binary `make` ships) and Zig-cross-builds the other
architecture, so the host binary for those two artifacts is compiled once.
The host artifact follows the host toolchain's libc, as `--host-only` does.

`dist/` semantics: the COMPLETE modes (`--all`, the default, and
`--host-only`) rebuild `dist/` from scratch; a single-group flag (`--mac`,
`--linux`, `--windows`, `--rpm`, `--flatpak`) ADDS its artifacts to what is
already there. Make recipe execution is serialized (`.NOTPARALLEL`): the
goals share `target/` and `dist/`, so `make -j` must not race them (cargo
still compiles in parallel internally). `CARGO_TARGET_DIR` is honored by the
packaging and install paths (relative values resolve against the repository
root). For host packaging, `CARGO_BUILD_TARGET` must name the host triple;
use the platform flags for cross targets. The Flatpak wrapper regenerates
`cargo-sources.json` when `Cargo.lock` is newer and removes/verifies the
bundle path, so a stale dependency set or old bundle is never reused.

Whichever mode runs, `scripts/build-dist.sh` verifies the result twice: before
the release metadata, with `check-dist.sh --require` (complete modes) or
`--require --allow-mixed` (a single added group), and again after
`SHA256SUMS.txt`/`latest.txt` are written, with `--require --final` for a
complete set and `--require --allow-mixed --check-marker` for an added group.
The checksums are written by `check-dist.sh --write-sums`, the SAME artifact
definition the gate verifies; the CI merge and publish jobs call that writer
too, so a hand-assembled `dist/` cannot get different checksum rules.
The strict pass rejects an artifact whose name does not encode the
`Cargo.toml` version, so a package left by an earlier run cannot be
checksummed and published as this release. `--allow-mixed` exists only for an
additive `dist/`: the FIRST pass skips the version and update-marker comparison
while still verifying every listed checksum (and `build-dist.sh` drops the old
checksum file when an additive run starts); the SECOND pass re-enables the
marker check with `--check-marker`, so a freshly written `latest.txt` can never
name a different version. Old artifacts from another version are permitted in
an additive run by design — before publishing them by hand, run
`./scripts/check-dist.sh --expect-all` to require the full target set.

`--all` generates all of the above plus (the version comes from `Cargo.toml`;
shown here as `<ver>`):

- macOS: `MDowser-<ver>-macos-universal.app.zip` — the ONLY macOS artifact
  (arm64 + Intel universal binary via `lipo`, ad-hoc signature, app icon in
  `Contents/Resources`; no loose per-arch `.tar.gz`). The zip is versioned;
  the bundle inside is plain `MDowser.app`, so an upgrade replaces the
  previous copy in `/Applications`.
- Linux x86_64/arm64: `mdowser-<ver>-linux-<arch>.tar.gz` +
  `mdowser_<ver>_<amd64|arm64>.deb` (minimal deb from the python3 stdlib, no
  `cargo-deb`; installs the binary, the hicolor icon ladder plus a scalable
  SVG, AppStream metadata, a `.desktop` entry with `Icon=`/`StartupWMClass=`
  and the man page; `Depends` derives `libc6 (>= <x.y>)` from the binary's
  glibc symbols when an ELF reader is available). With `rpmbuild` present
  (Fedora/RHEL/openSUSE host) the same run builds the RPM from source (copied
  verbatim from `RPMS/*/` into `dist/`), and `flatpak-builder` present adds
  the `mdowser-<ver>.flatpak` bundle. Release RPMs and Flatpak bundles are
  x86_64 (built by the x86_64 Linux jobs); a local run builds the host
  architecture.
- Windows x86_64: `mdowser-<ver>-windows-x86_64.zip` (the `.exe` at the root;
  icon, `VERSIONINFO` block and the DPI/version manifest are embedded in its
  resources).
- Windows arm64: `mdowser-<ver>-windows-aarch64.zip`, the same `.exe` zip
  built natively (MSVC) on a Windows on ARM host. It is not cross-built, so
  only such a host — or CI, on a `windows-11-arm` runner — produces it.

Every Linux `.tar.gz` and Windows `.zip` carries `README.md`,
`THIRD_PARTY_NOTICES.md` and `LICENSE`; the macOS `.app` bundles the notices
and license under `Contents/Resources/`, the `.deb` under
`/usr/share/doc/mdowser/` (notices as `copyright`). A `SHA256SUMS.txt` sits
next to the artifacts. `latest.txt` (bare `<ver>` plus newline) is the
notification-only update marker; it is release metadata, so the checksums
deliberately omit it. `SHA256SUMS.txt` must cover every downloadable artifact
exactly once, and every listed hash must match. `scripts/build-dist.sh` runs
`check-dist.sh --require` before the metadata (strict for `--all`/`--host-only`,
mixed-version aware for a single added group) and runs it again after writing
the checksums and marker (`--require --final` for a complete set), so an
unfinished or stale `dist/` is never reported as ready.

A pre-release version such as `0.7.0-alpha.1` keeps its full spelling in the
artifact names and AppStream metadata, while each package format gets the form
it accepts: the `.app` plist uses the numeric base `0.7.0` (Apple's version
keys are numeric), Debian uses `0.7.0~alpha.1` and RPM uses the same `~` form
(RPM rejects `-` in `Version:` and `~` sorts before the final release). The
version gate compares the normalized RPM form with the spec changelog.

### Native Windows

On native Windows no `make` or `/bin/sh` is needed: `windows.ps1` (repo root)
is the winget-only, idempotent equivalent of `make` (deps + current-OS dist
into `dist/`). It self-elevates via UAC unless `-NoElevate` is
passed, and installs what is missing: Rustup at the channel in
`rust-toolchain.toml`, MSVC Build Tools + the C++ workload, NASM, Git with Git
Bash (the `sh`/`tar`/`sha256sum` runtime packaging needs), Python 3.12 with a
`python3` shim, and LLVM for `llvm-strip`. It then runs
`cargo build --locked --release` and calls `scripts/build-dist.sh --host-only`
through Git Bash for the `.exe` zip (`mdowser-<ver>-windows-<arch>.zip` —
`x86_64`, or `aarch64` on Windows on ARM) plus `SHA256SUMS.txt` and
`latest.txt`.
`build-dist.sh` prefers `x86_64-w64-mingw32-strip` and falls back to
`llvm-strip` (arm64 has no MinGW strip).

```powershell
powershell -ExecutionPolicy Bypass -File windows.ps1
powershell -ExecutionPolicy Bypass -File windows.ps1 -Test
powershell -ExecutionPolicy Bypass -File windows.ps1 -SkipSetup   # use what is present, like SKIP_SETUP=1
```

Flags: `-Test` (also run `scripts/build-test.sh`), `-Validate` (also
`scripts/validate.sh`), `-SkipBuild` (setup/tests only: no release build and
no dist, because packaging always compiles the release binary), `-SkipDist`
(release build, no packaging), `-SkipSetup` (install nothing; also skips the
winget requirement, fail only when a required tool is missing), `-NoElevate`
(no UAC self-elevation; installs may fail). `-SkipBuild` with `-SkipDist`
(and neither `-Test` nor `-Validate`) is setup-only.

### Desktop integration and package formats

Linux packaging is generated from ONE shared set of files
([`../packaging/README.md`](../packaging/README.md)):

- `packaging/linux/mdowser.desktop` — the desktop entry (categories, keywords,
  `StartupWMClass`, Markdown MIME types).
- `packaging/linux/dev.mdowser.app.metainfo.xml` — AppStream metadata: the
  page GNOME Software and KDE Discover render (name, summary, description,
  links, icon, release). `scripts/packaging.sh` pins its newest `<release>` to
  the `Cargo.toml` version and a date from `SOURCE_DATE_EPOCH`: `make dist`
  defaults that variable to the packaged commit's timestamp, so rebuilding the
  same source renders the same date; a tree without git history uses today's
  date. An explicit `SOURCE_DATE_EPOCH` always wins.
- `packaging/linux/mdowser.1` — man page.
- the hicolor icon ladder (`assets/icons/icon-*.png`) plus the scalable
  `assets/icon.svg`.

`scripts/install.sh` (`make install`) lays those down under `DESTDIR`/`PREFIX`
and is the RPM spec's `%install`. It expects cargo's release output
(`target/release/mdowser` by default; `CARGO_TARGET_DIR` and
`CARGO_BUILD_TARGET` are honored, and `BIN=...` overrides the path):
`make install DESTDIR=/tmp/root PREFIX=/usr` stages a package tree.

RPM: `packaging/rpm/mdowser.spec` builds the crate from the full source tree.
`make dist-rpm` (or `./scripts/build-dist.sh --rpm`) creates the source tarball
and runs `rpmbuild` with the version from `Cargo.toml`. Offline builds need the
crates vendored; a host with network access (or a local `rpmbuild`) can build
directly.

Flatpak: `packaging/flatpak/dev.mdowser.app.yaml` builds the same source into
`dev.mdowser.app`. `make flatpak` / `make dist-flatpak` (and `make dist` when
`flatpak-builder` is present) vendors the crates
(`flatpak-cargo-generator.py`), runs `flatpak-builder` into a local repo, and
exports `dist/mdowser-<ver>.flatpak` (install with
`flatpak install mdowser-<ver>.flatpak`). The freedesktop runtimes are pulled
best-effort first.

Windows: the executable carries its identity in PE resources generated by
`build.rs` — the icon, a `VERSIONINFO` block (description, version, copyright)
and the application manifest (per-monitor DPI awareness, supported Windows
versions, UTF-8 code page, long paths, segment heap) — and `main` sets
`windows_subsystem = "windows"`. The distribution is a portable zip (no
installer). `windows.ps1` installs the `components` listed in
`rust-toolchain.toml` for both the pinned channel and the native ARM64
toolchain it selects there, so `windows.ps1 -Test` can run `cargo fmt` and
`cargo clippy` on a fresh machine. That windowed subsystem has no console, so
`mdowser --help` and `mdowser --version` cannot print there (the flags stay a
no-op, never a window); the `.exe` file properties (Details tab) carry the
same version.

### Build-artifact privacy

Release artifacts must not identify the builder. Rust bakes
the source path of every panic location and `file!()` into a binary,
dependency sources under the Cargo registry included, so an unmodified release
binary ships the builder's home path (`/Users/<user>/.cargo/registry/src/...`
on macOS, `/home/<user>/...` on Linux); `strip` cannot remove them: they are
runtime data, not symbols. `scripts/lib.sh` `export_remap_rustflags` therefore
sets `CARGO_ENCODED_RUSTFLAGS` with `--remap-path-prefix=$HOME=/build` (plus
`USERPROFILE`, in both slash styles, on Windows) and the Cargo home to
`/cargo` before every DISTRIBUTABLE build: `make build`, `make dist` /
`scripts/build-dist.sh`, `windows.ps1`, the RPM spec's `%build` and the
Flatpak manifest (which remaps the sandbox paths
`/run/build/mdowser[/cargo]` the same way). The more specific Cargo prefix is
emitted first in every one of those implementations: rustc matches remaps on a
first-hit basis, so `$HOME` ahead of `$HOME/.cargo` would absorb dependency
sources into `/build/.cargo` and never apply the `/cargo` target. Debug builds
keep real paths for debuggers.

The archives are cleaned: `zip -X` drops the Info-ZIP Unix uid/gid extra
field, and the staging trees are xattr-swept (`sweep_xattrs`) plus tarred with
`--no-xattrs` where supported, so a macOS build does not embed its
`com.apple.provenance` blob in the Linux `.tar.gz`/`.deb`. The macOS `.app` is
swept before packing, and `ditto` runs with `--norsrc --noqtn --noextattr`, so
no AppleDouble `._*` member enters the zip. The RPM spec pins `%_buildhost`
and `%defattr(-, root, root, -)`.

Archives are byte-for-byte reproducible for a given commit.
`SOURCE_DATE_EPOCH` defaults to the packaged commit's timestamp (an explicit
value always wins): `.tar.gz` members and gzip headers are normalized, and
every staged file and directory mtime is reset before Info-ZIP, `ditto` or the
Python zip fallback writes a `.zip`/`.app.zip`, since those writers copy each
member's mtime into the archive headers. Rebuilding the same commit therefore
regenerates the same `SHA256SUMS.txt`. Packaging also sweeps stale stage
directories out of `dist/` before writing the checksums, so a failed run
cannot leave an unpacked `.app` that fails the release gate.

`make check-dist` is the release gate, covering privacy and release integrity.
It scans every file in `dist/` for the real `$HOME`/`CARGO_HOME`/hostname and
for archive owner/xattr metadata, and exits non-zero on any hit (or when
`dist/` is missing, so a SKIP can never pass for a release gate). Generic
hostnames that collide with the `/build` and `/cargo` remap targets are not
used as needles. `.tar.gz`, `.deb` and `.zip` are unpacked and their payload
files inspected; AppleDouble `._*`/`__MACOSX/` members are a breach. A corrupt
or truncated archive is reported as uninspectable instead of crashing the
gate. The `.rpm`'s xz cpio payload and the ostree `.flatpak` bundle are
byte-scanned only (best-effort). The app's example paths such as
`/Users/you/notes.md` are not matched, and the failure kinds are reported
separately.

Integrity checks share the same pass:

- every regular artifact must be one of the names `build-dist.sh` generates,
  and its filename version must match `Cargo.toml` (Deb/RPM use their
  normalized `~` pre-release form);
- `SHA256SUMS.txt`, when present, must parse, list each artifact once, exclude
  the metadata files, and match every file's actual hash; when it exists it
  must also cover every artifact;
- `latest.txt`, when present, must contain exactly the stable version plus one
  newline, and a pre-release must not carry the marker at all.

`--final` makes the metadata mandatory (implies `--require`); `--allow-mixed`
skips only the version/marker comparisons for an additive `dist/` that
intentionally holds several versions. `scripts/build-dist.sh` runs the gate
before writing `SHA256SUMS.txt` and again after the metadata is final; the CI
`publish` job re-runs `--require --final --expect-all` over the merged set, so the release
gate fails instead of publishing a stale or incomplete release, and a missing
python3 fails instead of being silently skipped. The `publish` job's privacy pass is needle-based on
ITS `$HOME`/hostname: macOS-only `/Users/runner` or Windows-only `C:\Users\…`
leaks are caught by each job's own gate, not the merged one.

### Validating the packaging metadata

`make validate` checks what the host can check and never fails on a missing
tool (a SKIP names the install command): version consistency between
`Cargo.toml`, `Cargo.lock` and the committed AppStream metainfo, the RPM
changelog, the released `CHANGELOG.md` section and the supported line in
`SECURITY.md`
(`make check-version` runs the same gate on its own); XML well-formedness of
the AppStream metadata and of the version-rendered copy the packages install,
`appstreamcli` or `appstream-util`, `desktop-file-validate`, a man-page lint
(`mandoc -T lint -W error`) when available, `rpmspec -P` and `rpmlint` when
present, a YAML parse of the Flatpak manifest, and the `dist/` release gate
when a build is present.

On macOS everything except a real `.deb`/`.rpm` build and `flatpak-builder` is
installable with Homebrew:

```sh
brew install desktop-file-utils appstream appstream-glib rpm
```

`rpm` on macOS is useful only for `rpmspec -P`/`rpmlint` (a real RPM needs a
Linux host; the binary would be a Mach-O). `lintian` is Debian-only and
`flatpak-builder` is Linux-only. To validate those for real, use a container:

```sh
# .desktop + AppStream + lintian on a built .deb (from dist/)
docker run --rm -v "$PWD:/w" -w /w debian:bookworm bash -lc '
  apt-get update && apt-get install -y --no-install-recommends \
    desktop-file-utils appstream lintian &&
  desktop-file-validate packaging/linux/mdowser.desktop &&
  appstreamcli validate packaging/linux/dev.mdowser.app.metainfo.xml &&
  lintian dist/mdowser_*_amd64.deb'

# RPM spec syntax + rpmlint (real build: `./scripts/build-dist.sh --rpm`)
docker run --rm -v "$PWD:/w" -w /w fedora:latest bash -lc '
  dnf -y install rpm-build rpmlint &&
  VER=$(sed -n '/^\[package\]/,/^\[/s/^[[:space:]]*version[[:space:]]*=[[:space:]]*"\(.*\)".*/\1/p' Cargo.toml | head -1) &&
  RPM_VER=$(printf '%s' "$VER" | sed -e 's/+.*$//' -e 's/-/~/g') &&
  rpmspec -P packaging/rpm/mdowser.spec --define "ver $RPM_VER" >/dev/null &&
  rpmlint packaging/rpm/mdowser.spec'
```

Cross-building from macOS self-installs any missing tooling (rustup target,
`zig` + `cargo-zigbuild`, `mingw-w64`, `nasm`); any failing group (including
the host build in `--all`) is skipped with a reason and the script moves on.
For reliable GUI artifacts, build natively on each target OS.

### Releases in CI (GitHub Actions)

`.github/workflows/release.yml` builds every target and publishes ONE GitHub
Release per tag (`v<version>`, which must match `Cargo.toml`). Each job runs
on a fresh GitHub-hosted VM with NO Actions cache: releases compile from
scratch, and only packaged files travel between jobs (Actions artifacts,
7-day retention, so a failed publish can be retried without recompiling all
six targets). `verify` runs `build-test.sh` and `make validate` before those
jobs start. The scripts build, so privacy matches `make dist`: the
publishing job re-runs `scripts/check-dist.sh` over the merged build set,
writes the single `SHA256SUMS.txt` with `check-dist.sh --write-sums` (the
marker is metadata and is not listed there), refreshes `latest.txt`
(bare `X.Y.Z`, no `v`) for the
notification-only in-app update check, and runs a final
`check-dist.sh --require --final --expect-all` before creating or uploading the
draft, so a missing advertised target fails the release too.
A new release is created as a DRAFT, every asset is
uploaded, and only then is it published, so a new marker can never be visible
before the binaries it names; a re-run of an already published release updates
its assets in place.

| Job | Runner | Builds |
| --- | --- | --- |
| `verify` | ubuntu-24.04 | `scripts/build-test.sh` (sh syntax, version, fmt, clippy, tests, doc, debug) + `make validate` (desktop/AppStream/man/RPM/Flatpak) + pinned `cargo audit`/`cargo deny check`; every build job needs it |
| `linux-x64` | ubuntu-22.04 | Linux x86_64 `.tar.gz` + `.deb`, Windows x86_64 `.zip` (mingw cross) |
| `linux-arm64` | ubuntu-22.04-arm | Linux arm64 `.tar.gz` + `.deb` |
| `windows-arm64` | windows-11-arm | Windows arm64 `.zip` (native MSVC) |
| `macos` | macos-15 | universal `.app.zip` (arm64 + Intel, `lipo`) |
| `rpm` | Fedora container | `.rpm` from source (`rpmbuild`) |
| `flatpak` | ubuntu-24.04 | `.flatpak` bundle |
| `publish` | ubuntu-24.04 | merged release gate, `SHA256SUMS.txt`, `latest.txt`, final `--final` gate, draft-then-publish Release |

The Linux `.tar.gz` and `.deb` are built on Ubuntu 22.04 (glibc 2.35) rather
than 24.04 (glibc 2.39), so they install on Ubuntu 22.04+ and Debian 12+. Do
not raise that floor silently: update the runtime notes here and in
`README.md`, and keep the Flatpak recommendation for older distributions.

A tag cannot publish a tree that fails `make test`: the `verify` job runs the
full pipeline and every build job declares `needs: verify`. It also installs
`cargo-audit` 0.22.2 and `cargo-deny` 0.20.2 (pinned, no Actions cache) and
runs both checks, so a new advisory, yanked crate, banned dependency or
unapproved license blocks the release even when the local, best-effort
`make audit` was skipped. The publish job also re-runs the final
`--require --final --expect-all` gate after `SHA256SUMS.txt` and `latest.txt`
are written: the merged set must contain the macOS zip, both Linux tarballs
and `.deb`s and both Windows zips (RPM and Flatpak come from their own jobs).
The x86_64 Windows build asserts its `.rsrc` section (icon/version/manifest)
like the native arm64 job does.

Artifact names are identical to `make dist`, plus the Windows arm64 `.zip`
(native MSVC on a Windows on ARM runner; not cross-built, so only CI or a
Windows on ARM host running `--host-only` produces it). The two Ubuntu Linux
jobs run `--host-only` with `NO_LOCAL_RPM=1`: Ubuntu's runner provides
`rpmbuild`, and without the opt-out each job would also attach its own `.rpm`
(a duplicate x86_64 package and an undocumented aarch64 one); the published
RPM is always Fedora's. The Release is titled with the tag and its
body is fixed text substituted with the release version (CHANGELOG link,
per-platform first-run and install notes, assets pointer and the
use-at-your-own-risk disclaimer); any tag containing a `-` or `+` (`-alpha`,
`-beta`, `-rc`, `-preview`, build metadata) is published as a pre-release,
publishes no `latest.txt` marker, and therefore never becomes GitHub's
`/releases/latest` marker target. A manual run
(`workflow_dispatch`) with `dry_run: true` compiles everything without
publishing; a `dry_run: false` run must be dispatched from the matching
`v<version>` tag, and the `verify` job rejects a branch, a tag without the
`v` prefix, or a mismatched tag before any build starts. Standard runners are
free for public repositories; every job is capped with `timeout-minutes` and
no cache is kept between runs.

Push a `v<version>` tag matching `Cargo.toml`; the workflow attaches the
files to one GitHub Release. A local `make dist` set can be attached by hand
(`gh release create v<ver> --draft dist/*`, then
`gh release edit v<ver> --draft=false`): it already contains the
`latest.txt` marker for a stable version, so no extra asset is needed.
Release assets are served directly
(`…/releases/latest/download/<file>`), so `dist/` stays untracked.

## Runtime

- **macOS 13+:** the `.app` carries an ad-hoc signature, not a Developer ID,
  and is not notarized. Double-click once so Gatekeeper registers the block,
  then allow it in System Settings > Privacy & Security > `Open Anyway`
  (right-click > Open no longer bypasses this on current macOS).
- **Linux:** system graphics libraries (X11/Wayland, Mesa) and
  `ca-certificates` for TLS verification. Release `.tar.gz` and `.deb`
  binaries are built on Ubuntu 22.04 and require glibc 2.35+ (Ubuntu 22.04+,
  Debian 12+); the `.deb` declares the binary's own `libc6` floor (2.35 or
  lower on that build) plus `ca-certificates`. The x86_64 `.rpm` targets
  Fedora 44. On an older distribution, use the Flatpak bundle, whose runtime
  carries its own libc. Install with `sudo dpkg -i mdowser_*_amd64.deb`,
  `sudo rpm -i mdowser-*.rpm` or `flatpak install mdowser-*.flatpak`.
- **Windows x86_64:** the GNU `.exe` needs nothing extra. It is unsigned, so
  on the SmartScreen warning click `More info` > `Run anyway`. If some old
  Windows asks for MinGW DLLs, build with the MSVC toolchain instead.
  **Windows on ARM64:** use the MSVC `-windows-aarch64.zip` (Windows 11 on
  ARM); the x86_64 `.exe` also runs there under emulation.

## Development commands

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace -- --ignored network_images   # optional: real fetch/decode smoke test
cargo run --locked
cargo build --locked --release
```

Standards and contribution workflow: [`CONTRIBUTING.md`](CONTRIBUTING.md).
Module map and internal contracts: [`ARCHITECTURE.md`](ARCHITECTURE.md).
