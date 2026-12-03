#!/usr/bin/env bash
# Writes docs/PROGRESS.md: how much of the catalogue is built, area by area, as the program itself
# counts it, and a line in the history when the number has changed.
#
# Usage: tools/progress.sh           writes the file
#        tools/progress.sh --check   fails if the file does not say what the program counts

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.94.1}"
stats="$(cd "$ROOT/engine" && cargo run --quiet --release -p cc-cli -- catalog stats)"
version="$("$ROOT/tools/check-version.sh")"

python3 -I - "$ROOT/docs/PROGRESS.md" "$version" "${1:-}" "$stats" <<'PY'
import datetime, pathlib, re, sys

path, version, mode, stats = pathlib.Path(sys.argv[1]), *sys.argv[2:]
total, built = map(int, re.match(r"(\d+) functions catalogued, (\d+) built", stats).groups())
areas = re.findall(r"^\s+(\S+)\s+(\d+)\s+built\s+(\d+)", stats, re.M)
old = path.read_text() if path.exists() else ""
history = re.findall(r"^\| \d{4}-\d\d-\d\d \|.*$", old, re.M)
share = lambda n, of: f"{100 * n / of:.1f} %"
if mode == "--check":
    if f"**{built} of {total}**" not in old:
        sys.exit(f"docs/PROGRESS.md is out of date: {built} of {total} are built. Run tools/progress.sh")
    sys.exit()
if not history or int(history[-1].split("|")[3]) != built:
    history.append(f"| {datetime.date.today()} | {version} | {built} | {share(built, total)} | {share(total - built, total)} |")
rows = "\n".join(f"| `{a}` | {n} | {b} | {share(int(b), int(n))} |" for a, n, b in areas)
path.write_text(f"""# Progress

**{built} of {total}** catalogued functions are built: **{share(built, total)}**. Left: {total - built},
**{share(total - built, total)}**.

Written by `tools/progress.sh`, never by hand. A function counts as built when a command of the
engine names its catalogue key, so this is what `looma-cli catalog stats` says. The functions are not
alike in size, and some entries describe the reference product itself (accounts, installation) rather
than something to build, so the share is a measure of the way, not of the work.

## History

| Date | Version | Built | Share | Left |
|---|---|---|---|---|
""" + "\n".join(history) + f"""

## By area

| Area | Functions | Built | Share |
|---|---|---|---|
{rows}
""")
print(f"{built} of {total} ({share(built, total)}); left {share(total - built, total)}")
PY
