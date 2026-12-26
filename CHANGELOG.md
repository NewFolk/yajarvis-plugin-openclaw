# Changelog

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
