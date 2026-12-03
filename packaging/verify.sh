#!/usr/bin/env bash
# Checks the packages in out/release/ before anyone gets them. It reports every problem it
# finds and exits with 1 if there was one. packaging/release.sh runs it between building and
# publishing; it can be run by itself at any time.
#
#   checksums   SHA256SUMS.txt matches, and lists every file of the folder
#   tarball     its exact contents, owner 0; `looma-cli --version`; a project is created
#               with a block and rendered to a PNG; `looma --serve-only` answers `/`
#               with the real interface and `/api/info` with the token (and 401 without it)
#   .deb        its fields (no Depends on a browser or a dialog program), its contents, the
#               programs in it run. It is not installed: that needs root. --install-deb does
#               it where sudo is at hand (`sudo dpkg -i`, run the installed command line,
#               remove it again)
#   zip         its exact contents, both programs are Windows x86-64 programs, CRLF text
#   APK         signed (and not with a debug key), package app.looma, version, minSdk
#               29, target 35, the two permissions updating needs and no other, the interface
#               inside with the module uncompressed
#
# Usage: packaging/verify.sh [--expect linux,windows,android] [--install-deb]
#
# `--expect` makes a missing artifact a problem (a release expects all three); without it,
# whatever is in the folder is checked. The APK checks need the Android SDK's build tools,
# which packaging/android/toolchain.sh installs.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly DIR="$ROOT/out/release"

export LC_ALL=C

# shellcheck source=packaging/lib/local-env.sh
. "$ROOT/packaging/lib/local-env.sh"
# apksigner and aapt2, when packaging/android/toolchain.sh installed them.
load_toolchain

problems=0
server_pid=""
work=""

ok() {
  printf '  ok       %s\n' "$*"
}

problem() {
  printf '  PROBLEM  %s\n' "$*"
  problems=$((problems + 1))
}

skipped() {
  printf '  skipped  %s\n' "$*"
}

die() {
  printf 'verify.sh: %s\n' "$*" >&2
  exit 1
}

stop_server() {
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2> /dev/null || true
    wait "$server_pid" 2> /dev/null || true
    server_pid=""
  fi
}

cleanup() {
  stop_server
  [[ -z "$work" ]] || rm -rf -- "$work"
}
trap cleanup EXIT

# ---------------------------------------------------------------------------------------------
# Arguments

expect_linux=0
expect_windows=0
expect_android=0
install_deb=0

while (($# > 0)); do
  case "$1" in
    --expect | --expect=*)
      if [[ "$1" == --expect ]]; then
        (($# >= 2)) || die "--expect needs a list (linux, windows, android)"
        list="$2"
        shift 2
      else
        list="${1#--expect=}"
        shift
      fi
      IFS=',' read -r -a items <<< "$list"
      for item in "${items[@]}"; do
        case "$item" in
          linux) expect_linux=1 ;;
          windows) expect_windows=1 ;;
          android) expect_android=1 ;;
          *) die "--expect: unknown artifact '$item' (linux, windows, android)" ;;
        esac
      done
      ;;
    --install-deb)
      install_deb=1
      shift
      ;;
    -h | --help)
      sed -n '2,24s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

VERSION="$("$ROOT/tools/check-version.sh")" || die "the versions do not agree (see above)"
readonly VERSION
[[ -f "$DIR/SHA256SUMS.txt" ]] || die "$DIR/SHA256SUMS.txt is missing: run packaging/build.sh"
work="$(mktemp -d)"

readonly TARBALL="Looma-$VERSION-linux-x64.tar.gz"
readonly DEB="looma_${VERSION}_amd64.deb"
readonly ZIP="Looma-$VERSION-windows-x64.zip"
readonly APK="Looma-$VERSION-android.apk"
readonly APK_PERMISSIONS="uses-permission: name='android.permission.INTERNET'
uses-permission: name='android.permission.REQUEST_INSTALL_PACKAGES'"

# ---------------------------------------------------------------------------------------------
# Helpers

hex_at() { # hex_at <file> <offset> <count>
  od -An -tx1 -j "$2" -N "$3" -- "$1" | tr -d ' \n'
}

# Compares a listing with the expected one, both as sorted lines.
same_listing() { # same_listing <what> <actual> <expected>
  if [[ "$2" == "$3" ]]; then
    ok "$1 holds exactly what it should"
  else
    problem "$1 does not hold what it should:"
    diff <(printf '%s\n' "$3") <(printf '%s\n' "$2") | sed 's/^/             /' || true
  fi
}

# The command line, end to end: its version, a new project with a block, a render to PNG.
exercise_cli() { # exercise_cli <what> <program>
  local what="$1" cli="$2" reported
  local dir
  dir="$(mktemp -d -p "$work")"

  if ! reported="$("$cli" --version 2>&1)"; then
    problem "$what: looma-cli --version failed: $reported"
    return
  fi
  if [[ "$reported" != "looma-cli $VERSION" ]]; then
    problem "$what: looma-cli --version says '$reported', not 'looma-cli $VERSION'"
    return
  fi
  ok "$what: looma-cli --version says $VERSION"

  if ! "$cli" new "$dir/shirt.looma" --block t-shirt > "$dir/new.log" 2>&1; then
    problem "$what: looma-cli new --block t-shirt failed: $(< "$dir/new.log")"
    return
  fi
  if ! "$cli" render "$dir/shirt.looma" -o "$dir/shirt.png" --size 240x320 --frames 2 > "$dir/render.log" 2>&1; then
    problem "$what: looma-cli render failed: $(< "$dir/render.log")"
    return
  fi
  if [[ ! -s "$dir/shirt.png" || "$(hex_at "$dir/shirt.png" 0 8)" != "89504e470d0a1a0a" ]]; then
    problem "$what: the render is not a PNG image"
    return
  fi
  ok "$what: a new project with a block renders to a PNG ($(stat -c %s "$dir/shirt.png") bytes)"
}

# The shell without a window: the page and the API, over the loopback interface.
exercise_shell() { # exercise_shell <program>
  local shell="$1" log="$work/shell.log"
  local url="" port token base page info status

  if ! command -v curl > /dev/null 2>&1; then
    skipped "looma --serve-only (curl is not installed)"
    return
  fi

  if [[ "$("$shell" --version 2>&1)" == "looma $VERSION" ]]; then
    ok "looma --version says $VERSION"
  else
    problem "looma --version does not say 'looma $VERSION'"
  fi

  # --serve-only opens no window and prints the address it serves, token included
  # (docs/HOST.md): http://127.0.0.1:<port>/#token=<hex>. Its log goes to a folder of ours.
  "$shell" --serve-only --data-dir "$work/shell-data" > "$log" 2>&1 &
  server_pid=$!
  for _ in $(seq 1 100); do
    url="$(grep -o -m 1 'http://127\.0\.0\.1:[0-9][0-9]*/#token=[0-9a-f][0-9a-f]*' "$log" || true)"
    [[ -z "$url" ]] || break
    kill -0 "$server_pid" 2> /dev/null || break
    sleep 0.1
  done
  if [[ -z "$url" ]]; then
    problem "looma --serve-only printed no address within 10 seconds; it said: $(head -c 400 "$log")"
    stop_server
    return
  fi
  token="${url##*#token=}"
  port="${url#http://127.0.0.1:}"
  port="${port%%/*}"
  base="http://127.0.0.1:$port"

  if page="$(curl --silent --show-error --fail --max-time 10 "$base/" 2>&1)"; then
    if ! grep -qi '<!doctype html' <<< "$page"; then
      problem "the shell's / is not an HTML page"
    elif grep -q 'The interface was not built into this program' <<< "$page"; then
      problem "the shell carries the placeholder page, not the interface (it was compiled without ui/dist)"
    else
      ok "the shell serves the interface at /"
    fi
  else
    problem "the shell does not answer /: $page"
  fi

  if [[ "$(curl --silent --max-time 10 "$base/engine/looma.wasm" | od -An -tx1 -N 4 | tr -d ' \n')" == "0061736d" ]]; then
    ok "the shell serves the engine at /engine/looma.wasm"
  else
    problem "the shell does not serve a WebAssembly module at /engine/looma.wasm"
  fi

  if info="$(curl --silent --show-error --fail --max-time 10 -H "X-Looma-Token: $token" "$base/api/info" 2>&1)"; then
    if grep -Eq '"app" *: *"looma"' <<< "$info" &&
      grep -Eq "\"version\" *: *\"${VERSION//./\\.}\"" <<< "$info" &&
      grep -Eq '"platform" *: *"linux"' <<< "$info"; then
      ok "the shell's /api/info names the app, version $VERSION and the platform"
    else
      problem "the shell's /api/info is not what docs/HOST.md says: $info"
    fi
  else
    problem "the shell refuses /api/info with its own token: $info"
  fi

  status="$(curl --silent --output /dev/null --write-out '%{http_code}' --max-time 10 "$base/api/info" || true)"
  if [[ "$status" == "401" ]]; then
    ok "the shell refuses /api/info without the token (401)"
  else
    problem "the shell answers /api/info without the token with $status, not 401"
  fi

  stop_server
}

# ---------------------------------------------------------------------------------------------
# Checksums

verify_checksums() {
  local listed present
  if (cd "$DIR" && sha256sum --check --strict --quiet SHA256SUMS.txt); then
    ok "SHA256SUMS.txt matches"
  else
    problem "SHA256SUMS.txt does not match the files"
  fi
  listed="$(sed 's/^[0-9a-f]*  //' "$DIR/SHA256SUMS.txt" | sort)"
  present="$(find "$DIR" -mindepth 1 -maxdepth 1 ! -name SHA256SUMS.txt -printf '%f\n' | sort)"
  if [[ "$listed" == "$present" ]]; then
    ok "SHA256SUMS.txt lists every file of the folder"
  else
    problem "SHA256SUMS.txt and the folder disagree (listed: $(tr '\n' ' ' <<< "$listed"); present: $(tr '\n' ' ' <<< "$present"))"
  fi
}

# ---------------------------------------------------------------------------------------------
# Linux tarball

verify_tarball() {
  local archive="$DIR/$TARBALL" top="Looma-$VERSION" expected owners
  if [[ ! -f "$archive" ]]; then
    if ((expect_linux)); then problem "$TARBALL is missing"; fi
    return
  fi
  printf '%s\n' "$TARBALL"

  expected="$(printf '%s\n' "$top/" "$top/LICENSE" "$top/README.txt" "$top/looma" \
    "$top/looma-cli" "$top/looma-mime.xml" "$top/looma.desktop" \
    "$top/looma.svg" "$top/install-desktop-entry.sh" | sort)"
  same_listing "the tarball" "$(tar -tzf "$archive" | sort)" "$expected"

  owners="$(tar -tvzf "$archive" --numeric-owner | awk '{ print $2 }' | sort -u)"
  if [[ "$owners" == "0/0" ]]; then
    ok "every entry belongs to owner 0, group 0"
  else
    problem "the tarball has entries that do not belong to 0/0: $(tr '\n' ' ' <<< "$owners")"
  fi

  mkdir -p "$work/tarball"
  tar -xzf "$archive" -C "$work/tarball"
  if [[ -x "$work/tarball/$top/looma" && -x "$work/tarball/$top/looma-cli" &&
    -x "$work/tarball/$top/install-desktop-entry.sh" ]]; then
    ok "the programs and the installer script are executable"
  else
    problem "a program or the installer script is not executable"
  fi
  if grep -q "Looma $VERSION" "$work/tarball/$top/README.txt"; then
    ok "README.txt names version $VERSION"
  else
    problem "README.txt does not name version $VERSION"
  fi

  exercise_cli "tarball" "$work/tarball/$top/looma-cli"
  exercise_shell "$work/tarball/$top/looma"
}

# ---------------------------------------------------------------------------------------------
# Debian package

verify_deb() {
  local package="$DIR/$DEB" field depends recommends expected listing owners log
  if [[ ! -f "$package" ]]; then
    if ((expect_linux)); then problem "$DEB is missing"; fi
    return
  fi
  printf '%s\n' "$DEB"
  if ! command -v dpkg-deb > /dev/null 2>&1; then
    skipped "the .deb (dpkg-deb is not installed)"
    return
  fi

  for field in "Package=looma" "Version=$VERSION" "Architecture=amd64"; do
    if [[ "$(dpkg-deb --field "$package" "${field%%=*}")" == "${field#*=}" ]]; then
      ok "${field%%=*}: ${field#*=}"
    else
      problem "${field%%=*} is '$(dpkg-deb --field "$package" "${field%%=*}")', not '${field#*=}'"
    fi
  done
  depends="$(dpkg-deb --field "$package" Depends)"
  recommends="$(dpkg-deb --field "$package" Recommends)"
  if grep -Eqi 'chrom|edge|brave|zenity|kdialog|firefox' <<< "$depends"; then
    problem "Depends names a browser or a dialog program: $depends"
  else
    ok "Depends: ${depends:-nothing (the programs are static)}"
  fi
  if grep -q 'chromium' <<< "$recommends" && grep -q 'zenity | kdialog' <<< "$recommends"; then
    ok "Recommends: $recommends"
  else
    problem "Recommends does not name a browser and 'zenity | kdialog': $recommends"
  fi

  expected="$(printf '%s\n' \
    ./ ./opt/ ./opt/looma/ ./opt/looma/LICENSE ./opt/looma/looma \
    ./opt/looma/looma-cli ./usr/ ./usr/bin/ \
    "./usr/bin/looma -> /opt/looma/looma" \
    "./usr/bin/looma-cli -> /opt/looma/looma-cli" \
    ./usr/share/ ./usr/share/applications/ ./usr/share/applications/looma.desktop \
    ./usr/share/doc/ ./usr/share/doc/looma/ ./usr/share/doc/looma/copyright \
    ./usr/share/icons/ ./usr/share/icons/hicolor/ ./usr/share/icons/hicolor/scalable/ \
    ./usr/share/icons/hicolor/scalable/apps/ ./usr/share/icons/hicolor/scalable/apps/looma.svg \
    ./usr/share/mime/ ./usr/share/mime/packages/ ./usr/share/mime/packages/looma.xml | sort)"
  listing="$(dpkg-deb --fsys-tarfile "$package" | tar -tvf - --numeric-owner)"
  same_listing "the .deb" "$(awk '{ $1 = $2 = $3 = $4 = $5 = ""; sub(/^ +/, ""); print }' <<< "$listing" | sort)" "$expected"
  owners="$(awk '{ print $2 }' <<< "$listing" | sort -u)"
  if [[ "$owners" == "0/0" ]]; then
    ok "every file belongs to root"
  else
    problem "the .deb has files that do not belong to root: $(tr '\n' ' ' <<< "$owners")"
  fi

  mkdir -p "$work/deb"
  dpkg-deb --extract "$package" "$work/deb"
  exercise_cli ".deb, unpacked" "$work/deb/opt/looma/looma-cli"

  if ((install_deb == 0)); then
    skipped "installing the .deb (ask for it with --install-deb; it uses sudo)"
    return
  fi
  if ! log="$(sudo dpkg --install "$package" 2>&1)"; then
    problem "dpkg --install failed: $(tail -n 5 <<< "$log")"
    return
  fi
  if [[ "$(command -v looma-cli)" == "/usr/bin/looma-cli" && "$(command -v looma)" == "/usr/bin/looma" ]]; then
    ok "installed: looma and looma-cli are in /usr/bin"
  else
    problem "installed, but the programs are not found in /usr/bin"
  fi
  exercise_cli ".deb, installed" looma-cli
  if log="$(sudo dpkg --remove looma 2>&1)" && [[ ! -e /opt/looma && ! -e /usr/bin/looma ]]; then
    ok "removed again, nothing left in /opt/looma or /usr/bin"
  else
    problem "dpkg --remove left files behind or failed: $(tail -n 5 <<< "$log")"
  fi
}

# ---------------------------------------------------------------------------------------------
# Windows zip

# True when the file is a Windows program for x86-64: "MZ", then at the offset stored at 0x3c
# the signature "PE\0\0" followed by the machine 0x8664.
is_windows_x64() {
  local offset
  [[ "$(hex_at "$1" 0 2)" == "4d5a" ]] || return 1
  offset="$(od -An -tu4 -j 60 -N 4 -- "$1" | tr -d ' \n')"
  [[ "$(hex_at "$1" "$offset" 6)" == "504500006486" ]]
}

verify_zip() {
  local archive="$DIR/$ZIP" top="Looma-$VERSION" expected program dlls
  if [[ ! -f "$archive" ]]; then
    if ((expect_windows)); then problem "$ZIP is missing"; fi
    return
  fi
  printf '%s\n' "$ZIP"
  if ! command -v unzip > /dev/null 2>&1; then
    skipped "the zip (unzip is not installed)"
    return
  fi

  expected="$(printf '%s\n' "$top/LICENSE.txt" "$top/README.txt" "$top/looma-cli.exe" "$top/looma.exe" | sort)"
  same_listing "the zip" "$(unzip -Z -1 "$archive" | sort)" "$expected"

  mkdir -p "$work/zip"
  unzip -q "$archive" -d "$work/zip"
  for program in looma.exe looma-cli.exe; do
    if [[ -f "$work/zip/$top/$program" ]] && is_windows_x64 "$work/zip/$top/$program"; then
      ok "$program is a Windows x86-64 program"
    else
      problem "$program is not a Windows x86-64 program"
    fi
  done
  # The zip holds no DLL, so the programs may load only what Windows itself has. The DLLs of
  # the mingw-w64 runtime (libgcc_s_seh-1.dll, libwinpthread-1.dll) all start with "lib".
  if command -v x86_64-w64-mingw32-objdump > /dev/null 2>&1; then
    for program in looma.exe looma-cli.exe; do
      dlls="$(x86_64-w64-mingw32-objdump -p "$work/zip/$top/$program" 2> /dev/null | awk '$1 == "DLL" && $2 == "Name:" { print $3 }' | sort -u | tr '\n' ' ')"
      if [[ -z "$dlls" ]]; then
        problem "$program: its list of DLLs could not be read"
      elif grep -Eqi '(^| )lib[^ ]*\.dll' <<< "$dlls"; then
        problem "$program needs a DLL that Windows does not have: $dlls"
      else
        ok "$program loads only DLLs of Windows: $dlls"
      fi
    done
  else
    skipped "the DLLs the Windows programs load (x86_64-w64-mingw32-objdump is not installed)"
  fi

  if grep -q "Looma $VERSION" "$work/zip/$top/README.txt" &&
    [[ "$(grep -c $'\r$' "$work/zip/$top/README.txt")" == "$(wc -l < "$work/zip/$top/README.txt")" ]]; then
    ok "README.txt names version $VERSION and has Windows line ends"
  else
    problem "README.txt does not name version $VERSION or has Unix line ends"
  fi
}

# ---------------------------------------------------------------------------------------------
# Android APK

verify_apk() {
  local package="$DIR/$APK" sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" tools="" candidate
  local major minor patch code certificates badging names permissions
  if [[ ! -f "$package" ]]; then
    if ((expect_android)); then problem "$APK is missing"; fi
    return
  fi
  printf '%s\n' "$APK"

  # The build tools the app is built with, else the newest installed.
  if [[ -n "$sdk" && -x "$sdk/build-tools/35.0.0/apksigner" ]]; then
    tools="$sdk/build-tools/35.0.0"
  elif [[ -n "$sdk" && -d "$sdk/build-tools" ]]; then
    while IFS= read -r candidate; do
      if [[ -x "$candidate/apksigner" && -x "$candidate/aapt2" ]]; then
        tools="$candidate"
      fi
    done < <(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V)
  fi
  if [[ -z "$tools" ]]; then
    if ((expect_android)); then
      problem "the APK cannot be checked: no Android build tools under ANDROID_HOME"
    else
      skipped "the APK (no Android build tools under ANDROID_HOME)"
    fi
    return
  fi

  if certificates="$("$tools/apksigner" verify --min-sdk-version 29 --print-certs "$package" 2>&1)"; then
    if grep -qi 'CN=Android Debug' <<< "$certificates"; then
      problem "the APK is signed with a debug key"
    elif grep -q 'certificate SHA-256 digest' <<< "$certificates"; then
      ok "signed: $(grep -m 1 'certificate SHA-256 digest' <<< "$certificates")"
    else
      problem "apksigner printed no certificate: $certificates"
    fi
  else
    problem "apksigner does not verify the APK: $certificates"
  fi

  IFS=. read -r major minor patch <<< "$VERSION"
  code=$((major * 10000 + minor * 100 + patch))
  if badging="$("$tools/aapt2" dump badging "$package" 2>&1)"; then
    if grep -q "^package: name='app.looma' versionCode='$code' versionName='$VERSION'" <<< "$badging"; then
      ok "package app.looma, versionCode $code, versionName $VERSION"
    else
      problem "the package line is not app.looma / $code / $VERSION: $(grep -m 1 '^package:' <<< "$badging")"
    fi
    # aapt2 has printed the minimum as `sdkVersion` and as `minSdkVersion`, by its own version.
    if grep -Eq "^(sdkVersion|minSdkVersion):'29'" <<< "$badging" && grep -q "^targetSdkVersion:'35'" <<< "$badging"; then
      ok "minSdk 29, targetSdk 35"
    else
      problem "minSdk is not 29 or targetSdk is not 35: $(grep -E '^(sdkVersion|minSdkVersion|targetSdkVersion):' <<< "$badging" | tr '\n' ' ')"
    fi
    # Exactly these, whatever a library or a later change would add (AndroidManifest.xml says what
    # each is for). Every line aapt2 prints about permissions counts: uses-permission,
    # uses-permission-sdk-23 and the ones it implies.
    permissions="$(grep '^uses-\(implied-\)\?permission' <<< "$badging" | sort || true)"
    if [[ "$permissions" == "$APK_PERMISSIONS" ]]; then
      ok "the APK asks for INTERNET and REQUEST_INSTALL_PACKAGES, and for nothing else"
    else
      problem "the APK does not ask for exactly INTERNET and REQUEST_INSTALL_PACKAGES: ${permissions:-nothing}"
    fi
  else
    problem "aapt2 cannot read the APK: $badging"
  fi

  if command -v unzip > /dev/null 2>&1; then
    names="$(unzip -Z -1 "$package")"
    if grep -qx 'assets/web/index.html' <<< "$names" && grep -qx 'assets/web/engine/looma.wasm' <<< "$names"; then
      ok "the interface and the engine are inside (assets/web/)"
    else
      problem "assets/web/index.html or assets/web/engine/looma.wasm is not in the APK"
    fi
    if unzip -v "$package" assets/web/engine/looma.wasm | grep -q ' Stored '; then
      ok "the engine is stored uncompressed"
    else
      problem "the engine is compressed inside the APK (noCompress did not apply)"
    fi
  fi
}

# ---------------------------------------------------------------------------------------------

printf 'Looma %s, %s\n' "$VERSION" "$DIR"
verify_checksums
verify_tarball
verify_deb
verify_zip
verify_apk

if ((problems > 0)); then
  printf '\n%d problem(s).\n' "$problems"
  exit 1
fi
printf '\nEverything checked is in order.\n'
