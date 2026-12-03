#!/usr/bin/env bash
# Creates the key every release of the Android app is signed with. Run it once.
#
# It writes, in ${LOOMA_KEYS:-$HOME/looma-keys} (outside the repository, open to
# this user only: folder 700, files 600):
#
#   looma-release.p12   the keystore (PKCS12): an RSA 4096 key under the name
#                              `looma`, with a certificate valid for 10000 days
#   signing.env                the four LOOMA_ANDROID_* variables, with a random
#                              password; packaging/package.sh reads it by itself
#
# Only `openssl` is used. The private key goes straight from one openssl into the other and
# is never on disk unprotected; the password is never shown.
#
# BACK BOTH FILES UP, somewhere that is not this computer. Android updates an app only with a
# package signed by the same key: if this key is lost, nobody can update, and every user has
# to uninstall Looma and install it again. For that reason this script never replaces
# a key that exists.
#
# Usage: packaging/android/create-signing-key.sh

set -euo pipefail

readonly KEYS="${LOOMA_KEYS:-$HOME/looma-keys}"
readonly KEYSTORE="$KEYS/looma-release.p12"
readonly ENV_FILE="$KEYS/signing.env"
readonly ALIAS="looma"

die() {
  printf 'create-signing-key.sh: %s\n' "$*" >&2
  exit 1
}

if (($# > 0)); then
  case "$1" in
    -h | --help)
      sed -n '2,21s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
fi

command -v openssl > /dev/null 2>&1 || die "'openssl' is not installed"
if [[ -e "$KEYSTORE" || -e "$ENV_FILE" ]]; then
  die "$KEYS already holds a key. It is not replaced: updates need the same key. Move it away yourself if you really mean to start over."
fi

umask 077
mkdir -p "$KEYS"
chmod 700 "$KEYS"

# 32 random bytes as 64 hexadecimal digits: nothing a shell or a tool could misread.
password="$(openssl rand -hex 32)"
export LOOMA_NEW_KEY_PASSWORD="$password"

openssl req -x509 -newkey rsa:4096 -sha256 -days 10000 -noenc \
  -subj '/CN=Looma' -keyout - -out - 2> /dev/null |
  openssl pkcs12 -export -name "$ALIAS" -out "$KEYSTORE" -passout env:LOOMA_NEW_KEY_PASSWORD

{
  printf '# The Looma Android signing key. Keep this file and the keystore secret, and back\n'
  printf '# both up: updates need the same key. Written by packaging/android/create-signing-key.sh.\n'
  printf 'export LOOMA_ANDROID_KEYSTORE=%q\n' "$KEYSTORE"
  printf 'export LOOMA_ANDROID_KEYSTORE_PASSWORD=%q\n' "$password"
  printf 'export LOOMA_ANDROID_KEY_ALIAS=%q\n' "$ALIAS"
  # A PKCS12 file has one password for the store and the key.
  printf 'export LOOMA_ANDROID_KEY_PASSWORD=%q\n' "$password"
} > "$ENV_FILE"
chmod 600 "$KEYSTORE" "$ENV_FILE"

fingerprint="$(openssl pkcs12 -in "$KEYSTORE" -passin env:LOOMA_NEW_KEY_PASSWORD -nokeys 2> /dev/null |
  openssl x509 -noout -fingerprint -sha256 | cut -d= -f2)"
unset LOOMA_NEW_KEY_PASSWORD password

printf 'The signing key is in %s\n' "$KEYS"
printf '  looma-release.p12   certificate SHA-256 %s\n' "$fingerprint"
printf '  signing.env                its password and name, read by packaging/package.sh\n'
printf 'Back both files up now, off this computer: without this key nobody can update the app.\n'
