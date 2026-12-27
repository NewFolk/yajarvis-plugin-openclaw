# YaJarvis OpenClaw

[Русский](README.md) · [Changelog](CHANGELOG.md) · [Development and releases](CONTRIBUTING.md)

Native Rust/API 2 plugin for connecting YaJarvis directly to OpenClaw Gateway. It preserves the built-in speech-to-speech (GPT-Live) mode, runs external agent tasks asynchronously, and announces results using native YaJarvis speech. No extra server, Home Assistant HTTP proxy, separate STT/TTS or firmware modification.

**Stable release:** [0.2.4](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.2.4) — ARM64 and ARMv7. Runtime behavior is unchanged from 0.2.3, accepted on a Station Midi with YaJarvis 0.11.7 using `0.2.3-dev.1` on 2026-12-27. ARMv7 has not been tested on a physical speaker. See [test status](docs/TESTING.md).

## Features and limitations

- `ask_openclaw(message, agent?)`: submit a task once, with a unique run ID. If completed within the configured 0–5 s inline window, return the result to the current Live turn; otherwise return status and task ID.
- `openclaw_result(task_id?, agent?)`: retrieve a previous task's result or status, without resubmitting it.
- Persistent authenticated WebSocket, agent allowlist, separate sessions for each agent/device/label, and `agent.wait` observations. Unacknowledged or timed-out jobs are not replayed.
- Deferred native speech, gated by voice events and, since YaJarvis 0.11.6, optional `dialog.active` checks. On an explicit unsupported-method response, the 0.11.5 event-only mechanism remains available.
- Deferred notifications are separate short speech sessions, not additions to an active GPT-Live context. Playback acknowledgment and automatic Live-session resumption are not available. The next dialogue can retrieve the saved result.

Supported targets are Linux ARM64/aarch64 and ARMv7 hard-float, YaJarvis 0.11.5+ (API 2), with the audited OpenClaw Gateway 2026.11.12, protocol 4. The user validated 0.2.2 on Station Midi with YaJarvis 0.11.5 and 0.2.3-dev.1 on 0.11.7. Version 0.2.3 promotes the accepted behavior unchanged. The new build’s 0.11.5 fallback was verified by automated tests, not on hardware. Other platforms and gateway versions are not claimed tested.

## Installation and setup

1. Install from the YaJarvis community catalog, or download `jarvis-plugin-arm64.zip` / `jarvis-plugin-armv7.zip` for your architecture plus `SHA256SUMS` from a [stable GitHub Release](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/latest) or workflow artifact `openclaw-<version>`. The ZIP contains exactly `plugin.json` and a static Linux executable `plugin`. Verify its checksum.
2. Install through the YaJarvis web panel (Plugins). Update **over** the existing `openclaw-async` plugin; do not uninstall it, as removal in newer YaJarvis versions deletes data such as pairing and task journals. Disable the historical Lua MVP if installed; it exposes the same tool name.
3. Configure private Gateway URL such as `wss://gateway.home:18789`, token, allowed agent IDs and default agent. In the HAOS add-on check actual LAN access mode, bind mode, gateway port and token authentication. Home Assistant Ingress and the OpenAI HTTP API are not required.
4. Use a valid TLS certificate with matching hostname. Optionally paste the public CA PEM. Unencrypted WS requires explicit opt-in and a private IP; it exposes credentials and messages to the network. Do not expose the Gateway to the public Internet.
5. Run the connection and agent check. If `PAIRING_REQUIRED`, run `openclaw devices list` in an authorized Gateway terminal, verify the expected new device and approve its exact request ID with `openclaw devices approve <requestId>`. Recheck connectivity. Device scopes are `operator.read` and `operator.write`, which are broad trusted Gateway privileges; the local allowlist is not server-side authorization.
6. Append the [GPT-Live routing prompt](docs/GPT-LIVE-PROMPT-ASYNC.md) to the assistant profile and test safe read-only agent requests. Ordinary conversation stays with the built-in assistant.

Prereleases are installed manually. YaJarvis ignores SemVer suffixes for version comparison, so install the final stable ZIP over a matching numeric dev version manually; never uninstall to change branches.

## Settings

| Setting | Meaning |
|---|---|
| Default agent / allowed agents | Exact IDs; default must be on the allowlist |
| Session mode / label | Persistent per agent/device/label, or unique stateless sessions |
| Fast response window | 0–5000 ms, default 2500; zero returns local queue ID immediately |
| Observation limit | 1–1440 minutes, default 60; expiry does not cancel server execution |
| Notification | `ready` announces readiness without contents, `summary` reads first 500 characters, `off` retrieves only on request |

Use `ready` for privacy in shared rooms. `summary` is a literal fragment, not a second model call. Unknown job outcomes are never automatically resubmitted. Inspect the Gateway before acknowledging unknown outcomes and unlocking a session.

## Diagnostics and security

The plugin panel has connection diagnostics, agent listing, test speech and task status. Use `/logs` in YaJarvis, select Jarvis and filter `openclaw-async`. The password input is intentionally cleared after save by YaJarvis; a blank input preserves the stored token. The diagnostics report token presence only. Speech ACK is not evidence of audible playback.

The Rust process restricts network destinations to RFC1918/ULA and keeps TLS validation enabled. Rust does not use the Lua network allowlist sandbox; protect the Gateway with firewall and server-level authorization. The plugin does not log tokens or verbatim jobs, but YaJarvis core can log clipped tool arguments/results and speech text. Never publish unredacted logs or private configuration. See [security policy](SECURITY.md), [voice diagnostics](docs/VOICE-DIAGNOSTICS.md), and [acceptance tests](docs/TESTING.md).

## Build and release

Use Rust 1.94.0, Zig 0.15.2, cargo-zigbuild 0.25.1, Python 3.11+ and the `aarch64-unknown-linux-musl` and `armv7-unknown-linux-musleabihf` targets. See [Russian README](README.md#сборка) for macOS setup.

```sh
cargo test --locked
python3 -m unittest discover -s tests -p 'test_*.py'
bash scripts/build-arm64.sh arm64
bash scripts/build-arm64.sh armv7
python3 scripts/package.py --verify-release "dist/$(python3 scripts/version.py check)"
```

Outputs are both architecture ZIPs in `dist/<version>/` with a shared `SHA256SUMS`. The packager verifies static ELF, matching architecture and manifest, version, ZIP layout, limits and checksums. CI additionally runs framed RPC tests against both packaged executables using QEMU. Publication is deliberate, after all checks pass; hardware acceptance is required unless the maintainer explicitly approves and documents an exception.

[Architecture and primary sources](docs/ARCHITECTURE.md) · [Publishing and community catalog](docs/PUBLISHING.md) · [MIT License](LICENSE)
