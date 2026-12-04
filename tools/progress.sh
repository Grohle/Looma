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
total, built, closed = map(int, re.match(r"(\d+) functions catalogued, (\d+) built in this version, (\d+) not applicable", stats).groups())
areas = re.findall(r"^\s+(\S+)\s+(\d+)\s+built\s+(\d+)\s+closed\s+(\d+)", stats, re.M)
# What is left to build: neither built nor closed as not applicable.
left = total - built - closed
old = path.read_text() if path.exists() else ""
history = re.findall(r"^\| \d{4}-\d\d-\d\d \|.*$", old, re.M)
share = lambda n, of: f"{100 * n / of:.1f} %"
if mode == "--check":
    if f"**{built} of {total}**" not in old:
        sys.exit(f"docs/PROGRESS.md is out of date: {built} of {total} are built. Run tools/progress.sh")
    sys.exit()
if not history or int(history[-1].split("|")[3]) != built:
    history.append(f"| {datetime.date.today()} | {version} | {built} | {share(built, total)} | {share(left, total)} |")
rows = "\n".join(f"| `{a}` | {n} | {b} | {c} | {share(int(b), int(n))} |" for a, n, b, c in areas)
path.write_text(f"""# Progress

**{built} of {total}** catalogued functions are built: **{share(built, total)}**. Not applicable:
{closed}. Left: {left}, **{share(left, total)}**.

Written by `tools/progress.sh`, never by hand. A function counts as built when a command of the
engine names its catalogue key, so this is what `looma-cli catalog stats` says. Entries that describe
the reference product itself (its accounts, installers, licences, online services) rather than
something to build are closed as not applicable, each with its reason in the entry; they are neither
built nor left. The functions are not alike in size, so the share is a measure of the way, not of
the work.

## History

| Date | Version | Built | Share | Left |
|---|---|---|---|---|
""" + "\n".join(history) + f"""

## By area

| Area | Functions | Built | Not applicable | Share built |
|---|---|---|---|---|
{rows}
""")
print(f"{built} of {total} ({share(built, total)}); {closed} not applicable; left {share(left, total)}")
PY
