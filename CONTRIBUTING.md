# Development and release policy

## Source of truth

- Only the Rust/API 2 implementation is supported. Manifest, Cargo files, and `src/` live at the repository root. Keep the installed ID `openclaw-async` and the existing data format compatible to preserve pairing and sessions.
- `Cargo.toml`, `Cargo.lock` and `plugin.json` must have the same version. `python3 scripts/version.py check` also requires a matching non-empty `CHANGELOG.md` section. The packager verifies the version marker in the binary.
- Pin dependency revisions and commit `Cargo.lock`. Do not change SDK or Gateway protocol assumptions without checking primary sources and adding tests. Do not invent host RPC methods.
- Never commit `AGENTS.md`, `.local/`, `dist/`, `target/`, credential files, private task journals, or local settings/logs. Generic project policy belongs in this tracked file.

## Development cycle

1. Begin a new change on a branch with the next **development version** (`python3 scripts/version.py next-dev`, which increments the patch from stable or the dev counter from an active candidate; `set` is available for explicit minor/major or beta/rc changes). The script updates only the root package version in all three files, not dependency versions. Add the matching `## 0.2.3-dev.1 — ...` section to `CHANGELOG.md`.
2. Iterate with increasing `-dev.N`, `-beta.N` or `-rc.N` as needed. Do not overwrite published tags or reuse a published version for different code. Run Rust tests, Python release-tool tests, and build both versioned ARM64 and ARMv7 ZIPs. CI automatically creates test artifacts; it does not publish on push/PR.
3. Install the tested ZIP over the existing plugin without uninstalling. Follow [hardware acceptance](docs/TESTING.md). Test read-only tasks; do not replay actions with unknown outcomes. Record the actual versions, scenarios, results, and remaining failures. Do not claim hardware acceptance based on a mock test.
4. Only after explicit user/maintainer confirmation, promote the tested code with `python3 scripts/version.py promote --hardware-confirmed`. Add a new `## 0.2.3 — ...` changelog entry, documenting the confirmed station tests and limitations. Changes beyond version/notes require another candidate and acceptance. Rebuild and verify the final ZIP; since core comparison ignores suffixes, manually install the final stable build over the dev version.
5. Merge/push to the default branch. Use **Actions → Test, build and release → Run workflow** on that branch. Build-only is default. To release, set `publish=true`; for stable set `hardware_confirmed=true` only after confirming acceptance. If the owner explicitly approves bypassing new hardware acceptance for an architecture-only release, use `release_without_hardware=true` instead, describe actual test limitations under `Hardware status:` in release notes, and increment the stable version directly without pretending acceptance. Both packaged targets must pass emulated RPC tests. The workflow tests, verifies the exact artifact, creates annotated tag `v<version>` pointing at the tested commit, then creates a release with notes from `CHANGELOG.md`. Dev/beta/rc are prereleases, never Latest. Stable is Latest. Tags are never rewritten. An existing tag causes publication to stop rather than overwrite it.

If a GitHub release operation fails after the tag was pushed, verify the exact tag commit and tested artifact. Complete the missing release/asset manually or issue a new version; never silently delete/move a tag or replace an asset users may have downloaded. See [publishing](docs/PUBLISHING.md).

## Required checks

```sh
python3 scripts/version.py check
cargo test --locked
python3 -m unittest discover -s tests -p 'test_*.py'
bash scripts/build-arm64.sh arm64
bash scripts/build-arm64.sh armv7
python3 scripts/package.py --verify-release "dist/$(python3 scripts/version.py check)"
```

- `dialog.active` is optional and only checked when an enabled, eligible notification is pending. A true/unknown response must not claim the notification; an idle response still obeys event race checks and grace periods. Actual speech ACK is not guaranteed. Do not open or close Live dialogs implicitly.
- Never re-execute a task on timeout, lost ACK, restart, or failed speech. Preserve its run ID and journal. Do not log credentials or raw gateway payloads.
- Build only reproducible-from-source packages with pinned dependencies; ZIP layout is exactly two files. No device credentials or generated binary in Git.
