#!/usr/bin/env bash
# The gate: every check a change must pass, run on this machine. There is no CI server; this
# script is the whole of it, and packaging/release.sh runs it before it builds a release.
#
#   versions      tools/check-version.sh: one version everywhere
#   scripts       the shell scripts parse, and pass shellcheck when it is installed
#   icons         every copy of the logo is docs/media/logo.svg
#   lock          engine/Cargo.lock is current and names no crate from outside the workspace
#                 (no `source = ` line): the engine has zero external dependencies
#   fmt           cargo fmt --all -- --check
#   clippy        cargo clippy --workspace --all-targets -- -D warnings
#   tests         cargo test --workspace, and again with --release
#   progress      docs/PROGRESS.md says what the program counts
#   wasm          cargo build --release -p cc-wasm --target wasm32-unknown-unknown
#   windows       cargo check -p cc-app -p cc-cli --target x86_64-pc-windows-gnu
#   android       packaging/android/test-rules.sh: what an update of the Android app may be (says so
#                 and passes when there is no JDK)
#   ui: install   npm ci, only when ui/node_modules is missing
#   ui: check     npm run check
#   ui: build     npm run build
#   ui: tests     npm test
#
# Usage: tools/ci.sh [--quick] [--verbose]
#
# It stops at the first step that fails and exits with 1. Each step prints one line; its
# output is kept in out/ci/<step>.log and shown only when it fails (--verbose shows it all).
#
# --quick is for the pre-push hook (tools/install-hooks.sh): it leaves out the Windows check
# and the tests in the release profile.
#
# The Rust toolchain is pinned through RUSTUP_TOOLCHAIN (default 1.94.1), which wins over
# engine/rust-toolchain.toml: a new stable Rust brings new clippy lints, and with
# `-D warnings` it would fail the gate without any change to the code. Moving to a newer Rust
# is a change of its own: edit the pin here and in packaging/build.sh, and fix what it finds.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly LOGS="$ROOT/out/ci"

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.94.1}"

die() {
  printf 'ci.sh: %s\n' "$*" >&2
  exit 1
}

quick=0
verbose=0
while (($# > 0)); do
  case "$1" in
    --quick)
      quick=1
      shift
      ;;
    --verbose)
      verbose=1
      shift
      ;;
    -h | --help)
      sed -n '2,36s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

for tool in cargo node npm; do
  command -v "$tool" > /dev/null 2>&1 || die "'$tool' is not installed"
done

mkdir -p "$LOGS"
passed=0
started=$SECONDS

# step <name> <command...>: runs the command, prints one line, stops everything on failure.
step() {
  local name="$1" log began=$SECONDS status=0
  shift
  log="$LOGS/$(tr -c 'a-z0-9\n' '-' <<< "$name").log"
  # The command runs in a subshell of its own with `set -e`, and not on the left of `||`:
  # there, bash would ignore `set -e` inside the functions that some steps are.
  set +e
  if ((verbose)); then
    printf '== %s\n' "$name"
    (set -e && "$@") 2>&1 | tee "$log"
    status=${PIPESTATUS[0]}
  else
    (set -e && "$@") > "$log" 2>&1
    status=$?
  fi
  set -e
  if ((status != 0)); then
    printf 'FAILED  %-12s (%ds)\n' "$name" "$((SECONDS - began))"
    if ((verbose == 0)); then
      printf -- '------- the last lines of %s\n' "$log"
      tail -n 40 "$log"
    fi
    printf '\nci.sh: stopped at "%s" after %d step(s) passed.\n' "$name" "$passed"
    exit 1
  fi
  printf 'ok      %-12s (%ds)\n' "$name" "$((SECONDS - began))"
  passed=$((passed + 1))
}

skip() {
  printf 'skipped %-12s (%s)\n' "$1" "$2"
}

in_engine() {
  (cd "$ROOT/engine" && "$@")
}

in_ui() {
  (cd "$ROOT/ui" && "$@")
}

check_scripts() {
  local script
  local -a scripts=("$ROOT"/tools/*.sh "$ROOT"/packaging/*.sh "$ROOT"/packaging/android/*.sh)
  for script in "${scripts[@]}"; do
    bash -n "$script"
  done
  sh -n "$ROOT/packaging/linux/install-desktop-entry.sh"
  if command -v shellcheck > /dev/null 2>&1; then
    (cd "$ROOT" && shellcheck -x "${scripts[@]}" packaging/lib/*.sh packaging/linux/*.sh)
  else
    echo "shellcheck is not installed: the scripts were only parsed"
  fi
}

check_icons() {
  local copy
  for copy in ui/public/icon.svg packaging/linux/looma.svg; do
    cmp "$ROOT/docs/media/logo.svg" "$ROOT/$copy" || { echo "run tools/make-icons.sh"; return 1; }
  done
}

check_lock() {
  # A lock file that cargo would have to rewrite could hide a new dependency: `--locked`
  # fails instead of rewriting it.
  in_engine cargo metadata --locked --format-version 1 > /dev/null
  if grep -n '^source = ' "$ROOT/engine/Cargo.lock"; then
    echo "engine/Cargo.lock names a crate from a registry or from git."
    echo "The engine depends on nothing but its own crates and std."
    return 1
  fi
}

printf 'Looma gate%s, %s\n' "$( ((quick)) && printf ' (quick)' || true)" "$(cd "$ROOT/engine" && cargo --version)"

step "versions" "$ROOT/tools/check-version.sh"
step "scripts" check_scripts
step "icons" check_icons
step "lock" check_lock
step "fmt" in_engine cargo fmt --all -- --check
step "clippy" in_engine cargo clippy --workspace --all-targets -- -D warnings
if ((quick)); then
  step "tests" in_engine cargo test --workspace
else
  # First with the checks that only run outside a release (an argument read but not declared),
  # then as it is released.
  step "tests" in_engine cargo test --workspace
  step "tests-release" in_engine cargo test --workspace --release
fi
step "progress" "$ROOT/tools/progress.sh" --check
step "wasm" in_engine cargo build --release -p cc-wasm --target wasm32-unknown-unknown
if ((quick)); then
  skip "windows" "--quick"
else
  step "windows" in_engine cargo check -p cc-app -p cc-cli --target x86_64-pc-windows-gnu
fi

step "android" "$ROOT/packaging/android/test-rules.sh"

if [[ -d "$ROOT/ui/node_modules" ]]; then
  skip "ui: install" "ui/node_modules is there"
else
  step "ui: install" in_ui npm ci --ignore-scripts --no-audit --no-fund
fi
step "ui: check" in_ui npm run check
step "ui: build" in_ui npm run build
step "ui: tests" in_ui npm test

printf '\nAll %d steps passed in %ds.\n' "$passed" "$((SECONDS - started))"
