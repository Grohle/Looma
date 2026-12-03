#!/usr/bin/env bash
# Installs what the Android app is built with, for this user only: no sudo, nothing outside
# one folder, ${LOOMA_TOOLCHAIN:-$HOME/.local/share/looma-toolchain}. Delete the
# folder and it is all gone.
#
#   jdk-17.0.21.1+2/     Eclipse Temurin JDK 17 (the Android Gradle Plugin 8.9 asks for JDK 17)
#   gradle-8.11.1/       Gradle, the version that plugin was made for
#   android-sdk/         the Android command-line tools 19.0, and with their sdkmanager the
#                        platform android-35 and the build tools 35.0.0
#   gradle-home/         Gradle's own cache (the plugin and its libraries, fetched at the
#                        first build from Google's and Maven Central's repositories)
#   env.sh               JAVA_HOME, ANDROID_HOME, GRADLE_USER_HOME and PATH for all of it
#
# Usage: packaging/android/toolchain.sh [--accept-licences]
#
# The Android SDK comes under Google's licences. Without --accept-licences, sdkmanager shows
# them and asks; with it, this script answers yes to all of them for you.
#
# Every download is checked against a SHA-256 written below before it is unpacked:
#   - Temurin and Gradle publish theirs (the .sha256.txt and .sha256 files next to the archive).
#   - Google publishes only a SHA-1 for the command-line tools (in its repository manifest,
#     repository2-3.xml). The SHA-256 below is that of the file whose SHA-1 matched the
#     manifest on 2026-12-03; both are checked.
#   - What sdkmanager fetches (platform, build tools) is checked by sdkmanager itself against
#     the SHA-1 of the same manifest. There is no SHA-256 from the publisher to pin here.
#
# Run it again at any time: what is installed is left alone. packaging/build.sh,
# package.sh and verify.sh read env.sh by themselves when the folder exists.

set -euo pipefail

readonly TOOLCHAIN="${LOOMA_TOOLCHAIN:-$HOME/.local/share/looma-toolchain}"

readonly JDK_DIR="jdk-17.0.21.1+2"
readonly JDK_FILE="OpenJDK17U-jdk_x64_linux_hotspot_17.0.21.1_2.tar.gz"
readonly JDK_URL="https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21.1%2B2/$JDK_FILE"
readonly JDK_SHA256="0b0ac5eab6db6abaec68c9913bcddb31321e5da411c45073d520d9c125e6f7b4"

readonly GRADLE_VERSION="8.11.1"
readonly GRADLE_FILE="gradle-$GRADLE_VERSION-bin.zip"
readonly GRADLE_URL="https://services.gradle.org/distributions/$GRADLE_FILE"
readonly GRADLE_SHA256="f397b287023acdba1e9f6fc5ea72d22dd63669d59ed4a289a29b1a76eee151c6"

readonly CMDLINE_FILE="commandlinetools-linux-13114758_latest.zip"
readonly CMDLINE_URL="https://dl.google.com/android/repository/$CMDLINE_FILE"
readonly CMDLINE_SHA1="5fdcc763663eefb86a5b8879697aa6088b041e70"
readonly CMDLINE_SHA256="7ec965280a073311c339e571cd5de778b9975026cfcbe79f2b1cdcb1e15317ee"

readonly PLATFORM="android-35"
readonly BUILD_TOOLS="35.0.0"

say() {
  printf '%s\n' "$*"
}

die() {
  printf 'toolchain.sh: %s\n' "$*" >&2
  exit 1
}

accept=0
while (($# > 0)); do
  case "$1" in
    --accept-licences | --accept-licenses)
      accept=1
      shift
      ;;
    -h | --help)
      sed -n '2,29s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

[[ "$(uname -s)-$(uname -m)" == "Linux-x86_64" ]] || die "this installs the Linux x86-64 tools only"
for tool in curl tar unzip sha256sum sha1sum; do
  command -v "$tool" > /dev/null 2>&1 || die "'$tool' is not installed"
done

mkdir -p "$TOOLCHAIN/downloads"

# fetch <url> <file name> <sha256>: the file in downloads/, downloaded if it is not there or
# not whole, and never used unless its SHA-256 is the expected one.
fetch() {
  local url="$1" file="$TOOLCHAIN/downloads/$2" expected="$3" actual
  if [[ -f "$file" ]]; then
    actual="$(sha256sum -- "$file" | cut -d' ' -f1)"
    [[ "$actual" == "$expected" ]] && return 0
    rm -f -- "$file"
  fi
  say "  downloading $2"
  curl --fail --location --silent --show-error --retry 3 --output "$file.part" "$url" ||
    die "cannot download $url"
  actual="$(sha256sum -- "$file.part" | cut -d' ' -f1)"
  if [[ "$actual" != "$expected" ]]; then
    rm -f -- "$file.part"
    die "$2 has the SHA-256 $actual, not $expected: not using it"
  fi
  mv -- "$file.part" "$file"
}

# ---------------------------------------------------------------------------------------------
# JDK

readonly JAVA_HOME_DIR="$TOOLCHAIN/$JDK_DIR"
if [[ -x "$JAVA_HOME_DIR/bin/java" ]]; then
  say "JDK: $JAVA_HOME_DIR (already there)"
else
  say "JDK: Eclipse Temurin $JDK_DIR"
  fetch "$JDK_URL" "$JDK_FILE" "$JDK_SHA256"
  rm -rf -- "$JAVA_HOME_DIR"
  tar -xzf "$TOOLCHAIN/downloads/$JDK_FILE" -C "$TOOLCHAIN"
  [[ -x "$JAVA_HOME_DIR/bin/java" ]] || die "the JDK archive did not unpack to $JAVA_HOME_DIR"
fi

# ---------------------------------------------------------------------------------------------
# Gradle

readonly GRADLE_DIR="$TOOLCHAIN/gradle-$GRADLE_VERSION"
if [[ -x "$GRADLE_DIR/bin/gradle" ]]; then
  say "Gradle: $GRADLE_DIR (already there)"
else
  say "Gradle: $GRADLE_VERSION"
  fetch "$GRADLE_URL" "$GRADLE_FILE" "$GRADLE_SHA256"
  rm -rf -- "$GRADLE_DIR"
  unzip -q "$TOOLCHAIN/downloads/$GRADLE_FILE" -d "$TOOLCHAIN"
  [[ -x "$GRADLE_DIR/bin/gradle" ]] || die "the Gradle archive did not unpack to $GRADLE_DIR"
fi

# ---------------------------------------------------------------------------------------------
# Android SDK

readonly SDK="$TOOLCHAIN/android-sdk"
readonly SDKMANAGER="$SDK/cmdline-tools/latest/bin/sdkmanager"
if [[ -x "$SDKMANAGER" ]]; then
  say "Android command-line tools: $SDK/cmdline-tools/latest (already there)"
else
  say "Android command-line tools: 19.0"
  fetch "$CMDLINE_URL" "$CMDLINE_FILE" "$CMDLINE_SHA256"
  [[ "$(sha1sum -- "$TOOLCHAIN/downloads/$CMDLINE_FILE" | cut -d' ' -f1)" == "$CMDLINE_SHA1" ]] ||
    die "$CMDLINE_FILE does not have the SHA-1 of Google's manifest"
  rm -rf -- "$TOOLCHAIN/cmdline-unpack" "$SDK/cmdline-tools/latest"
  mkdir -p "$TOOLCHAIN/cmdline-unpack" "$SDK/cmdline-tools"
  unzip -q "$TOOLCHAIN/downloads/$CMDLINE_FILE" -d "$TOOLCHAIN/cmdline-unpack"
  # The archive holds one folder, cmdline-tools/; sdkmanager wants to live in
  # <sdk>/cmdline-tools/<version>/.
  mv -- "$TOOLCHAIN/cmdline-unpack/cmdline-tools" "$SDK/cmdline-tools/latest"
  rm -rf -- "$TOOLCHAIN/cmdline-unpack"
  [[ -x "$SDKMANAGER" ]] || die "the command-line tools did not unpack to $SDK/cmdline-tools/latest"
fi

if [[ -f "$SDK/platforms/$PLATFORM/android.jar" && -x "$SDK/build-tools/$BUILD_TOOLS/apksigner" ]]; then
  say "Android platform $PLATFORM and build tools $BUILD_TOOLS: already there"
else
  say "Android platform $PLATFORM and build tools $BUILD_TOOLS (through sdkmanager)"
  if ((accept)); then
    say "  accepting the Android SDK licences for you (--accept-licences)"
    # sdkmanager asks once per licence; a file of answers, so that no pipe is cut short.
    answers="$TOOLCHAIN/downloads/yes.txt"
    for _ in $(seq 1 64); do
      printf 'y\n'
    done > "$answers"
    JAVA_HOME="$JAVA_HOME_DIR" "$SDKMANAGER" --sdk_root="$SDK" --licenses < "$answers" > /dev/null
    rm -f -- "$answers"
  else
    JAVA_HOME="$JAVA_HOME_DIR" "$SDKMANAGER" --sdk_root="$SDK" --licenses
  fi
  JAVA_HOME="$JAVA_HOME_DIR" "$SDKMANAGER" --sdk_root="$SDK" --install \
    "platforms;$PLATFORM" "build-tools;$BUILD_TOOLS" > /dev/null
  [[ -f "$SDK/platforms/$PLATFORM/android.jar" && -x "$SDK/build-tools/$BUILD_TOOLS/apksigner" ]] ||
    die "sdkmanager did not install the platform or the build tools (were the licences accepted?)"
fi

# ---------------------------------------------------------------------------------------------
# env.sh

mkdir -p "$TOOLCHAIN/gradle-home"
{
  printf '# Written by packaging/android/toolchain.sh: the tools the Looma Android app is built with.\n'
  printf 'export JAVA_HOME=%q\n' "$JAVA_HOME_DIR"
  printf 'export ANDROID_HOME=%q\n' "$SDK"
  printf 'export GRADLE_USER_HOME=%q\n' "$TOOLCHAIN/gradle-home"
  # shellcheck disable=SC2016  # $PATH is for the shell that reads env.sh, not for this one
  printf 'export PATH=%q:%q:"$PATH"\n' "$GRADLE_DIR/bin" "$JAVA_HOME_DIR/bin"
} > "$TOOLCHAIN/env.sh"

say ""
say "Ready. The Looma scripts read $TOOLCHAIN/env.sh by themselves; for a shell of"
say "your own, source it:"
say ""
cat -- "$TOOLCHAIN/env.sh"
