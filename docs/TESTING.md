# Verification and hardware acceptance

## Release candidate 0.3.1-rc.1 (2026-12-30)

- Contains the runtime fixes and regression tests from dev.1/dev.2, plus Android packaging from [PR #1](https://github.com/NewFolk/yajarvis-plugin-openclaw/pull/1) by @Xandir150. The runtime has not changed since dev.2. The Android package uses the same sources and version as the Linux packages.
- Local preflight: all 19 Python tests passed, including rejection of a Linux loader, non-PIE Android executable, missing dynamic dependencies, unexpected runtime library search paths and mismatched versions. Workflow YAML and shell syntax checked locally. Full Rust tests, Linux packaged RPC/QEMU and Android cross-build are CI gates.
- **Hardware status:** Android is experimental and needs the Android core port from [YaJarvis #138](https://github.com/newfpv/YaJarvis/pull/138) with the 0.11.9 plugin API. The PR author reports a successful earlier NDK r25 build on macOS, with no physical plugin test. For this RC we need Station 1 feedback on installation, connection/pairing, a read-only voice request, an asynchronous result after dialogue end, saved-result retrieval without another submission, and settings/pairing persistence on plugin restart. No Android execution or real-speaker acceptance is claimed here.

## Local candidate 0.3.1-dev.2 (2026-12-30)

- 43 Rust unit and mock tests, 10 framed subprocess tests and 18 Python tests passed on macOS. The ARM64 ZIP passed the ELF, manifest, embedded version, archive integrity and SHA-256 checks. The existing rustls ring provider deprecation warning remains.
- Two regressions failed on the previous implementation. A full journal could evict the focused answer. A delayed permission denial could start fallback speech after manual retrieval. Both now pass, alongside the normal fallback path. The notification timer test covers cooldowns, dialogue grace, probe backoff, disabled speech, outstanding tickets and an empty notification queue.
- A simulated silent WebSocket times out before submitting a queued command. A replacement mock receives one submission even when presented with the same queue snapshot twice. A healthy idle connection responds to a single Ping without an agent request.
- Release checks cover a mismatched RC tag and inconsistent version fields. Isolated Git and GitHub CLI stand-ins check one dispatch of the selected commit and refusal on local dev, dirty tree, changed HEAD, existing tag or failed push. Local validation also checked the historical v0.3.0-rc.1 promotion against v0.3.0, parsed workflow YAML, checked shell syntax and simulated a SHA mismatch and summary rendering.
- **Hardware status:** no physical speaker, live Gateway, GitHub Actions, QEMU or ARMv7 run for this candidate. On a speaker, test one read-only request after an idle period, stop the initial dialogue and retrieve the answer once. Confirm a single Gateway submission and no second announcement after retrieval.

## Local candidate 0.3.1-dev.1 (2026-12-30)

- Baseline 0.3.0 passed 38 Rust tests. Three added regressions reproduced the stopped-dialogue inline claim, historical notices after re-enabling delivery, and multiline backend lookups reaching the submission path. All three passed after the fixes.
- Final local checks passed on macOS with Rust 1.94.0 and the locked dependencies. 39 unit/mock tests, 9 framed subprocess tests and 12 Python release-tool tests passed. The Linux ARM64 ZIP passed manifest, ELF, version and checksum verification. The existing rustls ring provider deprecation warning remains.
- Mock recovery drops the acknowledgement, reloads the durable journal, and gets the result for the same run through a second WebSocket with zero submissions on that connection. Local configuration tests cover outstanding jobs and deferred tickets, disabling notifications across restart and task cancellation on allowlist changes. These tests do not measure real network latency.
- **Hardware status:** no physical speaker, live Gateway, QEMU or ARMv7 validation of this candidate. For a speaker check, use one read-only request with the voice dialogue left open, then another stopped during its inline window. Expect at most one separate notification for the second task. Check that changing delivery mode preserves the connection, and enabling notifications does not read a previous private job. Re-enable the proactive-dialogue grant after ZIP installation if needed.

## Stable 0.3.0 (2026-12-29)

- The owner explicitly approved promotion of the published RC after completing its successful build. Stable contains the same runtime, tests, dependencies and build inputs as the accepted RC, apart from version metadata. The final workflow rebuilds both targets and verifies the exact stable artifacts.
- **Hardware status:** native deferred tool delivery, playback-confirming announcements and readiness-only proactive dialogue with saved-result retrieval were verified on earlier development candidates on 0.11.9. The summary-opening combination and optional text backend await physical acceptance; ARMv7 has emulation, not real-speaker validation. Approval is not evidence that these untested hardware scenarios pass.

## Release candidate 0.3.0-rc.1 (2026-12-29)

- RC contains the dev.5 runtime and tests, with updated version metadata and bilingual user documentation. [GitHub Actions run 52552748474](https://github.com/NewFolk/yajarvis-plugin-openclaw/actions/runs/52552748474) completed successfully; [v0.3.0-rc.1](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.3.0-rc.1) is published as a non-draft prerelease with ARM64 ZIP, ARMv7 ZIP and SHA256SUMS. Native tests, both cross-builds, packaged-binary emulation and package integrity checks are CI gates.
- **Hardware status:** original-dialog deferred delivery, notifications with core completion acknowledgment, and readiness-only proactive dialogue with saved-result retrieval were demonstrated on earlier candidates running official 0.11.9. The dev.5 summary-opening combination, text backend and ARMv7 still require physical testing. No claim that every notification is heard or every invocation is routed correctly by the voice model. See detailed historical reports below.

## Local candidate 0.3.0-dev.5 (2026-12-29)

- Implement summary + new dialogue as an actual excerpt in the opening phrase. Ready-only remains unchanged. Total opening length capped at 180 Unicode characters; append "Continue?" if the result is longer than the excerpt. Full saved-result retrieval is independent of the excerpt.
- All 31 Rust unit/mock-Gateway tests and seven framed subprocess tests passed locally. The real host harness now tests both content modes and verifies the pinned result with blank selectors, explicit IDs and competing jobs without changing the journal's task count; unit tests verify Unicode opening length and readiness privacy. Linux ARM64 ZIP built and verified; no publish or ARMv7 local rebuild.
- Targeted hardware acceptance: choose "Read the beginning of the answer" and "Start a new dialogue"; submit one safe task, close the original dialogue, verify the beginning of the actual result is spoken and continue the new conversation via `openclaw_result`. For a long answer, an affirmative answer to the continuation question must not cause another Gateway submission.

## Local candidate 0.3.0-dev.4 (2026-12-29)

- Controlled experiment: restore only the original dev.2 opening phrase (in addition to version metadata and the matching assertion). Leave the dev.3 selector correction unchanged. Test a new read-only task, stop the original conversation, wait for the announcement and answer affirmatively. Re-enable the core proactive-dialog grant after ZIP installation. The wording is the sole changed runtime variable; a provider-side or core-side cause is still possible.
- The targeted framed subprocess regression passed (exact original opening phrase, pinned saved result, blank selectors, no additional tasks). Static Linux ARM64 development ZIP built and verified. Full tests and ARMv7 build deferred to RC CI; no publication.
- **Owner hardware report (16:08–16:10 local):** dev.4 connected with saved pairing; one task completed and the proactive dialogue was accepted. The owner confirmed normal operation. GPT-Live subsequently called `openclaw_result {"task_id":"","agent":"homeassistant"}`, which returned a saved completed answer with the diagnostic "new task not submitted". No additional `agent` submission was logged between this retrieval and dialogue closure. The initial standalone request was phrased as asking the agent to repeat its last answer and was submitted as a new task; that is separate from the successful proactive-dialogue retrieval. The original phrase worked on this attempt; this does not prove that the wording caused previous 20 s synthesis timeouts. The owner requested actual result preview in summary + start mode, implemented in dev.5.

## Local candidate 0.3.0-dev.3 (2026-12-29)

- All 30 Rust unit/mock-Gateway tests and six framed subprocess tests passed locally on macOS.
- Built and verified the static Linux ARM64 development ZIP (manifest, version, ELF and checksum); ARMv7 was not rebuilt locally. No public release or CI dispatch.
- The new-dialog retrieval regression reproduces the observed `{"task_id":"","agent":"main"}` payload in the actual framed subprocess test. The pinned announced job must be returned even with newer tasks from the same and other agents. Empty, whitespace, null and omitted selectors are tested. Explicit IDs still select the requested job; unknown IDs, inconsistent agents and invalid types fail. The journal must contain exactly the original tasks, all completed, with no new submissions.
- Hardware status: fix pending station retest. Install over dev.2 and repeat the new-dialog scenario with a read-only request; on an affirmative answer verify that the saved result is read and there is no second Gateway submission.
- **Owner hardware report (15:41–15:44 local):** dev.3 installed with the existing paired device token, and Gateway and agent list were confirmed. After the original dialogue was stopped, a read-only task completed, but `dialog.start` was refused; the fallback announcement was not confirmed. A subsequent manual wake triggered another `ask_openclaw` rather than result retrieval. This does not exercise the dev.3 pinned-dialog selector fix. The official 0.11.9 core [installation code](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/jarvis/core/src/plugins/install.rs#L596-L605) explicitly revokes proactive-dialog permission for every file installation, including updates. Re-enable the owner grant after each local ZIP upload, then retest. No new build required.
- **Subsequent report (15:46–15:47 local):** the Gateway completed another task and the core accepted `dialog.start` (plugin activation). However, initial voice synthesis timed out after 20.064 seconds with no audio frames/nonzero PCM. The core [opening implementation](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/jarvis/core/src/engine.rs#L5177-L5196) aborts before listening if its separate first-phrase generation fails. The acceptance of `dialog.start` is not proof of playback or listening. The specific cause within the synthesis/provider path is unknown; saved OpenClaw result is not lost. The pinned-result lookup has not yet been retested on hardware. Check the standalone speech test before another read-only new-dialog acceptance test.
- **Repeated report (15:50–15:51 local):** the standalone `dialog.announce` test was audible, but a fresh read-only task followed by closing the source conversation again produced an accepted `dialog.start` and a 20.062 s first-phrase synthesis timeout with 400 silent frames and zero PCM peak. Source comparison: `dialog.start` uses `render_phrase` / `voice_preview::capture_phrase` (one `say` invocation, 20 s), whereas `dialog.announce` uses `say_ready_text` / `play_said_capture` (reply cache, 30 s limit and one silent-synthesis retry after 6 s for providers that permit it). The fixed speech-test phrase may have been cached; successful playback is not proof that fresh synthesis works. This is a reproducible failure before tool invocation; the missing silent-synthesis retry is a candidate explanation, not a confirmed root cause. Official `dialog.announce` + `dialog.listen` is a possible separate workaround, but unlike `dialog.start` it does not inject the opening question into the new model context; a bare affirmative reply may therefore be ambiguous. No workaround or new build introduced yet; preserve the stable announcement mode.
- **Third report (16:02–16:03 local):** the same failure reproduced with "Read the beginning of the answer" plus "Start a new dialogue": Gateway accepted and completed the task, core accepted the plugin activation, then first-phrase synthesis timed out at 20.059 s with 400 silent frames. A manually activated conversation had requested the prior result through `ask_openclaw` instead of `openclaw_result`; this is separate from the pinned-dialog retrieval fix, which is not reached until first-phrase playback succeeds. The wording of `dialog.start` had changed in dev.3, so dev.4 restores it for a controlled retest before attributing the failure exclusively to the core.

## Local candidate 0.3.0-dev.2 (2026-12-29)

- UI-only refinement: official 0.11.9 panel contracts for live select options, native sections, conditional fields and multistep actions. Previous dynamic picker removed; saved `default_agent` and other runtime setting keys unchanged.
- Targeted smoke tests passed: actual framed RPC for valid selection, the owner’s invalid default / single allowed agent case, removing an agent from a multi-agent list, invalid allowlist, backend result retrieval and maintenance menu confirmation; manifest shape and four config tests.
- New UI requires the official 0.11.9. Older stable plugin is still available. No publication.
- **Owner hardware report (2026-12-29, approx. 15:04–15:10 local):** the installed `0.3.0-dev.2` on official YaJarvis 0.11.9 connected with its saved device token, protocol 4 and authorized scopes; `agents.list` succeeded at startup and after settings save. The owner reported no conversation problems. Model of station not explicitly stated in this report.
- Three real read-only tasks to the permitted Home Assistant agent returned through `dialog.complete` in a single active native GPT-Live (OpenAI) conversation. Each was submitted once, followed by `stage=native`, `stage=queued`, `stage=native_ready` and the matching `openai: инструмент ask_openclaw` result. The subsequent `openclaw_result` retrieved the second result from the journal, with no new agent submission. The owner ended the conversation with the `стоп` command; `dialog.ended` arrived. No plugin errors, unknown outcomes or duplicate tasks observed in the supplied interval.

| Task | Gateway acknowledgment | Core ticket age at native_ready |
|---|---:|---:|
| Earlier-task status | 139 ms | 42.155 s |
| Read-only light state | 1,147 ms | 10.815 s |
| Read-only heating state | 138 ms | 13.761 s |

- **Later owner hardware report (15:23–15:35 local):** `dialog.start` successfully opened a new conversation and asked whether to read the result. Three affirmative responses caused GPT-Live to call `openclaw_result` with an empty task ID and the correct agent. The lookup returned no matching task, and the model reissued the original read-only requests to Gateway. OpenClaw history confirms duplicate execution. Root cause: an empty optional selector was erroneously treated as an explicit task ID. Fixed in dev.3.
- `dialog.announce` passed the manual notification test (`notify/test` confirmed completion) and a real long-task test after the original conversation had been stopped (`agent.wait` terminal, followed by `notify/announce` confirmed completion).
- In a separate race, the core accepted `dialog.complete` immediately before the user stopped the session; it logged `session_closed` rather than `native_ready`. The plugin does not automatically retry an accepted delivery with uncertain playback. Result remains in the journal.
- **Scope of acceptance:** native deferred delivery, conversation continuity, new-dialog opening and playback-confirming announcement are demonstrated on hardware. Core ACK alone does not confirm actual playback. Correct result retrieval in a new dialogue is pending retest in dev.3. The optional `llm.chat` backend and ARMv7 remain untested on hardware.

## Local candidate 0.3.0-dev.1 (2026-12-29)

- YaJarvis 0.11.9 release-branch source verified at `8b73efa8e00d880c8a5ad6a40cc7f314187fcc05`. No changes to the SDK pin or core.
- Native macOS: 28 Rust unit/mock-WebSocket tests, five actual framed subprocess host tests, and 12 Python release-tool tests passed. After the final dialogue-focus scope guard, the targeted new-dialog subprocess test passed again.
- Mock coverage includes a one-shot deferred ticket and actual Gateway mock run, UTF-8 limits, expired/closed tickets, definitive stale-ticket fallback versus ambiguous outcomes, manual retrieval suppression, turn deduplication, separate notifications, proactive dialogue permission refusal and result focus, backend read-only retrieval, dynamic allowlisted agent choice and legacy `say`.
- Locally built static Linux ARM64 ZIP and verified manifest, ELF, version and SHA256. ARMv7 local build deliberately skipped for this dev iteration; dual target validation remains part of RC CI.
- Hardware status: not yet tested on any station with official 0.11.9 (not released at the time of this build). No real OpenClaw task was submitted. No GitHub publication or workflow dispatch. Follow [new API test guide](YA-JARVIS-0119.md).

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
