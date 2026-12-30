# Changelog

## 0.3.1-rc.1 — Release candidate (2026-12-30)

**Requires YaJarvis 0.11.9+ / Требуется YaJarvis 0.11.9+.**

### Improvements / Улучшения

- Experimental Android ARM64 (API 23) package for Station 1, contributed by [@Xandir150](https://github.com/Xandir150) in our first community [PR #1](https://github.com/NewFolk/yajarvis-plugin-openclaw/pull/1). Requires the compatible Android core port ([YaJarvis #138](https://github.com/newfpv/YaJarvis/pull/138)). CI builds and verifies the Android ZIP alongside the two Linux ZIPs from the same commit, with the same plugin ID and version.
- More reliable delayed replies. Protect recently announced answers against journal eviction, suppress fallback speech after manual retrieval or an intervening dialogue, and preserve unresolved jobs.
- Better responsiveness and network recovery. Wake waiters and workers on actual changes, avoid idle notification polling, check a silent WebSocket before submitting a fresh task and refresh agents after reconnection.
- Preserve tasks, pairing and connections across local notification changes. Disable notifications without replaying older private results when re-enabled. Fix multiline result retrieval and improve token redaction.
- Stronger release checks and automated regression tests. Linux packaged RPC tests under QEMU remain part of CI; Android has separate PIE, interpreter, dependency, manifest and checksum validation.

**Hardware status:** RC awaiting physical validation. Earlier ARM64 candidates were tested on the owner's Station Midi. ARMv7 has prior emulation coverage. The Android contribution was checked by its author at build time; this combined Android candidate has not been run on a speaker. Stable promotion awaits feedback from the Android tester.

Спасибо @Xandir150 за первый вклад в проект! Please test the Android ZIP manually on a compatible Station 1 and report the core version and connection, voice result delivery and update/restart behavior in PR #1.

## 0.3.1-dev.2 — Local development (2026-12-30)

- Protect the announced result, outstanding tickets, deliveries in progress and unresolved tasks when the 32-entry journal fills. Prefer removing a read or muted result.
- Suppress fallback speech if the user already fetched the result or another conversation intervened while YaJarvis was deciding whether to start a dialogue.
- Schedule notifications from journal updates and actual deadlines. Eliminate the 300 ms idle queue check. Probe a WebSocket after 60 seconds with no incoming frames. An unanswered Ping closes that connection before any new submission.
- Add regression tests, pin the commit selected by the release script, check the exact RC tag and metadata, and summarize CI checks. Superseded checks for the same pull request can be cancelled.
- **Hardware status:** local ARM64 candidate. No physical speaker or live Gateway validation. First-phrase synthesis and actual playback remain under YaJarvis control.

## 0.3.1-dev.1 — Local development (2026-12-30)

- Preserve the separate notification if a voice dialogue with a continuation closes during the fast-answer window. A text-panel call remains independent. Disabling separate notifications suppresses the backlog and jobs submitted while off, including after restart. Explicit reads and valid in-dialog completions still work.
- Local changes to speech, timers and default routing no longer reconnect the Gateway, discard valid tickets or cancel queued tasks. Connection, session and agent permission changes keep their existing safeguards.
- Wake the WebSocket worker on new work. Wake inline and deferred waiters on journal updates, with the original deadlines. Refresh the agent list on reconnect. Keep one submission per task and observe only the original run ID.
- Treat multiline and agent-prefixed backend result lookups as local reads. Mark shortened deferred replies and mask both device tokens during rotation. Skip redundant credential writes.
- **Hardware status:** private ARM64 development candidate. No physical speaker acceptance for this build. No change to pairing, required permissions, plugin ID or minimum core version. The core's first-phrase synthesis timeout can still occur.

## 0.3.0 — Stable (2026-12-29)

**Требуется YaJarvis 0.11.9 или новее / Requires YaJarvis 0.11.9 or later.**

Большое обновление OpenClaw Async: теперь результат длительной задачи может вернуться прямо в исходный GPT-Live-диалог, а отдельные голосовые уведомления используют новые штатные API YaJarvis. Существующие настройки, pairing, сессии агентов и журнал задач сохраняются.

### What's new / Что нового

- **Native deferred results / Отложенные ответы:** use `dialog.complete` to return the actual agent result directly to the original conversation while a valid continuation ticket exists. Otherwise the task continues independently and its saved result can be retrieved.
- **Voice notifications / Голосовые уведомления:** announce readiness or read an excerpt, with core playback acknowledgment through `dialog.announce`. Experimental `dialog.start` opens a new conversation after a readiness question or a short result excerpt; it does not restore the original conversation.
- **Saved result retrieval / Чтение сохранённого ответа:** blank optional task IDs select the announced or latest matching task; reading results does not submit the original task again.
- **Simpler settings / Упрощённые настройки:** a single allowlisted default-agent selector, grouped advanced controls, connection and agent checks, and maintenance actions.
- **Optional text backend / Текстовый бэкенд:** experimental GPT-Live subscription delegation to an allowed OpenClaw agent with a bounded wait and durable background tasks.
- **Safe task handling / Безопасность:** exact duplicate calls within a host user turn are deduplicated; unknown submission or delivery outcomes are not replayed.

### Upgrade / Обновление

Install over the existing plugin without uninstalling. Older YaJarvis cores can remain on [0.2.4](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.2.4). After a file ZIP update, re-enable the core's proactive-dialogue permission if using `dialog.start`. Install the final ZIP manually over a same-base RC (the core ignores version suffixes). Ordinary catalog users receive the new stable release through the normal update path when their YaJarvis version is compatible.

Start with voice announcements, the default. Proactive dialogue may occasionally time out during its first spoken phrase; the text backend has no deferred tool ticket. These optional features remain experimental. A missed notification is not a reason to run the task again.

- [Руководство пользователя](docs/USER-GUIDE.ru.md) · [English user guide](docs/USER-GUIDE.en.md)
- [Voice modes / Голосовые режимы](docs/YA-JARVIS-0119.md) · [GPT-Live prompt](docs/GPT-LIVE-PROMPT-ASYNC.md) · [Troubleshooting](docs/VOICE-DIAGNOSTICS.md)

**Verification:** promoted explicitly from [0.3.0-rc.1](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.3.0-rc.1), whose [CI run](https://github.com/NewFolk/yajarvis-plugin-openclaw/actions/runs/52552748474) completed successfully, including native tests, ARM64/ARMv7 cross-builds, packaged-binary emulation and integrity checks. Stable release CI rebuilds and verifies the same runtime and test sources with the final embedded version.

**Hardware status:** on YaJarvis 0.11.9, the owner confirmed native deferred results in the original GPT-Live dialogue, voice announcements with core completion acknowledgment, and readiness-only proactive dialogue with saved-result retrieval without a second Gateway submission (dev.2–dev.4). Summary + new-dialog opening is covered by automated tests but not yet retested on a speaker; the optional text backend and ARMv7 have no physical validation. Proactive first-phrase synthesis timeouts have been observed. See [test evidence](docs/TESTING.md).

## 0.3.0-rc.1 — Release candidate (2026-12-29)

**Requires YaJarvis 0.11.9 or later.** This candidate introduces the native deferred-answer workflow, without changing the existing OpenClaw Gateway pairing, task journal or agent sessions. Install over the existing plugin, not by uninstalling it. Older cores can remain on 0.2.4.

### What's new

- **Answers in the original conversation:** use YaJarvis `dialog.complete` when a valid continuation ticket is available. The agent can run in the background without blocking ordinary GPT-Live interactions; a closed or expired conversation does not cancel the Gateway task.
- **Configurable voice notifications:** readiness or actual result excerpt, separate playback-confirming `dialog.announce`, or optional proactive `dialog.start`. Reading the saved answer, including with an empty task ID after an announcement, does not submit a new Gateway task.
- **Simpler settings:** one allowlisted default-agent selector, grouped advanced settings, connection/agent checks and a maintenance menu.
- **Experimental text backend:** optionally delegate substantive questions from a separate GPT-Live subscription profile to OpenClaw with bounded synchronously awaited results and durable background jobs.
- **Safety:** identical requests within the same host user turn are deduplicated; unknown submission or delivery outcomes are not replayed. Installable ARM64 and ARMv7 packages retain the same plugin ID.

### Upgrade and known limitations

- Start with voice announcements, the default. After each file ZIP update, re-enable the core's separate permission to start a voice conversation if using `dialog.start`. Proactive dialogue is experimental: intermittent first-phrase synthesis timeouts were observed on YaJarvis 0.11.9, and summary + new-dialog delivery has not yet been retested on hardware. If an announcement is missed, read the saved answer instead of repeating the task.
- The text backend is experimental and has no `dialog.complete` ticket. Neither mode guarantees that OpenClaw completes within a voice timeout. For details and examples: [Русское руководство](docs/USER-GUIDE.ru.md), [English guide](docs/USER-GUIDE.en.md), [voice modes](docs/YA-JARVIS-0119.md), [GPT-Live prompt](docs/GPT-LIVE-PROMPT-ASYNC.md).
- **Hardware status:** on YaJarvis 0.11.9, the owner confirmed native deferred results in the original GPT-Live dialogue, playback-confirming announcements after task completion, and proactive dialogue with saved-result retrieval without a second Gateway submission (dev.2–dev.4). The latest dev.5 passed 38 Rust unit/mock and framed RPC tests and ARM64 package verification; its summary-mode opening still awaits station testing. The optional text backend and ARMv7 are not physically tested. CI verifies the exact RC build; see [test evidence](docs/TESTING.md).

## 0.3.0-dev.5 — Local development (2026-12-29)

- Respect both notification settings for `dialog.start`: ready-only keeps the original proven question; summary mode starts with a short actual result excerpt, then opens a new dialogue. Long replies get a continuation question. Keep the whole opening at most 180 characters to account for the core's 20 s synthesis limit. No change to separate announcement delivery, agent/session isolation or stored-result retrieval.
- Hardware status: dev.4 new-dialog opening and saved-result lookup confirmed by owner; new summary opening requires a targeted station retest. No publication.

## 0.3.0-dev.4 — Local development (2026-12-29)

- Restore the exact new-dialog opening phrase from dev.2 to isolate a possible phrase-dependent synthesis regression observed with dev.3. Preserve the result-selector fix, tool descriptions, journal and all other runtime behavior.
- Hardware status: owner confirmed the new-dialog retest (16:09 local); core opened the dialogue, and GPT-Live read the saved answer using an empty task ID with no new Gateway submission afterward. Three initial-phrase synthesis failures were observed on dev.3; one successful test of dev.4 does not establish a causal relationship with the changed phrase or exclude future synthesis timeouts. No publication.

## 0.3.0-dev.3 — Local development (2026-12-29)

- Fix result retrieval after `dialog.start`: GPT-Live sent an empty optional `task_id`, which was incorrectly treated as an explicit ID. Empty, whitespace-only, omitted and null selectors now resolve consistently; the announced job takes priority over newer tasks when no explicit ID is supplied and the agent matches. Invalid explicit selectors and the agent allowlist remain enforced.
- Clarify tool descriptions, the opening question and error handling so reading saved results does not trigger a new task. Add regression tests using the observed tool arguments, competing journal entries and unchanged task count.
- Hardware status: announced-result retrieval fix awaits a retest on the station; no publication.

## 0.3.0-dev.2 — Local development (2026-12-29)

- Replace duplicate agent fields with one live allowlisted default-agent selector; preserve existing field key and saved selection. When exactly one agent is allowed and the previous selection is invalid, select it in the draft; with multiple agents, require a choice.
- Keep essential settings visible, collapse connection, sessions, voice timing and optional backend into native panel sections. Localized labels and conditional visibility; no removal of runtime controls.
- Consolidate maintenance actions, add confirmation before pairing reset. Require YaJarvis 0.11.9 for the dynamic settings UI; older stable plugin remains available.
- Hardware status (2026-12-29): owner reported normal conversation on official YaJarvis 0.11.9; three real native deferred tasks delivered to the original GPT-Live dialogue (42.155 s, 10.815 s, 13.761 s). Later tests confirmed new-dialog start and playback-confirmed announcements, but an empty task ID caused three duplicate read-only requests in the new-dialog retrieval scenario (fixed in dev.3). The optional backend awaits testing. Local development only; see [test evidence](docs/TESTING.md).

## 0.3.0-dev.1 — Local development (2026-12-29)

- Experimental YaJarvis 0.11.9 API 2 support: one-shot in-dialog deferred tool results, playback-aware announcements, optional new dialogue after completion (explicit owner consent).
- Optional GPT-Live subscription delegation via `llm.chat`, bounded wait and independent durable tasks; ordinary tool mode remains available.
- Deduplicate identical calls within a host user turn, dynamic agent choices, bounded quiet hours for announcements, legacy callback fallback.
- Hardware status: pending acceptance on the official 0.11.9 core; not a public release.

## 0.2.4 — Stable (2026-12-27)

- Add Linux ARMv7 EABI hard-float support alongside ARM64. GitHub Actions builds and verifies both installable ZIPs, using the same plugin ID, version, settings, and runtime source.
- Validate the architecture-specific manifest, ELF class/machine/static linkage and package version; publish a shared SHA256SUMS file for both packages.
- Run the framed host RPC integration test against both packaged binaries under QEMU user-mode emulation before publication.
- No changes to the agent, session, or notification runtime logic since 0.2.3.
- **Hardware status:** the maintainer explicitly approved an architecture-only stable release without new station acceptance. ARM64 behavior was accepted in the 0.2.3 candidate; ARMv7 has no real-speaker validation. Automated/emulated tests are not hardware acceptance.

## 0.2.3 — Stable (2026-12-27)

### Improvements

- Deferred voice notifications now use YaJarvis `dialog.active` (0.11.6+) in addition to dialog events, recovering missed end events and respecting the post-dialog grace period.
- Older YaJarvis 0.11.5 cores retain event-only gating when the method is explicitly unsupported. No polling during ordinary conversations without pending notifications.
- Long-running jobs continue independently of voice sessions; preserved agent sessions, pairing and task journal, with no automatic resubmission of tasks with unknown outcomes.
- Стабильный выпуск: уведомления о готовности не должны перебивать активный диалог; результат озвучивается после завершения разговора и защитной паузы.

### Hardware acceptance

- Owner confirmed successful testing of `0.2.3-dev.1` on Yandex Station Midi, YaJarvis 0.11.7, OpenClaw Gateway 2026.11.12 (protocol 4), on 2026-12-27. Existing pairing and agent discovery worked; one task completed during the active dialog, and the speech request was dispatched about 2 seconds after dialog closure.
- Stable promotion contains no runtime logic changes from the accepted candidate. See [test status](docs/TESTING.md).
- YaJarvis still does not confirm actual playback or resume the original Live session. Install the stable ZIP manually over the dev version; do not uninstall or reset pairing.

## 0.2.3-dev.1 — Development (2026-12-26)

- Probe `dialog.active` (YaJarvis 0.11.6+) before claiming a pending voice notification. Recover missed dialog-end events, preserve grace periods and avoid claiming while active or on uncertain RPC errors.
- Optional capability: fall back to the existing dialog-event gate on the exact unsupported-method response from 0.11.5.
- Rust/API 2 is the only supported source at repository root; the old Lua MVP and local ZIP history are archived locally, not published.
- Version consistency checks, versioned build artifacts, and a manual release workflow that creates tags and notes after validation.
- Local validation: 22 Rust tests (including native RPC integration), 6 Python release-tool tests, Linux ARM64 musl build and ZIP/checksum verification passed.
- **Development build, not a stable release.** Hardware acceptance on YaJarvis 0.11.7 is pending. Actual playback acknowledgment and Live-session injection are still unavailable.

## 0.1.0 — MVP (2026-12-25)

- Lua API 1 tool `ask_openclaw` for YaJarvis 0.11.5 / GPT-Live.
- Direct authenticated OpenClaw Chat Completions requests with agent allowlist.
- Optional persistent per-installation, per-agent conversation threads; stateless mode.
- Panel configuration, read-only model discovery, latency reporting and HTTPS verification.
- Persistent per-agent uncertain-outcome guard and explicit panel unlock.
- Lua host-contract tests, loopback HTTP integration suite, deterministic ZIP and tag release automation.
- No extra server, STT/TTS, streaming, or automatic task retries.
- Hardware acceptance and real Gateway validation are pending.

## 0.2.0 — OpenClaw Async (25.12.2026)

- Отдельный Rust/API 2 вариант для длительных заданий (Lua 0.1.0 сохранён).
- OpenClaw Gateway v2026.11.12 protocol 4, Ed25519 pairing, agent / agent.wait.
- Durable run ID, запрет повторной отправки после неизвестного исхода, отдельные agent sessions.
- Настраиваемое окно быстрого ответа, отложенная озвучка и инструмент результата.
- WebSocket mock tests, ARM64 packager, отдельный GitHub Actions workflow.
- Статус: кандидат, 11/11 Rust-тестов прошли на macOS, Cargo.lock сохранён.
  Linux ARM64 musl ZIP собран и проверен; аппаратная приёмка ожидается.


## 0.2.1 — Connection diagnostics (25.12.2026)

- Безопасная пошаговая диагностика DNS/TCP/TLS/WebSocket/auth/pairing/agents.list в stderr (логи YaJarvis).
- Действие панели для проверки настроек и наличия токена без раскрытия его значения.
- Значения по умолчанию для пустых необязательных полей; ошибки указывают конкретное поле.
- Уточнены коды ошибок Gateway v2026.11.12, в том числе PAIRING_REQUIRED.
- 14/14 Rust-тестов прошли; ZIP ARM64 собран и проверен. Реальное подключение и аппаратная приёмка ещё не проверены.


## 0.2.2 — Deferred speech (26.12.2026)

- Исправлена бесконечная блокировка уведомлений после вызова инструмента из текстовой панели; голосовые диалоги по-прежнему защищены от перебивания.
- Действие «Проверить звуковое уведомление», диагностика dialog/notify, тайм-ауты и ошибки запроса host.say без текста задачи; ACK не подтверждает воспроизведения.
- В ошибке выбора агента возвращаются допустимые ID, без значения непроверенного аргумента.
- Три дополнительных теста уведомлений: текстовая панель, активный голосовой диалог, off/уже полученный ответ.
- 17/17 Rust-тестов прошли; архив ARM64 проверен. Пользователь подтвердил на станции реальное TLS-соединение, pairing, agents.list, agent и agent.wait в 0.2.1. Первичная аппаратная приёмка озвучки ожидалась на момент сборки.

- **Аппаратная приёмка (26.12.2026):** пользователь подтвердил реальную длительную задачу и слышимый отложенный ответ новой задачи на Station Midi. Два предшествующих таймаута штатной озвучки пока не объяснены; версия и ZIP остаются 0.2.2.
