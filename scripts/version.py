#!/usr/bin/env python3
"""One version across Cargo metadata, the manifest, and release notes (Python 3.11+)."""
import argparse
import json
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]
NAME = "yajarvis-openclaw-async"
PATTERN = re.compile(r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-(?:dev|beta|rc)\.[1-9]\d*)?\Z", re.ASCII)


def validate_version(version):
    if not isinstance(version, str) or not PATTERN.fullmatch(version):
        raise ValueError("Use X.Y.Z or X.Y.Z-dev.N / -beta.N / -rc.N (N >= 1)")
    return version


def current_version(root=ROOT):
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]
    manifest = json.loads((root / "plugin.json").read_text(encoding="utf-8"))
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    entries = [p for p in lock["package"] if p["name"] == NAME and "source" not in p]
    if cargo["name"] != NAME or manifest["id"] != "openclaw-async" or len(entries) != 1:
        raise ValueError("Root package / installed plugin identity changed")
    version = validate_version(cargo["version"])
    if manifest["version"] != version or entries[0]["version"] != version:
        raise ValueError("Version mismatch: Cargo.toml, Cargo.lock, plugin.json")
    return version


def release_notes(version, changelog):
    # Match the entire first token, not e.g. 0.2.3-dev.1 for 0.2.3.
    pattern = rf"^##\s+{re.escape(validate_version(version))}(?=\s|$)[^\n]*\n(.*?)(?=^##\s|\Z)"
    matches = re.findall(pattern, changelog, flags=re.MULTILINE | re.DOTALL)
    if len(matches) != 1 or not matches[0].strip():
        raise ValueError(f"CHANGELOG.md must have one non-empty '## {version} — ...' section")
    return matches[0].strip() + "\n"


def set_version(root, new):
    old = current_version(root)
    new = validate_version(new)
    manifest_path = root / "plugin.json"
    cargo_path = root / "Cargo.toml"
    lock_path = root / "Cargo.lock"
    cargo, n = re.subn(rf'(?m)^version = "{re.escape(old)}"$', f'version = "{new}"', cargo_path.read_text(encoding="utf-8"), count=1)
    lock, m = re.subn(rf'(?m)^name = "{NAME}"\nversion = "{re.escape(old)}"$', f'name = "{NAME}"\nversion = "{new}"', lock_path.read_text(encoding="utf-8"), count=1)
    if (n, m) != (1, 1):
        raise ValueError("Unable to identify local package version fields")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    manifest["version"] = new
    # No dependency changes, no network resolution: update only the root package version.
    cargo_path.write_text(cargo, encoding="utf-8")
    lock_path.write_text(lock, encoding="utf-8")
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    return current_version(root)


def next_development(current):
    current = validate_version(current)
    base, _, suffix = current.partition("-")
    if not suffix:
        major, minor, patch = (int(n) for n in base.split("."))
        return f"{major}.{minor}.{patch+1}-dev.1"
    if suffix.startswith("dev."):
        return f"{base}-dev.{int(suffix.split('.')[1])+1}"
    raise ValueError("Beta/RC already in progress; choose the next version explicitly with set")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("check", "notes", "set", "next-dev", "promote"))
    parser.add_argument("version", nargs="?")
    parser.add_argument("--hardware-confirmed", action="store_true", help="Explicit acceptance required for promotion")
    args = parser.parse_args()
    try:
        if args.command == "set":
            if args.version is None:
                parser.error("set requires a version")
            print(set_version(ROOT, args.version))
            return
        if args.version is not None:
            parser.error("only set accepts a version")
        version = current_version()
        if args.command == "next-dev":
            print(set_version(ROOT, next_development(version)))
            return
        if args.command == "promote":
            if not args.hardware_confirmed or "-" not in version:
                parser.error("promote requires a prerelease and explicit --hardware-confirmed")
            print(set_version(ROOT, version.split("-")[0]))
            return
        notes = release_notes(version, (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
        print(version if args.command == "check" else notes, end="\n" if args.command == "check" else "")
    except (ValueError, KeyError) as error:
        parser.exit(1, f"Version error: {error}\n")


if __name__ == "__main__":
    main()
