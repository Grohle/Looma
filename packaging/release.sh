#!/usr/bin/env bash
# Makes a release of Looma, on this machine, from the commit that is checked out:
#
#   1. tools/ci.sh                 the whole gate
#   2. packaging/build.sh          everything, the signed Android app included
#   3. packaging/verify.sh         the packages are what they should be, and work
#   4. with --publish only: the tag v<version> is created and pushed, and the GitHub release
#      of that tag is created with the files of out/release/ (notes from
#      docs/release-notes/v<version>.md when there is one, else notes GitHub writes).
#
# Usage: packaging/release.sh [--publish]
#
# Without --publish it stops after step 3 and says what it would upload. Nothing leaves this
# machine, and it can be run as often as you like.
#
# --publish is refused, before anything is built, when
#   - there are changes that are not committed (tracked or untracked): a release is a commit;
#   - the tag v<version> exists already, here or on GitHub: a release is never rewritten;
#   - `gh` is missing or not signed in.
# A step that fails stops the release; nothing is tagged or uploaded unless all three passed.
#
# GitHub only stores the result. The repository is private, and so are its releases; this
# script uploads nowhere else.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly OUT="$ROOT/out/release"

say() {
  printf '\n==== %s\n' "$*"
}

die() {
  printf 'release.sh: %s\n' "$*" >&2
  exit 1
}

publish=0
while (($# > 0)); do
  case "$1" in
    --publish)
      publish=1
      shift
      ;;
    -h | --help)
      sed -n '2,24s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *) die "unknown argument '$1' (try --help)" ;;
  esac
done

version="$("$ROOT/tools/check-version.sh")" || die "the versions do not agree (see above)"
readonly version
readonly tag="v$version"
readonly notes="$ROOT/docs/release-notes/$tag.md"

# Fails when the work tree differs from the commit in any way git reports.
require_clean_tree() {
  local changes
  changes="$(git -C "$ROOT" status --porcelain)" || die "this is not a git checkout"
  if [[ -n "$changes" ]]; then
    printf 'release.sh: %s. A release is published from a commit, and these are not in one:\n%s\n' "$1" "$changes" >&2
    exit 1
  fi
}

if ((publish)); then
  command -v gh > /dev/null 2>&1 || die "'gh' is not installed: it creates the GitHub release"
  gh auth status > /dev/null 2>&1 || die "'gh' is not signed in (gh auth login)"
  require_clean_tree "there are uncommitted changes"
  if git -C "$ROOT" rev-parse --quiet --verify "refs/tags/$tag" > /dev/null; then
    die "the tag $tag exists already. A release is never rewritten: raise the version in engine/Cargo.toml and ui/package.json."
  fi
  # 0: the tag is on GitHub; 2: it is not; anything else: GitHub could not be asked.
  remote_status=0
  git -C "$ROOT" ls-remote --exit-code --tags origin "refs/tags/$tag" > /dev/null 2>&1 || remote_status=$?
  case "$remote_status" in
    0) die "the tag $tag exists already on GitHub. A release is never rewritten." ;;
    2) ;;
    *) die "cannot ask the remote 'origin' whether the tag $tag exists (no network, or no such remote)" ;;
  esac
  commit="$(git -C "$ROOT" rev-parse HEAD)"
fi

say "1/3 The gate (tools/ci.sh)"
"$ROOT/tools/ci.sh"

say "2/3 The build (packaging/build.sh)"
# Named one by one: an artifact that cannot be built is then an error, not a skipped line.
"$ROOT/packaging/build.sh" --only linux,windows,android

say "3/3 The packages (packaging/verify.sh)"
"$ROOT/packaging/verify.sh" --expect linux,windows,android

files=(
  "$OUT/Looma-$version-linux-x64.tar.gz"
  "$OUT/looma_${version}_amd64.deb"
  "$OUT/Looma-$version-windows-x64.zip"
  "$OUT/Looma-$version-android.apk"
  "$OUT/SHA256SUMS.txt"
)
for file in "${files[@]}"; do
  [[ -f "$file" ]] || die "$file is missing after a build that reported success"
done

if ((publish == 0)); then
  say "Looma $version is built and checked. Nothing was published."
  printf 'With --publish, the tag %s would be created at %s and pushed, and these files\n' \
    "$tag" "$(git -C "$ROOT" rev-parse --short HEAD 2> /dev/null || printf 'the current commit')"
  printf 'uploaded to its GitHub release, with %s:\n' \
    "$([[ -f "$notes" ]] && printf 'the notes in docs/release-notes/%s.md' "$tag" || printf 'notes written by GitHub (there is no docs/release-notes/%s.md)' "$tag")"
  for file in "${files[@]}"; do
    printf '  %s  (%s bytes)\n' "${file#"$ROOT/"}" "$(stat -c %s "$file")"
  done
  exit 0
fi

# The build must not have touched anything tracked, and the commit must still be the one
# that was checked.
require_clean_tree "the build changed the work tree"
[[ "$(git -C "$ROOT" rev-parse HEAD)" == "$commit" ]] || die "the commit changed while the release was being built"

say "Publishing $tag"
git -C "$ROOT" tag --annotate "$tag" --message "Looma $version" "$commit"
# The gate has just run in full; the pre-push hook would only run part of it again.
if ! git -C "$ROOT" push --no-verify origin "refs/tags/$tag"; then
  git -C "$ROOT" tag --delete "$tag" > /dev/null
  die "the tag could not be pushed; it was removed here again, and nothing was published"
fi

if [[ -f "$notes" ]]; then
  notes_from=(--notes-file "$notes")
else
  notes_from=(--generate-notes)
fi
if ! (cd "$ROOT" && gh release create "$tag" --verify-tag --title "Looma $version" "${notes_from[@]}" "${files[@]}"); then
  die "the tag $tag is pushed, but the GitHub release was not created. Create it by hand with: gh release create $tag --verify-tag --title 'Looma $version' out/release/*"
fi

say "Looma $version is released."
(cd "$ROOT" && gh release view "$tag" --json url --jq .url)
