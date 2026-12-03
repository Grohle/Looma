#!/usr/bin/env bash
# Packages a Looma build. It compiles nothing: packaging/build.sh does that and then
# calls this script. It reads
#
#   engine/target/x86_64-unknown-linux-musl/release/{looma,looma-cli}
#   engine/target/x86_64-pc-windows-gnu/release/{looma.exe,looma-cli.exe}
#   ui/dist/                                        (for the Android app only)
#
# and writes, in out/release/ (emptied first, so it only ever holds one run):
#
#   Looma-<v>-linux-x64.tar.gz    the two programs, the menu entry and its installer
#   looma_<v>_amd64.deb           the same under /opt/looma, for Debian and Ubuntu
#   Looma-<v>-windows-x64.zip     the two programs for Windows
#   Looma-<v>-android.apk         the Android app, signed with the release key
#   SHA256SUMS.txt                       the checksums of the files above
#
# Usage: packaging/package.sh [--only linux,windows,android]
#
# The version is the one in engine/Cargo.toml; the script refuses to run when ui/package.json
# disagrees (tools/check-version.sh).
#
# The archives are reproducible: entries sorted, every time set to SOURCE_DATE_EPOCH (default:
# the time of the last commit), owner and group 0, fixed modes. The same binaries packaged
# twice give the same bytes. The APK is not covered by that promise (its signature block is
# written by the Android tools).
#
# The Android app needs JDK 17, Gradle and an Android SDK (packaging/android/toolchain.sh
# installs them for this user, and this script finds them by itself) and the signing key
# (packaging/android/create-signing-key.sh makes it; this script reads its signing.env by
# itself). The four LOOMA_ANDROID_* variables, when set, take the key from elsewhere.
# When something is missing the app is skipped with a message, unless `--only` names android
# or CI=true: then it is an error. There is no unsigned or debug-signed APK.
#
# Other places for the inputs: CARGO_TARGET_DIR, LOOMA_LINUX_BIN_DIR,
# LOOMA_WINDOWS_BIN_DIR, LOOMA_UI_DIST.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly OUT="$ROOT/out/release"
readonly STAGE="$ROOT/out/stage"
# The Gradle version packaging/android/toolchain.sh installs; see packaging/README.md.
readonly GRADLE_PIN="8.11.1"

# shellcheck source=packaging/lib/local-env.sh
. "$ROOT/packaging/lib/local-env.sh"

# One time zone and one collation, so that zip's timestamps and every sort are the same on
# every machine; one umask, so that staged folders are 0755 everywhere.
export TZ=UTC LC_ALL=C
umask 022

say() {
  printf '%s\n' "$*"
}

die() {
  printf 'package.sh: %s\n' "$*" >&2
  exit 1
}

need() {
  command -v "$1" > /dev/null 2>&1 || die "'$1' is not installed (needed for $2)"
}

# ---------------------------------------------------------------------------------------------
# Arguments

want_linux=1
want_windows=1
want_android=1
android_explicit=0

select_only() {
  local item
  local -a items
  IFS=',' read -r -a items <<< "$1"
  ((${#items[@]} > 0)) || die "--only needs a list (linux, windows, android)"
  want_linux=0
  want_windows=0
  want_android=0
  for item in "${items[@]}"; do
    case "$item" in
      linux) want_linux=1 ;;
      windows) want_windows=1 ;;
      android)
        want_android=1
        android_explicit=1
        ;;
      *) die "--only: unknown artifact '$item' (linux, windows, android)" ;;
    esac
  done
}

while (($# > 0)); do
  case "$1" in
    --only)
      (($# >= 2)) || die "--only needs a list (linux, windows, android)"
      select_only "$2"
      shift 2
      ;;
    --only=*)
      select_only "${1#--only=}"
      shift
      ;;
    -h | --help)
      sed -n '2,36s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

# ---------------------------------------------------------------------------------------------
# Version, time and inputs

VERSION="$("$ROOT/tools/check-version.sh")" || die "the versions do not agree (see above)"
readonly VERSION

if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
  SOURCE_DATE_EPOCH="$(git -C "$ROOT" log -1 --format=%ct 2> /dev/null)" ||
    die "no commit to take the time from: set SOURCE_DATE_EPOCH"
fi
[[ "$SOURCE_DATE_EPOCH" =~ ^[0-9]+$ ]] || die "SOURCE_DATE_EPOCH must be a number of seconds, not '$SOURCE_DATE_EPOCH'"
export SOURCE_DATE_EPOCH

target_dir="${CARGO_TARGET_DIR:-$ROOT/engine/target}"
linux_bin="${LOOMA_LINUX_BIN_DIR:-$target_dir/x86_64-unknown-linux-musl/release}"
windows_bin="${LOOMA_WINDOWS_BIN_DIR:-$target_dir/x86_64-pc-windows-gnu/release}"
ui_dist="${LOOMA_UI_DIST:-$ROOT/ui/dist}"

need tar "the archives"
need gzip "the archives"
need sha256sum "the checksums"

# The first bytes of a file, in hexadecimal: `hex_at <file> <offset> <count>`.
hex_at() {
  od -An -tx1 -j "$2" -N "$3" -- "$1" | tr -d ' \n'
}

require_elf() {
  [[ -f "$1" ]] || die "$1 is missing: run packaging/build.sh"
  [[ "$(hex_at "$1" 0 4)" == "7f454c46" && "$(hex_at "$1" 18 2)" == "3e00" ]] ||
    die "$1 is not a Linux x86-64 program"
}

require_exe() {
  [[ -f "$1" ]] || die "$1 is missing: run packaging/build.sh"
  [[ "$(hex_at "$1" 0 2)" == "4d5a" ]] || die "$1 is not a Windows program"
}

# ---------------------------------------------------------------------------------------------
# Staging: every file is put in place with an explicit mode, then everything gets one time.

put() { # put <mode> <file> <destination>
  install -D -m "$1" -- "$2" "$3"
}

render() { # render <template>: the template with its @VERSION@ filled in
  local text
  text="$(< "$1")"
  printf '%s\n' "${text//@VERSION@/"$VERSION"}"
}

stamp() { # stamp <folder>: the one time, on everything under it, links included
  find "$1" -exec touch --no-dereference --date="@$SOURCE_DATE_EPOCH" -- {} +
}

artifacts=()

built() { # built <file name in out/release>
  artifacts+=("$1")
  say "  $1  ($(du --apparent-size -k -- "$OUT/$1" | cut -f1) KiB)"
}

# ---------------------------------------------------------------------------------------------
# Linux: the tarball

package_linux_tarball() {
  local name="Looma-$VERSION"
  local dir="$STAGE/linux/$name"
  local output="Looma-$VERSION-linux-x64.tar.gz"

  put 0755 "$linux_bin/looma" "$dir/looma"
  put 0755 "$linux_bin/looma-cli" "$dir/looma-cli"
  put 0644 "$ROOT/LICENSE" "$dir/LICENSE"
  put 0644 "$ROOT/packaging/linux/looma.desktop" "$dir/looma.desktop"
  put 0644 "$ROOT/packaging/linux/looma.svg" "$dir/looma.svg"
  put 0644 "$ROOT/packaging/linux/looma-mime.xml" "$dir/looma-mime.xml"
  put 0755 "$ROOT/packaging/linux/install-desktop-entry.sh" "$dir/install-desktop-entry.sh"
  render "$ROOT/packaging/linux/README.txt.in" > "$dir/README.txt"
  chmod 0644 "$dir/README.txt"
  stamp "$STAGE/linux"

  # ustar keeps no access or change times; gzip -n keeps no name and no time of its own.
  tar --create --file=- --directory="$STAGE/linux" --format=ustar --sort=name \
    --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner -- "$name" |
    gzip -n -9 > "$OUT/$output"
  built "$output"
}

# ---------------------------------------------------------------------------------------------
# Linux: the Debian package

# The Depends line, read from the programs themselves: the C library at the version of the
# newest symbol they use, and the compiler's support library when they link it. A program that
# links anything else stops the packaging: Looma promises to need nothing more.
deb_depends() {
  local library glibc
  local -a depends=()
  local with_libgcc=0

  if ! command -v objdump > /dev/null 2>&1; then
    say "  (objdump is not installed: the package depends on libc6 with no version)" >&2
    printf 'libc6'
    return
  fi

  while IFS= read -r library; do
    case "$library" in
      libc.so.6 | libm.so.6 | libdl.so.2 | libpthread.so.0 | librt.so.1 | ld-linux-x86-64.so.2) ;;
      libgcc_s.so.1) with_libgcc=1 ;;
      *) die "a program links $library: add its package to packaging/linux/deb/control.in and to deb_depends" ;;
    esac
  done < <(objdump -p "$@" | awk '$1 == "NEEDED" { print $2 }' | sort -u)

  # Static programs link nothing and need nothing: the package then has no Depends at all.
  if ! objdump -p "$@" | grep -q 'NEEDED'; then
    return
  fi
  glibc="$(objdump -T "$@" 2> /dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | cut -d_ -f2 | sort -u -V | tail -n 1 || true)"
  if [[ -n "$glibc" ]]; then
    depends+=("libc6 (>= $glibc)")
  else
    depends+=("libc6")
  fi
  ((with_libgcc == 0)) || depends+=("libgcc-s1")

  local joined
  printf -v joined '%s, ' "${depends[@]}"
  printf '%s' "${joined%, }"
}

package_deb() {
  local root="$STAGE/deb"
  local opt="$root/opt/looma"
  local output="looma_${VERSION}_amd64.deb"
  local depends bytes control

  need dpkg-deb "the Debian package"
  need md5sum "the Debian package"

  put 0755 "$linux_bin/looma" "$opt/looma"
  put 0755 "$linux_bin/looma-cli" "$opt/looma-cli"
  put 0644 "$ROOT/LICENSE" "$opt/LICENSE"
  mkdir -p "$root/usr/bin"
  ln -s /opt/looma/looma "$root/usr/bin/looma"
  ln -s /opt/looma/looma-cli "$root/usr/bin/looma-cli"
  put 0644 "$ROOT/packaging/linux/looma.desktop" "$root/usr/share/applications/looma.desktop"
  put 0644 "$ROOT/packaging/linux/looma.svg" "$root/usr/share/icons/hicolor/scalable/apps/looma.svg"
  put 0644 "$ROOT/packaging/linux/looma-mime.xml" "$root/usr/share/mime/packages/looma.xml"
  put 0644 "$ROOT/packaging/linux/deb/copyright" "$root/usr/share/doc/looma/copyright"

  depends="$(deb_depends "$opt/looma" "$opt/looma-cli")"
  bytes="$(find "$root" -type f -printf '%s\n' | awk '{ total += $1 } END { print total + 0 }')"

  mkdir -p "$root/DEBIAN"
  control="$(< "$ROOT/packaging/linux/deb/control.in")"
  control="${control//@VERSION@/"$VERSION"}"
  control="${control//@INSTALLED_SIZE@/"$(((bytes + 1023) / 1024))"}"
  control="${control//@DEPENDS@/"$depends"}"
  # A field with no value is not a valid control field: static programs have no Depends line.
  if [[ -z "$depends" ]]; then
    control="$(grep -v '^Depends: *$' <<< "$control")"
  fi
  printf '%s\n' "$control" > "$root/DEBIAN/control"
  (cd "$root" && find opt usr -type f -print0 | sort -z | xargs -0 md5sum --) > "$root/DEBIAN/md5sums"
  chmod 0644 "$root/DEBIAN/control" "$root/DEBIAN/md5sums"
  stamp "$root"

  # gzip, not the default: Ubuntu's default (zstd) is not read by older Debian, and xz gives
  # different bytes with a different number of processor threads. dpkg-deb sorts the entries
  # and takes the time of the archive members from SOURCE_DATE_EPOCH.
  dpkg-deb --root-owner-group -Zgzip -z9 --build "$root" "$OUT/$output" > /dev/null
  built "$output"
}

# ---------------------------------------------------------------------------------------------
# Windows: the zip

package_windows() {
  local name="Looma-$VERSION"
  local dir="$STAGE/windows/$name"
  local output="Looma-$VERSION-windows-x64.zip"

  need zip "the Windows archive"

  put 0755 "$windows_bin/looma.exe" "$dir/looma.exe"
  put 0755 "$windows_bin/looma-cli.exe" "$dir/looma-cli.exe"
  # Text files with the line ends Windows programs expect.
  sed 's/$/\r/' "$ROOT/LICENSE" > "$dir/LICENSE.txt"
  render "$ROOT/packaging/windows/README.txt.in" | sed 's/$/\r/' > "$dir/README.txt"
  chmod 0644 "$dir/LICENSE.txt" "$dir/README.txt"
  stamp "$STAGE/windows"

  # -X: no owner and no extra time fields; the names come sorted, files only.
  (cd "$STAGE/windows" && find "$name" -type f -print | sort | zip -X -9 -q -@ "$OUT/$output")
  built "$output"
}

# ---------------------------------------------------------------------------------------------
# Android: the APK

# Prints why the Android app cannot be built here, one reason per line; nothing when it can.
android_obstacles() {
  local sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
  local variable

  if [[ -z "$sdk" ]]; then
    say "ANDROID_HOME is not set and there is no toolchain (run packaging/android/toolchain.sh)"
  elif [[ ! -d "$sdk" ]]; then
    say "ANDROID_HOME names $sdk, which is not a folder"
  fi
  command -v gradle > /dev/null 2>&1 || say "gradle is not on the PATH (packaging/android/toolchain.sh installs Gradle $GRADLE_PIN)"
  for variable in LOOMA_ANDROID_KEYSTORE LOOMA_ANDROID_KEYSTORE_PASSWORD \
    LOOMA_ANDROID_KEY_ALIAS LOOMA_ANDROID_KEY_PASSWORD; do
    [[ -n "${!variable:-}" ]] || say "$variable is not set (packaging/android/create-signing-key.sh makes the key)"
  done
  if [[ -n "${LOOMA_ANDROID_KEYSTORE:-}" && ! -f "${LOOMA_ANDROID_KEYSTORE}" ]]; then
    say "LOOMA_ANDROID_KEYSTORE names ${LOOMA_ANDROID_KEYSTORE}, which is not a file"
  fi
  return 0
}

package_android() {
  local project="$ROOT/packaging/android"
  local assets="$project/build-assets"
  local output="Looma-$VERSION-android.apk"
  local obstacles gradle_version line

  # Only here, so that nothing but the Android build has the key in its environment.
  load_toolchain
  load_signing
  obstacles="$(android_obstacles)"
  if [[ -n "$obstacles" ]]; then
    if [[ "${CI:-}" == "true" || "$android_explicit" == 1 ]]; then
      printf 'package.sh: the Android app cannot be built:\n%s\n' "$obstacles" >&2
      exit 1
    fi
    say "  Android: skipped. To build it (see packaging/README.md):"
    while IFS= read -r line; do
      say "    - $line"
    done <<< "$obstacles"
    return 0
  fi

  [[ -f "$ui_dist/index.html" && -f "$ui_dist/engine/looma.wasm" ]] ||
    die "$ui_dist has no index.html or no engine/looma.wasm: run packaging/build.sh"

  gradle_version="$(gradle --version 2> /dev/null | awk '$1 == "Gradle" { print $2; exit }' || true)"
  if [[ "$gradle_version" != "$GRADLE_PIN" ]]; then
    say "  (this is Gradle ${gradle_version:-of an unknown version}; releases are built with $GRADLE_PIN)"
  fi

  # The interface, as the app serves it: assets/web/ in the APK.
  rm -rf -- "$assets"
  mkdir -p "$assets"
  cp -R -- "$ui_dist" "$assets/web"

  ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" gradle --no-daemon --console=plain \
    --project-dir "$project" clean assembleRelease \
    "-PloomaVersion=$VERSION" "-PloomaAssets=$assets"
  put 0644 "$project/app/build/outputs/apk/release/app-release.apk" "$OUT/$output"
  built "$output"
}

# ---------------------------------------------------------------------------------------------
# Run

if ((want_linux)); then
  require_elf "$linux_bin/looma"
  require_elf "$linux_bin/looma-cli"
  # A stale build would be packaged under the new version's name: ask the programs themselves.
  reported="$("$linux_bin/looma-cli" --version)" || die "$linux_bin/looma-cli does not run"
  [[ "$reported" == "looma-cli $VERSION" ]] ||
    die "$linux_bin/looma-cli says '$reported', not version $VERSION: build again"
  reported="$("$linux_bin/looma" --version)" || die "$linux_bin/looma does not run"
  [[ "$reported" == "looma $VERSION" ]] ||
    die "$linux_bin/looma says '$reported', not version $VERSION: build again"
fi
if ((want_windows)); then
  require_exe "$windows_bin/looma.exe"
  require_exe "$windows_bin/looma-cli.exe"
fi

rm -rf -- "$OUT" "$STAGE"
mkdir -p "$OUT" "$STAGE"

say "Looma $VERSION, times set to $(date --utc --date="@$SOURCE_DATE_EPOCH" '+%Y-%m-%d %H:%M:%S UTC'):"
if ((want_linux)); then
  package_linux_tarball
  package_deb
fi
if ((want_windows)); then
  package_windows
fi
if ((want_android)); then
  package_android
fi

((${#artifacts[@]} > 0)) || die "nothing was built"
(cd "$OUT" && sha256sum -- "${artifacts[@]}" > SHA256SUMS.txt)
say "  SHA256SUMS.txt"
rm -rf -- "$STAGE"
say "in $OUT"
