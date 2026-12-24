#!/usr/bin/env python3
"""Prints the licences of the Rust libraries that are built into Pakarppu."""

import json
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-unknown-linux-gnu"
NAMES = ("LICEN", "COPY", "NOTICE", "UNLICENSE")

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
    )
)
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
root = metadata["resolve"]["root"]

# Follows normal dependencies only, not those for building or testing.
found, waiting = set(), [root]
while waiting:
    current = waiting.pop()
    if current not in found:
        found.add(current)
        waiting += [
            dependency["pkg"]
            for dependency in nodes[current]["deps"]
            if any(kind["kind"] is None for kind in dependency["dep_kinds"])
        ]
found.discard(root)

print("Pakarppu includes the following Rust libraries. Their licences follow.\n")
missing = []
for package in sorted((packages[i] for i in found), key=lambda p: (p["name"], p["version"])):
    print("=" * 78)
    print(package["name"], package["version"], "-", package["license"] or package["license_file"])
    print(package["repository"] or "")
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(NAMES))
    if not files:
        missing.append(package["name"])
    for file in files:
        print(f"\n--- {file.name} ---\n")
        print(file.read_text(errors="replace"))
if missing:
    sys.exit(f"No licence file found for: {', '.join(missing)}")
