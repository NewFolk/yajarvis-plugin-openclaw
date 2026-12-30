![YaJarvis and OpenClaw — voice assistant and agent working together](docs/assets/banner.png)

# YaJarvis OpenClaw

[Русский](README.md) · [Download](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/latest) · [Changelog](CHANGELOG.md)

Delegate tasks to [OpenClaw](https://github.com/openclaw/openclaw) agents directly from a [YaJarvis](https://github.com/newfpv/YaJarvis) speaker. Keep ordinary GPT-Live conversation fast and send complex requests to agents over an authenticated Gateway connection. No additional server, separate STT/TTS, or Home Assistant proxy.

> “Jarvis, ask the Codex agent to check the project status.”

## Features

- Choose an allowed agent by name, with separate conversation history for each agent.
- Run long tasks in the background and return results to the ongoing voice dialogue when it is still available.
- Announce readiness, read the beginning of a result, or start a new conversation.
- Retrieve saved results without submitting the original task again.

## Quick start

1. Update YaJarvis to **0.11.9 or later**. Open **Plugins → Catalog → Community → OpenClaw Async**, or download your architecture's ZIP: ARM64 or ARMv7.
2. Enter the Gateway URL, token, allowed agents, and default agent. Run the connection and agent check; approve pairing in OpenClaw if requested.
3. Add the [ready-to-copy prompt](docs/GPT-LIVE-PROMPT-ASYNC.md#tool-mode-english) to your assistant profile. Say: “Jarvis, ask OpenClaw for the current date and time.”

Start with **Voice announcement**. Proactive dialogue and the text backend are additional experimental features. Update over the existing installation; do not uninstall the plugin.

**Station 1 (Android)** — experimental `jarvis-plugin-android-arm64.zip` in RC releases for the Android core port from [YaJarvis #138](https://github.com/newfpv/YaJarvis/pull/138). Hardware testing is pending.

## Documentation

| Guide | Contents |
|---|---|
| [User guide](docs/USER-GUIDE.en.md) | Installation, Gateway, settings, and example requests |
| [Voice modes](docs/YA-JARVIS-0119.md#english) | Deferred results, announcements, new dialogues, and the text backend |
| [GPT-Live prompt](docs/GPT-LIVE-PROMPT-ASYNC.md#tool-mode-english) | What to add to your assistant profile |
| [Voice diagnostics](docs/VOICE-DIAGNOSTICS.md) | What to check when audio is missing |
| [Compatibility](docs/USER-GUIDE.en.md#2-compatibility) · [Test evidence](docs/TESTING.md) | Tested devices and known limitations |

[Architecture](docs/ARCHITECTURE.md) · [Security](SECURITY.md) · [Development](CONTRIBUTING.md) · [Building](docs/BUILDING.md)

Independent community plugin · [MIT License](LICENSE)
