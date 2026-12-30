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

In the previous stable plugin, 0.11.5 accepts the manifest permission string but rejects an unknown callback with `Метод «dialog.active» недоступен плагину`. We treat only this exact error as feature absence. On other errors/malformed responses we defer voice delivery; a timeout is not evidence that the conversation ended. On 0.11.6+ `dialog.active` reports a Live session, including opening, not all kinds of audio busy state. Therefore the plugin also tracks events, respects existing grace periods, and checks configuration and event revisions after each RPC. This avoids overwriting a newer conversation event with a stale response. The final transition to `say` is not atomic; the upstream core still has its own busy check. No playback ACK is supplied by the legacy `say` callback.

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
4. For an eligible pending notice, check `dialog.active` at most every two seconds (five-second retry backoff on unknown RPC outcome). No probes during ordinary conversations without pending notices. Active defers; idle after a missed end restores the two-second grace. One terminal notice is claimed durably before a separate `dialog.announce`, `dialog.start` or legacy `say`, without automatic replay.
5. The result remains accessible through `openclaw_result`; fetching it marks the notification as attempted to avoid duplicate readout. A dropped or failed speech response never resubmits the task.

The connected worker consumes WebSocket frames while idle and wakes on enqueue, refresh, reconfiguration or shutdown. Journal commits wake inline waiters and deferred delivery using a Tokio watch channel. Each waiter rechecks the job by ID against its original deadline. Missed intermediate changes are harmless because the journal holds the current state. The existing `agent.wait` RPC remains sequential on a single socket. A new task may still wait for an in-flight RPC. Each authenticated connection refreshes the roster, including recovery after an unsuccessful initial connection.

After 60 seconds without any incoming WebSocket frame, the worker sends a Ping between RPCs and waits up to four seconds for a matching Pong. Normal inbound traffic postpones this check. A timeout triggers reconnection. Only unsent tasks can leave the queue after reconnection, within their original 30-second limit. A break after submission still requires observation by run ID. A successful Pong only confirms transport liveness at that instant.

The notification worker sleeps until a journal or configuration update, a dialogue end, or the next eligible delivery or probe time. It sets no timer for an empty queue. A manual read during a pending `dialog.start` suppresses a subsequent fallback announcement. A change of dialogue during that call also prevents fallback speech.

At 32 journal entries, a new task displaces a read or muted terminal result first, then an eligible pending notice. Active jobs, unacknowledged unknown outcomes, outstanding tickets, deliveries awaiting a dialogue callback and the focused proactive answer (up to 120 seconds) are protected. If all slots are protected, the plugin rejects the new request before submission.

The persisted `notice_suppressed` flag defaults to false for older journals. Disabling separate voice delivery sets it for the current origin and future jobs submitted while disabled. It is independent of `notice_attempted`, so an in-dialog ticket can still complete. Re-enabling notifications does not replay the backlog. A voice continuation also distinguishes a stopped inline call from an unrelated text-panel request. Local notification, routing-default and timing edits leave the authenticated worker and pending jobs intact. Disabling deferred results explicitly retires pending tickets.

## YaJarvis 0.11.9 contracts

The 0.11.9-compatible plugin uses `dialog.complete`, `dialog.announce`, `dialog.start`, `llm.chat` and `panel.page.render`. The existing pinned API-2 SDK forwards arbitrary request parameters and supports generic `HostLink::call`; there is no new dependency. Reference: [release-branch source](https://github.com/newfpv/YaJarvis/tree/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05), [deferred contract](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/docs/DIALOG-COMPLETE.md), [plugin API](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/docs/PLUGIN-AGENT.md).

- Tickets are bounded, one-use and RAM-only, tied to the original tool call. A durable delivery claim precedes the callback. Expiry, dialog end before dispatch, or explicit first-attempt `stale_ticket` allows separate notification; ambiguous or accepted dispatch does not. Manual retrieval cancels a pending ticket or suppresses stale-ticket fallback. A 120 s ticket reserves 26 s for core rendering/RPC; native 45 s reserves 1 s. No new Gateway execution occurs on any delivery path.
- `user_turn_id` plus agent and exact trimmed message digest prevents duplicates within a bounded RAM cache (128 entries), including after a task has completed; no fuzzy matching or dedup across independent turns. No turn ID is provided for `llm.chat` so this protection is not claimed for it.
- `llm.chat` uses only the last user task and the same journal/session machinery. The default agent remains allowlisted, with optional explicit route selection. No core history/tool schemas/system instructions are forwarded, and no recursion via YaJarvis tools. The bounded wait (max 20 s) is below the core's 30 s timeout.
- Notification capabilities are detected through `init.info.dialog_prompt`; old hosts keep `say`. `dialog.start` requires owner grant, starts a new conversation with either a readiness-only question or an opt-in short result excerpt, and pins the announced task briefly in RAM; it is not session resumption. `dialog.announce` waits for playback and respects core quiet restrictions. The WebSocket worker is independent of audio callbacks.
- The settings page uses cached `agents.list` data, with selection limited to the configured allowlist. No network request per panel edit. The agent allowlist remains local policy, not Gateway authorization.

See the [voice-mode guide](YA-JARVIS-0119.md) for precise limitations and hardware test scenarios.

## Known limitations

No separate STT/TTS, proxy server, realtime provider or custom firmware modifications. End-to-end streaming is not claimed. The current manifest requires 0.11.9; use the previous stable release on older cores. The legacy separate announcement cannot insert a delayed result into the original conversation. On 0.11.9 continuation may expire or fail; a new conversation cannot restore the original Live history. Upstream discussion: [#236 dialogue control](https://github.com/newfpv/YaJarvis/issues/236), [#243 deferred notifications](https://github.com/newfpv/YaJarvis/issues/243). Current native tool-result delivery is documented in the 0.11.9 deferred contract above. Proactive first-phrase synthesis can time out; the optional backend does not have a deferred ticket.
