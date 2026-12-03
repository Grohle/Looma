#!/usr/bin/env bash
# Installs the git hook of this repository: before every `git push`, the quick gate
# (tools/ci.sh --quick) runs, and a push that fails it is not sent.
#
# Usage: tools/install-hooks.sh [--uninstall]
#
# To push once without the gate: git push --no-verify
#
# Hooks are not part of what git clones, so run this once in every checkout.

set -euo pipefail

readonly MARK="# Looma pre-push hook (tools/install-hooks.sh)"

die() {
  printf 'install-hooks.sh: %s\n' "$*" >&2
  exit 1
}

root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel 2> /dev/null)" ||
  die "this is not a git checkout"
hooks="$(cd "$root" && git rev-parse --git-path hooks)"
[[ "$hooks" == /* ]] || hooks="$root/$hooks"
hook="$hooks/pre-push"

case "${1:-}" in
  "") ;;
  --uninstall)
    if [[ -f "$hook" ]] && grep -qxF "$MARK" "$hook"; then
      rm -f -- "$hook"
      echo "Removed $hook"
    else
      echo "There is no Looma pre-push hook to remove."
    fi
    exit 0
    ;;
  -h | --help)
    sed -n '2,9s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
    exit 0
    ;;
  *) die "unknown argument '$1' (try --help)" ;;
esac

if [[ -e "$hook" ]] && ! grep -qxF "$MARK" "$hook"; then
  die "$hook exists and is not ours: it is left alone. Add 'tools/ci.sh --quick' to it yourself."
fi

mkdir -p "$hooks"
cat > "$hook" << HOOK
#!/usr/bin/env bash
$MARK
# Runs the quick gate before a push. To push once without it: git push --no-verify
root="\$(git rev-parse --show-toplevel)" || exit 1
echo "pre-push: tools/ci.sh --quick (skip once with: git push --no-verify)"
# git gives the hook the refs on standard input; the gate does not read them.
exec "\$root/tools/ci.sh" --quick < /dev/null
HOOK
chmod +x "$hook"

echo "Installed $hook"
echo "Every git push now runs tools/ci.sh --quick first. To skip it once: git push --no-verify"
