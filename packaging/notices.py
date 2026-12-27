"""Collect notices from the locked Linux dependency graph for binary packages."""
import json
import sys
from pathlib import Path

metadata = json.load(sys.stdin)
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    if package["id"] in metadata["workspace_members"]:
        continue
    root = Path(package["manifest_path"]).parent
    files = sorted(f for f in root.iterdir() if f.is_file() and
                   f.name.lower().startswith(("license", "licence", "copying", "copyright", "notice")))
    if not files:
        raise SystemExit(f"Missing license text for {package['name']}")
    print(f"{package['name']} {package['version']} ({package['license']})")
    for file in files:
        print(f"--- {file.name} ---")
        print(file.read_text(encoding="utf-8"))
