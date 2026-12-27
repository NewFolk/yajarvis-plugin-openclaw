# Deferred speech diagnostics

0.2.2 completed a real task and audibly announced the result on Station Midi running YaJarvis 0.11.5. Earlier native `host.say` calls reached the core but timed out after 18 seconds without audible output. The built-in web announcement and plugin speech test later both worked. The intermittent root cause was not established; neither a different prompt nor a longer timeout is a proven fix.

## Current development build

`0.2.3` (hardware-tested as `0.2.3-dev.1`) checks `host.call("dialog.active", {}, 2s)` before attempting an eligible notice. Only events and due notices activate this check. On old cores the exact unsupported-method response enables event-only mode. On active/unknown results the notification remains pending; if a missed `dialog.ended` is detected by idle status, the normal grace is restored. The core itself still protects against interrupting speech, and its acknowledgment does not prove playback.

### Diagnose without sending new agent tasks

- From the plugin panel run **Проверить звуковое уведомление**. It submits a fixed sentence through the official native `say` API, without contacting OpenClaw.
- Use **Статус задач** / **Диагностика подключения (без секретов)** to see pending notice count, voice gate and dialog API mode.
- In YaJarvis `/logs` filter `openclaw-async` and `озвучка`. Look for `agent.wait`, `dialog/probe`, `notify`, `notify/error`. `Ядро приняло запрос озвучки` means the request reached the core, not that it was heard.
- If a notice was not heard, retrieve the existing result via `openclaw_result`. Never resubmit the original task just to test speech.

Source references: [v0.11.7 native speech and separate session](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/engine.rs#L5214-L5245), [callback response](https://github.com/newfpv/YaJarvis/blob/v0.11.7/jarvis/core/src/plugins/bridge.rs#L284-L291). Historical A/B test proved only that native announcement and native plugin speech can work; it did not establish the cause of earlier timeouts. Core/API changes are needed for reliable playback acknowledgment and initiating or restoring a conversational session.
