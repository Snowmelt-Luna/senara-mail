#!/usr/bin/env python3
"""Verify that every declared version of Senara Mail is identical.

The version lives in four places:
  - Cargo.toml                         [workspace.package] version
  - apps/desktop/src-tauri/Cargo.toml  [package] version
  - apps/desktop/package.json          "version"
  - apps/desktop/src-tauri/tauri.conf.json  "version"

Run from the repository root:  python3 scripts/check-versions.py
Exits non-zero and prints a diff-like report when they drift apart.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read_cargo_package_version(path: Path, section: str) -> str:
    text = path.read_text(encoding="utf-8")
    header = f"[{section}]"
    if header not in text:
        raise SystemExit(f"{path}: missing {header}")
    body = text.split(header, 1)[1]
    # Stop at the next table header so we only look inside `section`.
    next_table = re.search(r"^\[", body, flags=re.MULTILINE)
    if next_table:
        body = body[: next_table.start()]
    match = re.search(r'^version\s*=\s*"([^"]+)"', body, flags=re.MULTILINE)
    if not match:
        raise SystemExit(f"{path}: no version under {header}")
    return match.group(1)


def read_json_version(path: Path) -> str:
    data = json.loads(path.read_text(encoding="utf-8"))
    version = data.get("version")
    if not isinstance(version, str) or not version:
        raise SystemExit(f"{path}: missing string version")
    return version


def main() -> int:
    sources = {
        "Cargo.toml [workspace.package]": read_cargo_package_version(
            ROOT / "Cargo.toml", "workspace.package"
        ),
        "apps/desktop/src-tauri/Cargo.toml [package]": read_cargo_package_version(
            ROOT / "apps/desktop/src-tauri/Cargo.toml", "package"
        ),
        "apps/desktop/package.json": read_json_version(ROOT / "apps/desktop/package.json"),
        "apps/desktop/src-tauri/tauri.conf.json": read_json_version(
            ROOT / "apps/desktop/src-tauri/tauri.conf.json"
        ),
    }

    width = max(len(name) for name in sources)
    for name, version in sources.items():
        print(f"{name.ljust(width)}  {version}")

    distinct = set(sources.values())
    if len(distinct) != 1:
        print(
            "\nversion mismatch: all four declarations must match the same semver",
            file=sys.stderr,
        )
        return 1
    print(f"\nOK: version is consistently {distinct.pop()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
