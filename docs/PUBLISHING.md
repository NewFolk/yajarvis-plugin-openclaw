# GitHub and YaJarvis community catalog

Public repository: [NewFolk/yajarvis-plugin-openclaw](https://github.com/NewFolk/yajarvis-plugin-openclaw). The release process is in [CONTRIBUTING.md](../CONTRIBUTING.md): local dev → published RC → approved stable. GitHub Actions creates tags and packages; no local script publishes binaries directly.

## Community discovery

The YaJarvis 0.11.7 catalog searches GitHub public repositories with topic `yajarvis-plugin` (category topic `yajarvis-assistant`). It checks `releases/latest`, architecture-specific assets, and the manifest at the tag. A separate submission is not required for **community** discovery. Official catalog inclusion is a different process.

Required:

- Public, non-archived repository with `yajarvis-plugin` topic.
- Normal stable GitHub Release, not draft or prerelease, with a tagged root `plugin.json`.
- Exact installable asset for the device: `jarvis-plugin-arm64.zip`, `jarvis-plugin-armv7.zip` or `jarvis-plugin-android-arm64.zip` (with `SHA256SUMS`). Same plugin ID `openclaw-async` in every manifest. Android requires the experimental core port; RC installation is manual.

RCs do not replace the stable Latest release. GitHub search indexing and YaJarvis catalog caching can delay visibility; refresh **Plugins → Catalog → Community** and find **OpenClaw Async**. If it is installed from a local ZIP, source tracking may not match the repository; do not uninstall or reset pairing just to obtain updates.

## Release automation

After the owner approves, prepare the matching version and notes, commit only reviewed public files, and use `bash scripts/release.sh rc` or `bash scripts/release.sh stable vX.Y.Z-rc.N`. Each command triggers a single background workflow; CI handles tests and the release automatically. No waiting, local build, log polling, or manual tag creation. The run URL is the status link. If a failure occurs, check the failed steps; if a tag already exists, never move it or replace assets.

Manual UI equivalent: open **Actions → Test, build and release → Run workflow** on `main`. Choose `rc` or `stable`, enter the exact committed `expected_version` and preferably the reviewed `expected_commit`, and for stable enter the exact accepted `approved_rc` tag. Use `verify` for a test-only run when altering CI. The `verify` phase never releases a version.

YaJarvis ignores the suffix (`-dev.N`, `-rc.N`) in version comparison: install the stable ZIP manually over an RC with the same numeric version. Keep ID and data directory intact. No firmware changes are needed.

References: [catalog implementation v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/catalog.rs), [manifest and version comparison](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/mod.rs), [plugin API](https://github.com/newfpv/YaJarvis/blob/v0.11.7/docs/PLUGIN-AGENT.md).
