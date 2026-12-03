#!/usr/bin/env bash
# The version-agreement check.
#
# Looma has one version: `version` under `[workspace.package]` in engine/Cargo.toml.
# Everything else that states a version must repeat it. This script fails when
#
#   - that version is not three plain numbers (X.Y.Z), or its minor or patch number is over 99
#     (the Android versionCode is major*10000 + minor*100 + patch, and must keep growing);
#   - ui/package.json (or ui/package-lock.json, when there is one) says something else;
#   - `--tag <tag>` is given and the tag is not `v` + the version.
#
# On success it prints the version, alone, on standard output; the packaging scripts read it
# from there, so nothing else parses Cargo.toml.
#
# Usage: tools/check-version.sh [--tag vX.Y.Z]

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

die() {
  printf 'check-version: %s\n' "$*" >&2
  exit 1
}

tag=""
tag_given=0
while (($# > 0)); do
  case "$1" in
    --tag)
      (($# >= 2)) || die "--tag needs a value"
      tag="$2"
      tag_given=1
      shift 2
      ;;
    --tag=*)
      tag="${1#--tag=}"
      tag_given=1
      shift
      ;;
    -h | --help)
      sed -n '2,15s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *)
      die "unknown argument '$1' (usage: tools/check-version.sh [--tag vX.Y.Z])"
      ;;
  esac
done

cargo_toml="$root/engine/Cargo.toml"
package_json="$root/ui/package.json"
package_lock="$root/ui/package-lock.json"

[[ -f "$cargo_toml" ]] || die "engine/Cargo.toml is missing"
[[ -f "$package_json" ]] || die "ui/package.json is missing"
command -v node > /dev/null 2>&1 || die "node is needed to read ui/package.json"

# The value of `version` inside the [workspace.package] table, and nowhere else.
version="$(
  awk '
    /^[[:space:]]*\[/ {
      inside = ($0 ~ /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/)
      next
    }
    inside && /^[[:space:]]*version[[:space:]]*=/ {
      if (match($0, /"[^"]*"/)) {
        print substr($0, RSTART + 1, RLENGTH - 2)
        exit
      }
    }
  ' "$cargo_toml"
)"
[[ -n "$version" ]] || die "engine/Cargo.toml has no version under [workspace.package]"

if [[ ! "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
  die "the version '$version' in engine/Cargo.toml is not X.Y.Z"
fi
major="${BASH_REMATCH[1]}"
minor="${BASH_REMATCH[2]}"
patch="${BASH_REMATCH[3]}"
if ((minor > 99 || patch > 99)); then
  die "the version $version has a minor or patch number over 99: the Android versionCode could not grow"
fi
if ((major * 10000 + minor * 100 + patch < 1)); then
  die "the version $version gives the Android versionCode 0: start at 0.0.1"
fi

# A JSON file's string at the given keys ("version", or "packages" "" "version").
json_string() {
  node -e '
    const [file, ...keys] = process.argv.slice(1);
    let value = JSON.parse(require("node:fs").readFileSync(file, "utf8"));
    for (const key of keys) value = value == null ? undefined : value[key];
    if (typeof value !== "string") process.exit(3);
    process.stdout.write(value);
  ' "$@"
}

failed=0
disagree() {
  printf 'check-version: %s says %s, engine/Cargo.toml says %s\n' "$1" "$2" "$version" >&2
  failed=1
}

ui_version="$(json_string "$package_json" version)" || die "ui/package.json has no version"
[[ "$ui_version" == "$version" ]] || disagree "ui/package.json" "$ui_version"

if [[ -f "$package_lock" ]]; then
  lock_version="$(json_string "$package_lock" version)" || die "ui/package-lock.json has no version"
  [[ "$lock_version" == "$version" ]] || disagree "ui/package-lock.json" "$lock_version"
  # Lock files from npm 7 on repeat it for the root package.
  if lock_root="$(json_string "$package_lock" packages "" version)"; then
    [[ "$lock_root" == "$version" ]] || disagree "ui/package-lock.json (root package)" "$lock_root"
  fi
fi

if ((tag_given)); then
  if [[ "$tag" != "v$version" ]]; then
    printf 'check-version: the tag is %s, but the version is %s (the tag must be v%s)\n' \
      "${tag:-empty}" "$version" "$version" >&2
    failed=1
  fi
fi

((failed == 0)) || exit 1
printf '%s\n' "$version"
