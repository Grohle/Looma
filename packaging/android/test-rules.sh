#!/usr/bin/env bash
# Runs the tests of the Android app's update rules (UpdateRules.java), which have nothing of
# Android in them: a JDK is enough, and packaging/android/toolchain.sh installs one.
#
# Usage: packaging/android/test-rules.sh
#
# tools/ci.sh runs it. Without a JDK it says so and succeeds: the gate does not need the Android
# toolchain, a release does.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
readonly ROOT
readonly OUT="$ROOT/out/android-rules"

# shellcheck source=packaging/lib/local-env.sh
. "$ROOT/packaging/lib/local-env.sh"
load_toolchain

if ! command -v javac > /dev/null 2>&1 || ! command -v java > /dev/null 2>&1; then
  echo "there is no JDK here (packaging/android/toolchain.sh installs one): the rules were not tested"
  exit 0
fi

rm -rf -- "$OUT"
mkdir -p "$OUT"
javac -Xlint:all -Werror -d "$OUT" \
  "$ROOT/packaging/android/app/src/main/java/app/looma/UpdateRules.java" \
  "$ROOT/packaging/android/tests/app/looma/UpdateRulesTest.java"
java -cp "$OUT" app.looma.UpdateRulesTest
