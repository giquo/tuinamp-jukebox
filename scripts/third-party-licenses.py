#!/usr/bin/env python3
"""Write THIRD-PARTY-LICENSES.md: every crate the build uses, with its license.

Run from the repo root after changing dependencies:
    python3 scripts/third-party-licenses.py
"""
import json
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root))
crates = sorted(
    (p for p in meta["packages"] if p.get("source")),
    key=lambda p: (p["name"].lower(), p["version"]),
)

lines = [
    "# Third-party licenses",
    "",
    "TUInamp Jukebox is MIT or Apache-2.0 (see `LICENSE-MIT` and",
    "`LICENSE-APACHE`). It is built from the crates below, each under the",
    "license shown. Where a crate offers a choice (`A OR B`), it is used",
    "under the permissive one.",
    "",
    "The MPL-2.0 crates (`symphonia-*`, `option-ext`, `termina`) are used",
    "unmodified. Their source is in the crates and in this repository, and",
    "their license text is at <https://mozilla.org/MPL/2.0/>.",
    "",
    "## Sound effects",
    "",
    "The \"baah\" sounds in `assets/sounds/` are from Pixabay, under the",
    "Pixabay Content License: Maria Malm (`baah-teoglas.mp3`), P F",
    "(`baah-stu9.mp3`) and Universfield (`baah-universfield.mp3`).",
    "",
    "## Crates",
    "",
    "| Crate | Version | License | Repository |",
    "| --- | --- | --- | --- |",
]
for p in crates:
    lic = (p.get("license") or "UNKNOWN").replace("|", "\\|")
    repo = p.get("repository") or ""
    lines.append(f"| {p['name']} | {p['version']} | {lic} | {repo} |")
lines.append("")
(root / "THIRD-PARTY-LICENSES.md").write_text("\n".join(lines))
print(f"{len(crates)} crates written to THIRD-PARTY-LICENSES.md")
