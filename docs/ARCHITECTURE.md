# Architecture and upstream contracts

The historical Lua HTTP MVP is not part of the maintained package. The active implementation is the native Rust API 2 plugin. The SDK is pinned to commit `0579333ac0a88e214e02de75b6ad25a8e2111674` (YaJarvis 0.11.5); `dialog.active` uses the documented generic HostLink callback, so it does not require a new SDK dependency.

## YaJarvis

| Contract | Verified source |
|---|---|
| API 2 RPC, timeout: init 5 s; tool 15 s; event 2 s; panel.action 21 s | [PLUGIN-AGENT 0.11.5](https://github.com/newfpv/YaJarvis/blob/v0.11.5/docs/PLUGIN-AGENT.md), [0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/docs/PLUGIN-AGENT.md) |
| Full-duplex HostLink, standard framing | [SDK process.rs](https://github.com/newfpv/YaJarvis/blob/v0.11.5/jarvis/plugin-sdk/src/process.rs) |
| `say`, `dialog.active` permission and bool result | [RPC bridge v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/bridge.rs#L284-L297) |
| `dialog_active()` is `live.is_some()`; `talking()` also includes other busy and separate speech | [engine v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/engine.rs#L2733-L2759) |
| `say_text` may skip when talking; separate voice session with 18 s limit | [engine v0.11.7](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/engine.rs#L5214-L5245), [separate read-aloud session](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/engine.rs#L5585-L5646) |
| `dialog.active` introduced in 0.11.6 | [Issue #236](https://github.com/newfpv/YaJarvis/issues/236), [release notes](https://github.com/newfpv/YaJarvis/blob/v0.11.6/docs/releases/0.11.6.md) |

0.11.5 accepts the manifest permission string but rejects an unknown callback with `Метод «dialog.active» недоступен плагину`. We treat only this exact error as feature absence. On other errors/malformed responses we defer voice delivery; a timeout is not evidence that the conversation ended. On 0.11.6+ `dialog.active` reports a Live session, including opening, not all kinds of audio busy state. Therefore the plugin also tracks events, respects existing grace periods, and checks configuration and event revisions after each RPC. This avoids overwriting a newer conversation event with a stale response. The final transition to `say` is not atomic; the upstream core still has its own busy check. No playback ACK is supplied.

## OpenClaw Gateway (audited version 2026.11.12)

- [Gateway protocol version](https://github.com/openclaw/openclaw/blob/v2026.11.12/packages/gateway-protocol/src/version.ts): 4.
- [Agent schema](https://github.com/openclaw/openclaw/blob/v2026.11.12/packages/gateway-protocol/src/schema/agent.ts): `message`, `agentId`, `sessionKey`, `deliver`, `idempotencyKey`.
- [Agent preflight](https://github.com/openclaw/openclaw/blob/v2026.11.12/src/gateway/agent-turn/agent-request-preflight.ts): run ID correlates with the idempotency key.
- [Agent wait](https://github.com/openclaw/openclaw/blob/v2026.11.12/src/gateway/agent-turn/agent-wait.ts): pending/timeout observation is nonterminal.
- [Terminal reply](https://github.com/openclaw/openclaw/blob/v2026.11.12/src/agents/agent-run-terminal-reply.types.ts): `visible`, `silent`, `empty`. Do not fabricate missing results from another session.
- [Gateway RPC docs](https://github.com/openclaw/openclaw/blob/v2026.11.12/docs/gateway/protocol/rpc-talk-config-and-agents.md) and [device CLI](https://github.com/openclaw/openclaw/blob/v2026.11.12/docs/cli/devices.md).

## Task lifecycle

1. Validate configured allowlist, connection status and queue limits (maximum four active jobs). Use a unique UUID and persist it before sending. The tool returns the result within its bounded inline window or a job ID/status; never awaits the entire work indefinitely.
2. Before the sole `agent` RPC, persist `uncertain` and discard the RAM-only job text from the journal. If the ACK is lost, observe the same run ID with `agent.wait` rather than resend. On acknowledgment transition to `running`.
3. Persist terminal status and at most 8000 characters of a visible reply. Observe several jobs round-robin on one WebSocket. A local observation deadline is not a server cancellation.
4. For an eligible pending notice, check `dialog.active` at most every two seconds (five-second retry backoff on unknown RPC outcome). No probes during ordinary conversations without pending notices. Active defers; idle after a missed end restores the two-second grace. One terminal notice is claimed durably before invoking `say`, without automatic replay.
5. The result remains accessible through `openclaw_result`; fetching it marks the notification as attempted to avoid duplicate readout. A dropped or failed speech response never resubmits the task.

## Known limitations

No separate STT/TTS, proxy server, realtime provider or custom firmware modifications. End-to-end streaming is not claimed. A delayed result cannot be inserted into YaJarvis's built-in GPT-Live session or automatically reopen a Live dialogue with context via a public tool-plugin API. Upstream discussion: [#236 dialogue control](https://github.com/newfpv/YaJarvis/issues/236), [#243 deferred notifications](https://github.com/newfpv/YaJarvis/issues/243). Those do not implement asynchronous tool-result delivery to a Live conversation.
