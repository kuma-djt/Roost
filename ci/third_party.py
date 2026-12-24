"""Prints the licence texts of the crates Roost is built from. A crate that ships none stops it, so
nothing is handed out without its terms. Run from the repo root:

  python3 ci/third_party.py aarch64-unknown-linux-musl
"""

import json
import pathlib
import subprocess
import sys

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", sys.argv[1]]))
print("The crates Roost is built from, and their licence texts.")
for crate in meta["packages"]:
    if crate["id"] in meta["workspace_members"]:
        continue
    # Pidgin's licence is at the top of its repository, above the crate.
    for folder in pathlib.Path(crate["manifest_path"]).parents[:3]:
        texts = sorted(f for f in folder.iterdir() if f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")))
        if texts:
            break
    else:
        sys.exit(f"{crate['name']} ships no licence text")
    print(f"\n{'=' * 78}\n{crate['name']} {crate['version']} ({crate['license']})\n{'=' * 78}")
    for text in texts:
        print(f"\n--- {text.name}\n\n{text.read_text(encoding='utf-8')}")
