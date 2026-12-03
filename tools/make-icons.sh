#!/usr/bin/env bash
# Draws packaging/windows/looma.ico from docs/media/logo.svg and copies the logo to the places
# that carry it. Run it after changing the logo, and commit what it writes. Needs Chrome or
# Chromium (LOOMA_CHROME, or the first one found) and Python 3.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
chrome="${LOOMA_CHROME:-}"
for candidate in google-chrome google-chrome-stable chromium chromium-browser; do
  [[ -n "$chrome" ]] || chrome="$(command -v "$candidate" || true)"
done
[[ -n "$chrome" ]] || { echo "make-icons.sh: no Chrome or Chromium found; set LOOMA_CHROME" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cp "$ROOT/docs/media/logo.svg" "$ROOT/ui/public/icon.svg"
cp "$ROOT/docs/media/logo.svg" "$ROOT/packaging/linux/looma.svg"

for size in 16 24 32 48 64 256; do
  printf '<body style="margin:0"><img src="file://%s" style="display:block;width:%spx;height:%spx">' \
    "$ROOT/docs/media/logo.svg" "$size" "$size" > "$work/$size.html"
  "$chrome" --headless --disable-gpu --user-data-dir="$work/profile" --default-background-color=00000000 \
    --window-size="$size,$size" --screenshot="$work/$size.png" "file://$work/$size.html" 2> /dev/null
done

python3 -I - "$work" "$ROOT/packaging/windows/looma.ico" <<'PY'
import struct, sys

work, out = sys.argv[1:]
images = [(size, open(f"{work}/{size}.png", "rb").read()) for size in (16, 24, 32, 48, 64, 256)]
for size, data in images:
    found = struct.unpack(">II", data[16:24])
    if found != (size, size):
        sys.exit(f"make-icons.sh: the {size} px picture came out {found}")
header, at = struct.pack("<HHH", 0, 1, len(images)), 6 + 16 * len(images)
for size, data in images:
    header += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at)
    at += len(data)
open(out, "wb").write(header + b"".join(data for _, data in images))
PY
echo "icons written"
