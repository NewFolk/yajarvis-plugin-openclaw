#!/usr/bin/env bash
# Local-only development ZIP. No GitHub push, tag, or release.
set -euo pipefail
cd "$(dirname "$0")/.."
version="$(python3 scripts/version.py check)"
[[ "$version" == *-dev.* ]] || { echo 'Set a local dev version with scripts/version.py next-dev first.' >&2; exit 1; }
exec bash scripts/build-arm64.sh "${1:-arm64}"
