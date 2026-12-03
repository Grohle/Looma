# shellcheck shell=bash
# Sourced by build.sh, package.sh and verify.sh: what this machine keeps outside the repository.
#
#   load_toolchain   the JDK, Gradle and Android SDK that packaging/android/toolchain.sh
#                    installed (JAVA_HOME, ANDROID_HOME, GRADLE_USER_HOME, PATH), if they are
#                    there and ANDROID_HOME is not set already
#   load_signing     the Android signing key that packaging/android/create-signing-key.sh
#                    made (the four LOOMA_ANDROID_* variables), if it is there and the
#                    keystore variable is not set already
#
# Both files are written by those two scripts, in this user's home, and are read as shell.

load_toolchain() {
  local env_file="${LOOMA_TOOLCHAIN:-$HOME/.local/share/looma-toolchain}/env.sh"
  if [[ -z "${ANDROID_HOME:-}" && -f "$env_file" ]]; then
    # shellcheck source=/dev/null
    . "$env_file"
  fi
}

load_signing() {
  local env_file="${LOOMA_KEYS:-$HOME/looma-keys}/signing.env"
  if [[ -z "${LOOMA_ANDROID_KEYSTORE:-}" && -f "$env_file" ]]; then
    # shellcheck source=/dev/null
    . "$env_file"
  fi
}
