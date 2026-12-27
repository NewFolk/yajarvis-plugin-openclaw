# GitHub and YaJarvis community catalog

Public repository: [NewFolk/yajarvis-plugin-openclaw](https://github.com/NewFolk/yajarvis-plugin-openclaw). The experimental [v0.2.3-dev.1 prerelease](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.2.3-dev.1) was built and published by GitHub Actions. The owner accepted the candidate on hardware on 2026-12-27 and approved promoting it to [stable v0.2.3](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.2.3). Local scripts never publish releases.

## Initialize and publish the source

Create a repository named `yajarvis-plugin-openclaw` under the actual GitHub owner. Keep the existing manifest ID `openclaw-async`; YaJarvis 0.11.7 reads the ID from the root `plugin.json` at the release tag. The display author `NewFolk` should be verified before publication; do not invent a URL or claim official affiliation.

If the workspace is not already a Git repository, run from its root:

```sh
git init -b main
git add .github .gitignore Cargo.toml Cargo.lock plugin.json src scripts tests README.md README.en.md CHANGELOG.md CONTRIBUTING.md SECURITY.md LICENSE docs
git status --short
git diff --cached --stat
```

Verify the staged tree contains no `AGENTS.md`, `.local`, `target`, `dist`, `docs/LOCAL_SETUP.md`, tokens, device data or raw diagnostics before committing. Then commit and push to the intended GitHub repository. Set public repository topics `yajarvis-plugin`, `yajarvis-assistant`, `openclaw`, `rust`. Private repositories are suitable for development but not community catalog discovery. Enable branch protection and, if available, immutable releases / tag rules; do not allow force-pushes to release tags.

## Automated workflow

1. Each push and PR runs the Rust unit + WebSocket + native host RPC tests, Python packager/version tests, and ARM64 and ARMv7 cross-builds, plus QEMU integration runs on both packaged binaries. The resulting job artifact is `openclaw-<version>`. It is not a public release.
2. Test the candidate ZIP on the speaker. If you want to share a public experimental build, manually dispatch the workflow with `publish=true` on the default branch. For future candidates the tag is `vX.Y.Z-dev.N`, assets `jarvis-plugin-arm64.zip`, `jarvis-plugin-armv7.zip` and `SHA256SUMS`, release marked **prerelease**, not Latest. It does not become the community stable release.
3. For stable, after hardware acceptance, promote the version, write the matching changelog section, revalidate and push. Dispatch with `publish=true` and `hardware_confirmed=true`. Workflow creates `v<version>` and the normal Latest GitHub Release from the exact tested commit/artifact. No manual tag calculation or notes copy is required. An owner-approved architecture-only exception may use `publish=true`, `hardware_confirmed=false`, `release_without_hardware=true` and a `Hardware status:` statement in release notes. No stable auto-release on push, no overwriting tags.
4. If a release fails after tag creation, verify the existing tag SHA and built artifacts before completing the release manually. Never force-move an existing tag. Tags cannot be re-used by the workflow.

## Catalog verification

YaJarvis 0.11.7 probes GitHub `releases/latest`, architecture-specific release assets (`jarvis-plugin-arm64.zip` or `jarvis-plugin-armv7.zip`) and `plugin.json` at the tagged root. Normal stable Releases—not draft/prerelease—are visible to its catalog. Search topic indexing may take time. After the first stable release, refresh the YaJarvis community catalog and verify the plugin is discovered, version and ID match, and installation succeeds on a test station. Official catalog inclusion requires a separate upstream submission; community discovery does not require modifying the core.

Note: core version comparison drops suffixes after `-` and `+`. An installed candidate `0.2.3-dev.1` and final `0.2.3` compare equal. Install stable manually **over the existing ID**, not by uninstalling; verify the final version in the plugin panel. A rollback to 0.2.2 is also a manual ZIP installation; do not delete the data directory.

References: [catalog implementation v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/catalog.rs), [version comparison and manifest v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/mod.rs), [official plugin release example](https://github.com/newfpv/yajarvis-plugin-homeassistant), [plugin API](https://github.com/newfpv/YaJarvis/blob/v0.11.7/docs/PLUGIN-AGENT.md).
