#!/bin/sh
# Adds Looma to this user's applications menu, from the folder this script is in:
# a menu entry that starts the `looma` next to it, the icon, and the `.looma` file
# type. Everything goes under ~/.local/share (or $XDG_DATA_HOME); nothing needs root.
#
#   ./install-desktop-entry.sh              install
#   ./install-desktop-entry.sh --uninstall  remove what it installed
#
# Move the folder afterwards and the entry points nowhere: run this again from the new place.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/looma.desktop"
icon="$data/icons/hicolor/scalable/apps/looma.svg"
mime="$data/mime/packages/looma.xml"

# The desktop reads these caches; without the tools it finds the files at the next login.
refresh() {
  if command -v update-mime-database > /dev/null 2>&1; then
    update-mime-database "$data/mime" > /dev/null 2>&1 || true
  fi
  if command -v update-desktop-database > /dev/null 2>&1; then
    update-desktop-database "$data/applications" > /dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache > /dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$data/icons/hicolor" > /dev/null 2>&1 || true
  fi
}

case "${1:-}" in
  "") ;;
  --uninstall)
    rm -f "$entry" "$icon" "$mime"
    refresh
    echo "Removed Looma from the applications menu."
    exit 0
    ;;
  -h | --help)
    sed -n '2,9s/^# \{0,1\}//p' "$0"
    exit 0
    ;;
  *)
    echo "install-desktop-entry.sh: unknown argument '$1' (try --help)" >&2
    exit 2
    ;;
esac

for file in looma looma.desktop looma.svg looma-mime.xml; do
  if [ ! -f "$here/$file" ]; then
    echo "install-desktop-entry.sh: $here/$file is missing" >&2
    exit 1
  fi
done

mkdir -p "$(dirname "$entry")" "$(dirname "$icon")" "$(dirname "$mime")"
cp "$here/looma.svg" "$icon"
cp "$here/looma-mime.xml" "$mime"

# The Exec line holds the program's full path, quoted as the Desktop Entry Specification asks:
# inside double quotes, with \ " ` $ escaped by a backslash; then every backslash doubled once
# more (a desktop file's own string escape) and every % doubled (a literal percent sign).
program=$(printf '%s' "$here/looma" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in
    Exec=*) printf 'Exec="%s" %%f\n' "$program" ;;
    *) printf '%s\n' "$line" ;;
  esac
done < "$here/looma.desktop" > "$entry"

refresh
echo "Added Looma to the applications menu ($entry)."
