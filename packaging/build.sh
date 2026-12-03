#!/usr/bin/env bash
# Builds Looma from a clean checkout and packages it:
#
#   1. the engine as WebAssembly (cc-wasm, wasm32-unknown-unknown);
#   2. the interface (ui/: npm ci, npm run build), which gives ui/dist/ with that module in it;
#   3. the programs for Linux (x86_64-unknown-linux-musl, static), natively;
#   4. the programs for Windows (x86_64-pc-windows-gnu), cross-compiled with mingw-w64;
#   5. the packages: packaging/package.sh.
#
# Usage: packaging/build.sh [--only linux,windows,android] [--no-package]
#
# `--only` builds what those artifacts need and nothing else (the Android app needs steps 1
# and 2 only). `--no-package` stops after step 4.
#
# Needs: Rust with the targets above, Node 22 with npm, and for Windows x86_64-w64-mingw32-gcc.
# The Rust toolchain is the pinned one (RUSTUP_TOOLCHAIN, default 1.94.1, the same as
# tools/ci.sh), whatever engine/rust-toolchain.toml says, so that a release is built by the
# compiler the checks ran with. The Android app also needs packaging/android/toolchain.sh
# and packaging/android/create-signing-key.sh to have been run once.
#
# The Linux programs are static (x86_64-unknown-linux-musl): they carry their own C library, so
# a release built on this machine runs on any Linux of the same architecture, whatever its
# distribution or age. The engine has no dependency that would stand in the way.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly LINUX_TARGET="x86_64-unknown-linux-musl"
readonly WINDOWS_TARGET="x86_64-pc-windows-gnu"
readonly WASM_TARGET="wasm32-unknown-unknown"

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.94.1}"

# The JDK, Gradle and Android SDK of packaging/android/toolchain.sh, when they are installed.
# The signing key is not read here: package.sh reads it, for the Android build alone.
# shellcheck source=packaging/lib/local-env.sh
. "$ROOT/packaging/lib/local-env.sh"
load_toolchain

say() {
  printf '\n== %s\n' "$*"
}

die() {
  printf 'build.sh: %s\n' "$*" >&2
  exit 1
}

need() {
  command -v "$1" > /dev/null 2>&1 || die "'$1' is not installed (needed for $2)"
}

# ---------------------------------------------------------------------------------------------
# Arguments

want_linux=1
want_windows=1
package=1
only=""

while (($# > 0)); do
  case "$1" in
    --only)
      (($# >= 2)) || die "--only needs a list (linux, windows, android)"
      only="$2"
      shift 2
      ;;
    --only=*)
      only="${1#--only=}"
      shift
      ;;
    --no-package)
      package=0
      shift
      ;;
    -h | --help)
      sed -n '2,23s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

if [[ -n "$only" ]]; then
  want_linux=0
  want_windows=0
  IFS=',' read -r -a items <<< "$only"
  for item in "${items[@]}"; do
    case "$item" in
      linux) want_linux=1 ;;
      windows) want_windows=1 ;;
      android) ;; # the interface is all it needs, and that is always built
      *) die "--only: unknown artifact '$item' (linux, windows, android)" ;;
    esac
  done
fi

# ---------------------------------------------------------------------------------------------
# Tools, before anything is built

version="$("$ROOT/tools/check-version.sh")" || die "the versions do not agree (see above)"

need cargo "the engine"
need node "the interface"
need npm "the interface"
node_major="$(node -p 'process.versions.node.split(".")[0]')"
((node_major >= 22)) || die "Node 22 or later is needed, this is $(node --version)"
if ((want_windows)); then
  need x86_64-w64-mingw32-gcc "the Windows programs (the mingw-w64 package)"
fi

targets=("$WASM_TARGET")
((want_linux == 0)) || targets+=("$LINUX_TARGET")
((want_windows == 0)) || targets+=("$WINDOWS_TARGET")
if command -v rustup > /dev/null 2>&1; then
  installed="$(rustup target list --installed)"
  for target in "${targets[@]}"; do
    grep -qxF "$target" <<< "$installed" ||
      die "the Rust target $target is not installed for $RUSTUP_TOOLCHAIN: rustup target add $target"
  done
fi

# `cargo` in engine/, always with the committed Cargo.lock: a lock file that would have to
# change is an error here, not something a release build quietly rewrites.
engine_cargo() {
  (cd "$ROOT/engine" && cargo "$@" --locked)
}

say "Looma $version with $(cd "$ROOT/engine" && cargo --version)"

# ---------------------------------------------------------------------------------------------
# 1 and 2: the engine as WebAssembly, then the interface around it

say "The engine as WebAssembly"
engine_cargo build --release -p cc-wasm --target "$WASM_TARGET"

say "The interface"
# Dependencies exactly as locked, and none of their install scripts: the build tools the
# interface uses need none, and a release should not run code that nobody reads.
(cd "$ROOT/ui" && npm ci --ignore-scripts --no-audit --no-fund)
# `npm run build` first runs `npm run engine`, which copies the module into ui/public/engine/.
(cd "$ROOT/ui" && npm run build)

dist="$ROOT/ui/dist"
[[ -f "$dist/index.html" ]] || die "the interface build left no ui/dist/index.html"
[[ -f "$dist/engine/looma.wasm" ]] || die "the interface build left no ui/dist/engine/looma.wasm"
[[ "$(od -An -tx1 -N 4 -- "$dist/engine/looma.wasm" | tr -d ' \n')" == "0061736d" ]] ||
  die "ui/dist/engine/looma.wasm is not a WebAssembly module"

# ---------------------------------------------------------------------------------------------
# 3 and 4: the programs. The shell embeds ui/dist/ when it is compiled, so the interface comes
# first; the variable names it outright rather than leaving the shell to look for it.

export LOOMA_UI_DIST="$dist"

if ((want_linux)); then
  say "The programs for Linux ($LINUX_TARGET)"
  engine_cargo build --release -p cc-app -p cc-cli --target "$LINUX_TARGET"
fi

if ((want_windows)); then
  say "The programs for Windows ($WINDOWS_TARGET)"
  # The linker writes the time of the build into a Windows program unless told not to; with
  # it, two builds of the same source would never give the same file.
  CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}" \
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS:--C link-arg=-Wl,--no-insert-timestamp}" \
    engine_cargo build --release -p cc-app -p cc-cli --target "$WINDOWS_TARGET"
fi

# ---------------------------------------------------------------------------------------------
# 5: the packages

if ((package)); then
  say "The packages"
  if [[ -n "$only" ]]; then
    "$ROOT/packaging/package.sh" --only "$only"
  else
    "$ROOT/packaging/package.sh"
  fi
else
  say "Built. Package with packaging/package.sh"
fi
