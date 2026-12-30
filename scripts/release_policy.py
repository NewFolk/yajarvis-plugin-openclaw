#!/usr/bin/env python3
"""Fail-closed release gates; GitHub Actions performs all release checks."""
import argparse
import json
from pathlib import Path
import subprocess
import tomllib

from version import ROOT, NAME, current_version, metadata_version, release_notes, stable_version


def check_phase(version, phase, approved_rc=""):
    if phase == "verify":
        return
    if phase == "rc" and "-rc." in version and not approved_rc:
        return
    if phase == "stable" and approved_rc.startswith("v") and stable_version(approved_rc[1:]) == version:
        return
    raise ValueError("Publish only an RC, or promote its explicitly approved tag to stable")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def normalize_version(path, contents):
    if path == "plugin.json":
        obj = json.loads(contents)
        obj.pop("version")
    else:
        obj = tomllib.loads(contents)
        if path == "Cargo.toml":
            obj["package"].pop("version")
        else:
            entries = [p for p in obj["package"] if p["name"] == NAME and "source" not in p]
            if len(entries) != 1:
                raise ValueError("Unexpected root package in Cargo.lock")
            entries[0].pop("version")
    return obj


def approved_commit(tag):
    # Resolve the tag once. A same-named branch is not a release candidate.
    commit = git("rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}").strip()
    actual = metadata_version(lambda path: git("show", f"{commit}:{path}"))
    if tag != f"v{actual}":
        raise ValueError("Approved RC tag does not match the candidate's three version fields")
    return commit


def verify_promotion(approved_rc):
    # The previously published RC and final commit must have the same build
    # inputs. Only the version fields and documentation may differ.
    paths = git("diff", "--name-only", "--no-renames", approved_rc, "HEAD").splitlines()
    metadata = {"Cargo.toml", "Cargo.lock", "plugin.json"}
    for path in paths:
        if path in metadata:
            old = git("show", f"{approved_rc}:{path}")
            new = git("show", f"HEAD:{path}")
            if normalize_version(path, old) != normalize_version(path, new):
                raise ValueError(f"Build metadata changed since RC: {path}")
        elif path in {"CHANGELOG.md", "README.md", "README.en.md", "CONTRIBUTING.md", "SECURITY.md"} or path.startswith("docs/"):
            continue
        else:
            raise ValueError(f"Build input changed since RC: {path}; publish a new RC")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("phase", choices=("verify", "rc", "stable"))
    p.add_argument("--approved-rc", default="")
    args = p.parse_args()
    version = current_version(ROOT)
    notes = release_notes(version, (ROOT / "CHANGELOG.md").read_text())
    check_phase(version, args.phase, args.approved_rc)
    if args.phase == "stable":
        if "Hardware status:" not in notes:
            raise ValueError("Stable notes must disclose actual hardware status")
        commit = approved_commit(args.approved_rc)
        verify_promotion(commit)
        print(commit)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, subprocess.CalledProcessError) as e:
        raise SystemExit(f"Release gate: {e}")
