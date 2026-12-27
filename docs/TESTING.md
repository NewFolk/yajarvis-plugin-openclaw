# Verification and hardware acceptance

## Release 0.2.4 (2026-12-27)

Architecture-only extension: identical plugin runtime source to 0.2.3. CI must successfully build and verify ARM64 and ARMv7 hard-float packages, run native Rust and Python tests, and exercise each packaged binary with the framed RPC mock under QEMU before publication. The owner explicitly approved a stable release without a new hardware test; neither 0.2.4 binary has been installed on a real speaker during this release, and ARMv7 has no prior physical acceptance. Local Mac validation: 22 Rust tests, 9 Python tests, ARM64 build and ZIP verification passed. Emulation is not a hardware test.

## Accepted candidate 0.2.3-dev.1 → stable 0.2.3

| Check | Result |
|---|---|
| 21 Rust unit and WebSocket mock tests | Passed on macOS, locked/offline |
| 1 native framed RPC subprocess integration test | Passed; simulated host reports active then idle without `dialog.ended`, exactly one speech request after grace |
| 6 Python release-tool tests | Passed |
| Linux AArch64 musl cross-build | Passed: Rust 1.94.0, Zig 0.15.2, cargo-zigbuild 0.25.1 |
| ZIP contents / ELF architecture and static linkage / embedded version / SHA256 | Passed |
| GitHub Actions | [Passed on GitHub](https://github.com/NewFolk/yajarvis-plugin-openclaw/actions/runs/52022006749): tests, ARM64 build, package verification and prerelease publication; downloaded ZIP independently verified |
| Actual Station Midi, YaJarvis 0.11.7 | **Accepted by owner, 2026-12-27** (dev.1) |
| Stable 0.2.3 final local rebuild | Passed: 22 Rust tests, 6 Python tests, Linux ARM64 musl build and ZIP verification |
| Stable 0.2.3 installed on hardware | Not yet verified separately; version-only promotion |

The Rust compiler reports the pre-existing rustls ring provider deprecation warning about lack of post-quantum algorithms. Certificate/hostname checks remain enabled. No real OpenClaw task was submitted by these tests.

## Hardware acceptance evidence (2026-12-27)

Owner confirmed successful operation of the candidate. Redacted event sequence on Station Midi / YaJarvis 0.11.7 / OpenClaw Gateway 2026.11.12, protocol 4:

| Observation | Result |
|---|---|
| In-place installation and connection | Version 0.2.3-dev.1; WSS upgrade 101; saved device token authorized; scopes accepted |
| Agent discovery | `agents.list` succeeded |
| Task submission | Single attempt; Gateway ACK after 194 ms |
| Task completion | Terminal result after 11.3 s from submission; voice dialog still active |
| Dialog closure | 66.3 s after terminal result |
| Deferred notification | Speech request after 2.013 s grace; core accepted after 2 ms |

The owner reported successful operation and explicitly approved stable promotion. Core acceptance is not a playback acknowledgment. The missed-end recovery path is covered by the native RPC mock test, not independently demonstrated by this log. Other checklist scenarios below are recommendations, not individually certified hardware results. Stable promotion changes only package version metadata and documentation.

## Previous version 0.2.2

On 2026-12-26 the user confirmed real Gateway 2026.11.12 protocol 4 connectivity, pairing, list of agents, submission and completion of a long task, and a subsequent audible deferred notification on Station Midi (YaJarvis 0.11.5). Two prior native speech timeouts were observed; their cause remains unresolved. This is basic hardware acceptance, not proof of guaranteed playback. A new dev binary must be tested separately.

## Acceptance on the station (read-only tasks)

Install the candidate ZIP over `openclaw-async`, verify the displayed version and that token, device pairing and settings survived. Do not remove the plugin or reset pairing just to update. Record the date, exact YaJarvis, OpenClaw and plugin versions; do not include private payloads or credentials.

- [ ] Connection and agent check succeeds without new pairing; existing routes and settings intact.
- [ ] Built-in GPT-Live handles ordinary dialogue without calling OpenClaw.
- [ ] Read-only task returns immediate or deferred result correctly; explicit agent and default agent both work.
- [ ] With inline wait set to 0, request a harmless longer task (e.g. ask for a read-only system status/report). Continue another conversation. A pending notification must not interrupt that conversation; after closure it should speak if core/voice provider is available. Look for `dialog/probe` when busy state is detected or recovered.
- [ ] Repeat with `ready` and `summary` intentionally, verify `off` does not announce. Check that `openclaw_result` obtains the same existing task (no duplicate submission). Test short inline result: no later duplicate notification.
- [ ] Verify ordinary Alice/Jarvis operation after the task. Test DND/interruption behavior rather than claiming delivery is guaranteed.
- [ ] Reinstall candidate/final without uninstall; pairing and saved jobs survive. If speech fails, get status and logs; do not repeat original action.

If any item fails, leave release as development, record logs without secrets and increment candidate number after fixes. The maintainer must approve a specific published RC before stable promotion; the final package is rebuilt from the same accepted build inputs. Record actual hardware evidence and limitations without claiming mock or QEMU tests are hardware acceptance. The 0.2.4 exception occurred before this three-phase policy.
