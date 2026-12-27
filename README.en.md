![YaJarvis and OpenClaw — voice assistant and agent working together](docs/assets/banner.png)

# YaJarvis OpenClaw

[Русский](README.md) · [Download](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/latest) · [Changelog](CHANGELOG.md)

Connect [YaJarvis](https://github.com/newfpv/YaJarvis) directly to [OpenClaw Gateway](https://github.com/openclaw/openclaw). Keep natural Live voice conversation while delegating complex tasks to OpenClaw agents — without an extra server or Home Assistant proxy.

## Features

- **Native GPT-Live:** ordinary conversation stays with the voice assistant.
- **Asynchronous jobs:** agents can keep working after the voice dialog ends.
- **Voice notifications:** readiness or result excerpts are announced after active conversations.
- **Multiple agents:** separate sessions, allowlist, and voice-based agent selection.
- **Secure direct connection:** Gateway WebSocket, TLS and pairing; unknown task outcomes are not automatically resubmitted.

> “Jarvis, ask the Codex agent to check the project status.”

## Quick start

1. In YaJarvis, open **Plugins → Catalog → Community** and install **OpenClaw Async**, or [download the ZIP](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/latest) for your architecture.
2. Configure the Gateway URL, token, and allowed agents. Check connectivity and approve pairing if required.
3. Add the [GPT-Live prompt](docs/GPT-LIVE-PROMPT-ASYNC.md) to your assistant profile.

Linux ARM64 and ARMv7 are supported. ARMv7 has build and emulation coverage, but no physical speaker testing yet. See [compatibility](docs/USER-GUIDE.en.md#features-and-limitations) for validated YaJarvis and Gateway versions.

**Important:** update in place; do not uninstall the existing plugin. Deferred speech does not resume the original Live session.

## Documentation

- [Gateway setup, settings and diagnostics](docs/USER-GUIDE.en.md)
- [Architecture and limitations](docs/ARCHITECTURE.md) · [Security](SECURITY.md)
- [Test status](docs/TESTING.md) · [Voice diagnostics](docs/VOICE-DIAGNOSTICS.md)
- [Building](docs/BUILDING.md) · [Development and releases](CONTRIBUTING.md) · [Community catalog](docs/PUBLISHING.md)

Independent community plugin · [MIT License](LICENSE)
