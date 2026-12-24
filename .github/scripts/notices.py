"""Collect the notices shipped by crates in the selected Cargo dependency graph."""
import json
import subprocess
import sys
from pathlib import Path

metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", sys.argv[1]
]))
used = {node["id"] for node in metadata["resolve"]["nodes"]}
for package in metadata["packages"]:
    if not package["source"] or package["id"] not in used:
        continue
    root = Path(package["manifest_path"]).parent
    files = sorted(path for path in root.iterdir()
                   if path.is_file() and path.name.lower().startswith(("license", "notice", "copyright")))
    if not files:
        sys.exit(f"Missing notices for {package['id']}")
    print(f"\n=== {package['name']} {package['version']} ({package['license']}) ===")
    for path in files:
        print(path.name)
        print(path.read_text(encoding="utf-8"))
