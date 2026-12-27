# Changelog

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
