# Development and release policy

## Three phases

| Phase | Version example | Where | Approval |
|---|---|---|---|
| 1 — Experiment | `0.2.5-dev.1` | Local ZIP only | Normal development |
| 2 — Release candidate | `0.2.5-rc.1` | GitHub **prerelease** | Maintainer says “make RC” |
| 3 — Stable | `0.2.5` | GitHub **Latest**; community catalog | Maintainer explicitly accepts the published RC |

### 1. Local development

Use `python3 scripts/version.py next-dev` (or `set X.Y.Z-dev.N` for an intentional minor/major version), add the matching changelog section, implement the change and run `bash scripts/build-dev.sh` for the local test speaker. Subsequent local iterations increment `dev.N`; returning from an RC to dev keeps the base version and increments the highest dev counter in the changelog. No pushes, public dev tags or public dev ZIPs. Run targeted local tests when needed; the default dev build is fast and does not repeat the entire test suite. See [building](docs/BUILDING.md).

### 2. Public RC — only when approved

1. `python3 scripts/version.py next-rc` selects `rc.N` for the current base version (including any earlier RC numbers in the changelog).
2. Add the exact RC release notes section and describe hardware status/limitations honestly. Commit reviewed public files to `main` (only explicit paths; never `git add -A` on a private dev workspace).
3. Run `bash scripts/release.sh rc`. It validates the committed version and clean tree, checks tags, pushes once and dispatches the release workflow once, then **exits**. It does not wait or read CI logs.

GitHub Actions handles all tests, all three architectures, Linux QEMU, verified ZIPs, immutable tag and prerelease publication. Ordinary pushes do not launch duplicate builds. Dev/legacy beta versions cannot be published by the workflow. Public RCs do not appear as Latest in the community catalog. Install an RC manually over the existing plugin, without uninstalling.

The release script pushes the reviewed commit and passes its SHA to Actions. If the branch moves to another commit before dispatch resolves, the release check stops even if both commits have the same version. Review the new branch state before another dispatch.

### 3. Stable — only after maintainer accepts an exact RC

1. Record the approved RC tag, e.g. `v0.2.5-rc.1`. Run `python3 scripts/version.py promote --stable-confirmed` from that RC version.
2. Write the stable changelog section, including `Hardware status:` describing what was actually tested and what remains unverified. Only version fields and documentation may change from the RC commit. Commit the reviewed files.
3. Run `bash scripts/release.sh stable v0.2.5-rc.1`. The workflow requires that exact **published prerelease** and compares build inputs against its tag, rejecting changed runtime code, tests, build scripts, workflow or dependencies. It rebuilds and tests the final version (the embedded version must match).

Do not treat mock/QEMU results or Android cross-compilation as hardware acceptance. The first Android RC requires feedback from a Station 1 tester before we consider stable promotion. If code changes after RC, return to dev, publish a new RC and obtain new approval. No stable publication without explicit acceptance. The historical 0.2.4 architecture-only exception predates this policy.

Promotion resolves the exact tag in `refs/tags/`, checks the RC version in all three metadata files and compares its commit across the build and publish jobs. Both jobs check that the RC is still a published prerelease.

## CI and efficient troubleshooting

- The workflow is the only publisher. All release validation runs there; do not build the same release locally first, duplicate push/dispatch builds, run `gh run watch` or poll logs periodically.
- Return the run URL immediately after dispatch. GitHub provides run outcome and release status; maintainers can enable Actions notifications in GitHub settings. If it succeeds, no assistant follow-up is necessary.
- If a run fails, ask the assistant to investigate with its URL/ID. Use one status check (`gh run view RUN_ID --json status,conclusion,jobs`) and then only failed-step logs (`gh run view RUN_ID --log-failed`). Fix and repeat the approved stage; never rewrite a published tag/reuse a released version. If the run failed after tag creation, verify the existing tag/artifact before recovery.
- Ordinary public pull requests changing build inputs run verification only; documentation-only PRs do not run the expensive build. `verify` can be manually dispatched without publishing when changing CI itself.
- New commits to the same pull request cancel its superseded checks. The Actions summary reports each verification stage, including failed and skipped checks. A successful build alone does not confirm publication.

## Invariants

- Active implementation: Rust/API 2. Preserve ID `openclaw-async`, pairing, settings, per-agent sessions and task journal. Do not modify the speaker firmware or replace Live mode.
- `Cargo.toml`, `Cargo.lock`, `plugin.json`, binary version and changelog must match. Exact release ZIP names are `jarvis-plugin-arm64.zip`, `jarvis-plugin-armv7.zip` and `jarvis-plugin-android-arm64.zip`, plus shared `SHA256SUMS`.
- Retain TLS checks, redacted logs, agent allowlist and no automatic replay of unknown-outcome jobs. `dialog.active` is optional and used only when a pending notice is eligible. Playback ACK is not guaranteed.
- Never commit `AGENTS.md`, `.local/`, `dist/`, `target/`, generated drafts, credentials, private logs, or `docs/LOCAL_SETUP.md`. Never run actual user commands in automated tests.
- YaJarvis ignores SemVer suffixes when comparing versions, so install the final stable ZIP over the same base RC manually; never uninstall to change channels.
