#!/usr/bin/env bash
# Dispatch one approved RC/stable release and EXIT. Never monitor logs.
set -euo pipefail
cd "$(dirname "$0")/.."
phase="${1:-}"
approved_rc="${2:-}"
if [[ "$phase" != rc && "$phase" != stable ]] || [[ "$phase" = stable && -z "$approved_rc" ]] || [[ "$phase" = rc && -n "$approved_rc" ]] || [[ $# -gt 2 ]]; then
  echo "Usage: $0 rc | stable vX.Y.Z-rc.N" >&2; exit 2
fi
# Ordinary clones need no special handling; this owner's workspace may hold
# Git metadata in the ignored .local/ directory.
if [[ ! -e .git && -d .local/github.git ]]; then
  export GIT_DIR="$PWD/.local/github.git" GIT_WORK_TREE="$PWD"
fi
version="$(python3 scripts/version.py check)"
case "$version" in
  *-dev.*|*-beta.*) echo 'Local versions cannot be published.' >&2; exit 1 ;;
esac
case "$(git remote get-url origin)" in
  https://github.com/NewFolk/yajarvis-plugin-openclaw|https://github.com/NewFolk/yajarvis-plugin-openclaw.git|git@github.com:NewFolk/yajarvis-plugin-openclaw.git) ;;
  *) echo 'Unexpected origin: release only to the project repository.' >&2; exit 1 ;;
esac
[[ "$(git branch --show-current)" = main ]] || { echo 'Release only from main.' >&2; exit 1; }
expected_commit="$(git rev-parse --verify HEAD)"
[[ -z "$(git status --porcelain)" ]] || { echo 'Commit reviewed changes first; no automatic git add.' >&2; exit 1; }
# Use a single normal fetch/push and workflow dispatch; no native build here.
git -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch origin main --tags
python3 scripts/release_policy.py "$phase" --approved-rc "$approved_rc"
if git rev-parse --verify --quiet "refs/tags/v$version" >/dev/null; then
  echo "Tag v$version already exists; never overwrite a release." >&2; exit 1
fi
[[ "$(git rev-parse --verify HEAD)" = "$expected_commit" ]] || { echo 'HEAD changed during release checks.' >&2; exit 1; }
git -c credential.helper= -c 'credential.helper=!gh auth git-credential' push origin "$expected_commit:refs/heads/main"
# gh prints the run link. GitHub handles testing, packaging, publication and
# notifications. Stop here, even if the run has not yet started.
gh workflow run ci.yml --repo NewFolk/yajarvis-plugin-openclaw --ref main \
  -f phase="$phase" -f approved_rc="$approved_rc" -f expected_version="$version" -f expected_commit="$expected_commit"
