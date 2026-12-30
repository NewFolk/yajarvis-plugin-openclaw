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
    return metadata_version(lambda path: (root / path).read_text(encoding="utf-8"))


def metadata_version(read):
    cargo = tomllib.loads(read("Cargo.toml"))["package"]
    manifest = json.loads(read("plugin.json"))
    lock = tomllib.loads(read("Cargo.lock"))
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


def next_suffix(base, phase, changelog="", current=""):
    pattern = rf"^##\s+{re.escape(base)}-{phase}\.(\d+)(?=\s|$)"
    numbers = [int(n) for n in re.findall(pattern, changelog, flags=re.MULTILINE)]
    if current.startswith(f"{base}-{phase}."):
        numbers.append(int(current.rsplit(".", 1)[1]))
    return f"{base}-{phase}.{max(numbers, default=0)+1}"


def next_development(current, changelog=""):
    current = validate_version(current)
    base, _, suffix = current.partition("-")
    if not suffix:
        major, minor, patch = (int(n) for n in base.split("."))
        base = f"{major}.{minor}.{patch+1}"
    return next_suffix(base, "dev", changelog, current)


def next_rc(current, changelog=""):
    current = validate_version(current)
    base, _, suffix = current.partition("-")
    if not suffix.startswith(("dev.", "rc.")):
        raise ValueError("An RC must follow a local dev or an earlier RC")
    return next_suffix(base, "rc", changelog, current)


def stable_version(current):
    current = validate_version(current)
    base, _, suffix = current.partition("-")
    if not suffix.startswith("rc."):
        raise ValueError("Stable promotion requires an RC version")
    return base


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("check", "notes", "set", "next-dev", "next-rc", "promote"))
    parser.add_argument("version", nargs="?")
    parser.add_argument("--stable-confirmed", action="store_true", help="Explicit owner approval of the tested RC required")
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
        changelog = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        if args.command in ("next-dev", "next-rc"):
            transition = next_development if args.command == "next-dev" else next_rc
            print(set_version(ROOT, transition(version, changelog)))
            return
        if args.command == "promote":
            if not args.stable_confirmed:
                parser.error("promote requires explicit --stable-confirmed")
            print(set_version(ROOT, stable_version(version)))
            return
        notes = release_notes(version, changelog)
        print(version if args.command == "check" else notes, end="\n" if args.command == "check" else "")
    except (ValueError, KeyError) as error:
        parser.exit(1, f"Version error: {error}\n")


if __name__ == "__main__":
    main()
