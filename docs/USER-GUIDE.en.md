# User guide

[← Home](../README.en.md) · [Русский](USER-GUIDE.ru.md)

## 1. How it works

```text
Microphones ↔ YaJarvis ↔ GPT-Live
                          ↕ ask_openclaw / openclaw_result
                     OpenClaw Async
                          ↕ WebSocket (WSS)
                     OpenClaw Gateway ↔ Agents
```

Ordinary conversation stays with the voice assistant. When an external agent is needed, `ask_openclaw` submits the task. Long tasks continue even after the voice conversation ends. `openclaw_result` retrieves the saved answer without resubmitting the work.

## 2. Compatibility

| Component | Requirements |
|---|---|
| YaJarvis | **0.11.9+** for this release. For older cores, use [0.2.4](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/tag/v0.2.4). |
| Speaker | YaJarvis-compatible Linux ARM64/aarch64 or ARMv7 hard-float. ARM64 has physical-speaker acceptance; ARMv7 is a build/emulation target, not physically tested. The experimental Android ARM64 (API 23) target is intended for Station 1 with the compatible Android core port from [YaJarvis #138](https://github.com/newfpv/YaJarvis/pull/138). |
| Gateway | Verified with OpenClaw 2026.11.12, WebSocket protocol 4. Other versions are not claimed tested. |
| Voice | GPT-Live with tool calling. GPT-Live subscription can also use the optional experimental text backend. |

## 3. Installation

**Recommended:** in the YaJarvis web panel open **Plugins → Catalog → Community**, find **OpenClaw Async**, and install. The catalog chooses the package for your speaker architecture.

For a manual installation, download one ZIP from [GitHub Releases](https://github.com/NewFolk/yajarvis-plugin-openclaw/releases/latest):

| Architecture | File |
|---|---|
| Linux ARM64 / aarch64 | `jarvis-plugin-arm64.zip` |
| Linux ARMv7 hard-float | `jarvis-plugin-armv7.zip` |
| Android ARM64 (Station 1, experimental) | `jarvis-plugin-android-arm64.zip` |

On Android, use a core with the YaJarvis 0.11.9 plugin API and `android-arm64` support. Download the Android RC ZIP manually from its prerelease page. The Linux ARM64 ZIP is incompatible with Android.

Verify the SHA256 in `SHA256SUMS`, then upload the installable ZIP through the plugin panel. GitHub's Source code archive is not an installable package.

> **Updating:** install over OpenClaw Async, without uninstalling. Removing the plugin can erase pairing and saved tasks. After each file ZIP update, re-enable the core's separate permission to start voice conversations if you use that feature. The core deliberately resets this consent. You must also manually install the final stable ZIP over a matching numeric RC version. Disable a historical Lua MVP if present, because it registers the same tool name.

## 4. Connect Gateway

OpenClaw may run as a standalone Gateway or as an HAOS add-on. The plugin needs direct WebSocket access on a private network; Home Assistant Ingress and the HTTP Chat Completions endpoint are not needed.

**On the OpenClaw side:**

1. Configure token authentication and a LAN-accessible secure endpoint. For HAOS check `access_mode`, `gateway_bind_mode`, `gateway_port`, and `gateway_auth_mode`. LAN HTTPS can be terminated by the add-on's built-in proxy; use the actual exposed LAN address and port, not merely the Gateway bind address.
2. Use a URL such as `wss://gateway.home:18789`, with no path. The hostname/IP must match the TLS certificate. For a private CA, obtain the public PEM CA certificate.
3. Keep the Gateway off the public Internet. TLS verification remains enabled. Plain `ws://` is possible only with explicit opt-in and a literal private IP; it exposes messages and credentials to the local network.

**On YaJarvis:** open the OpenClaw Async settings panel.

| Setting | Example | What to enter |
|---|---|---|
| Gateway URL | `wss://gateway.home:18789` | Actual private LAN endpoint. |
| Gateway token | — | OpenClaw token, not a GPT-Live key or HA token. |
| Allowed agents | `homeassistant, codex, main` | Exact existing agent IDs. You may allow just one agent. |
| Default agent | `homeassistant` | Pick an allowed agent for requests with no explicit agent. |

If needed, expand advanced connection settings and enter the **public CA certificate (PEM)**. Never enter a private key.

Save, then run the connection and agent check. The password field being empty after save is intentional: YaJarvis hides the stored token, and the diagnostic reports whether it is present. If you see `PAIRING_REQUIRED`, open your authorized OpenClaw terminal:

```sh
openclaw devices list
openclaw devices approve <requestId>
```

Approve only the expected new YaJarvis OpenClaw device, replacing the placeholder with its exact request ID. Run the connection check again; the Gateway version and agent list should appear. Discovery does not automatically add agents to your allowlist.

> The device requests broad `operator.read` and `operator.write` scopes. The local allowlist is not a server authorization boundary. See [security](../SECURITY.md).

## 5. Configure the assistant and try a request

Keep ordinary GPT-Live in the assistant profile. Append the [English tool-mode prompt](GPT-LIVE-PROMPT-ASYNC.md#tool-mode-english) to the assistant's personality/system instructions. You do not need to select OpenClaw as a text backend to use the tools.

| Goal | Example voice request |
|---|---|
| Ordinary conversation | “Jarvis, why is the sky blue?” |
| Default agent | “Jarvis, ask OpenClaw for the current date.” |
| Specific agent | “Jarvis, ask Codex to check the project status without changing anything.” |
| Home automation | “Jarvis, ask homeassistant whether the living-room lights are on.” |
| Retrieve a previous result | “Jarvis, read the saved OpenClaw result from homeassistant; don't start a new task.” |
| Follow up | “Which room was that in?” |

When repeating a previous result, explicitly request the saved result, not a new task. Voice-model routing is probabilistic; check that it calls `openclaw_result`, not `ask_openclaw`, for retrieval.

## 6. Notifications and dialogue continuity

Returning results to the current conversation is enabled by default. Fast tasks return directly; slower results can be delivered into the original conversation while a valid native continuation ticket exists. Otherwise the result remains in the journal and the configured separate notification is attempted when appropriate (not after uncertain accepted delivery).

Two settings work together:

| What to report | How to report | Behavior |
|---|---|---|
| Announce readiness | Voice announcement | “The agent's answer is ready”; no microphone listening. **Default.** |
| Read the beginning | Voice announcement | Reads up to 500 characters of the answer. |
| Announce readiness | Start a new dialogue | Asks whether you want the result; answer without another wake word. |
| Read the beginning | Start a new dialogue | Reads an actual short excerpt; if longer, asks “Continue?”. Then opens a new conversation. |
| No notification | — | No separate notice; direct in-dialog results and explicit retrieval remain available. |

**Stopping during the fast-answer window.** When the core supplied a voice continuation and reports that the dialogue ended before the answer arrived, the result remains eligible for a separate notification. Results already handed to the core are never automatically repeated.

**Turning notifications off** clears pending separate notices for the current Gateway. Jobs submitted while off also stay silent after re-enabling notifications. Saved results are still available on request. Playback already underway is not interrupted.

Changing the delivery mode, quiet hours or wait windows keeps the Gateway connection open. New time limits apply to future calls. Wait for active jobs to finish before changing the server, credentials, CA certificate, agent allowlist or session settings.

The compatibility speech mode uses legacy `say` without playback confirmation. Proactive dialogue is experimental and needs the core's separate permission to start a voice conversation. It starts a **new** conversation rather than reopening the original one. First-phrase synthesis may time out; retrieve the saved result instead of repeating the task. In shared spaces use readiness-only notifications if the result may contain private information.

Read [voice modes, time limits and the optional text backend](YA-JARVIS-0119.md#english) for more detail.

## 7. Advanced settings

Defaults are usually sufficient.

| Setting | Default | Purpose |
|---|---|---|
| Session memory / branch | Persistent, `voice` | Separate agent/device/branch history. Change the branch or use stateless mode for a fresh history. |
| Return to current conversation | On | Uses `dialog.complete` when the core provides a continuation ticket. |
| Fast response window | 2500 ms (0–5000) | Immediate tool wait, **not** the maximum task duration. |
| Observation limit | 60 minutes (1–1440) | How long to observe task completion; expiry does not cancel server execution. |
| Custom quiet hours | Off | Applies to separate announcements. Use the speaker's DND for proactive dialogues. |
| Backend agent | Default agent | Only when OpenClaw Async is selected as the GPT-Live subscription question handler. |
| Backend response window | 15000 ms (0–20000) | Synchronous wait for the text backend, with slower work continuing in the background. |

## 8. Troubleshooting

| Symptom | Check |
|---|---|
| Connection failure | LAN address/port, TLS/CA, private address, firewall. |
| `PAIRING_REQUIRED` | Approve the expected paired device at the Gateway. |
| Agent not allowed | Exact ID in the allowlist and valid default-agent choice. |
| Missing notification | Notification setting, quiet hours/DND, active dialogue and proactive-dialogue permission. |
| No audio after completion | Run the speech test under maintenance actions; retrieve the saved result. |
| Unknown task outcome | Inspect task status and Gateway; never automatically resubmit. |

The plugin panel provides connection and agent verification, task status, and maintenance actions (diagnostics without secrets, speech test, confirmation of unknown outcomes, and pairing reset). In YaJarvis logs select the Jarvis source and filter `openclaw-async`; see [speech diagnostics](VOICE-DIAGNOSTICS.md). Do not publish raw logs, tokens, private keys or configurations: the core may log clipped task messages and results.

[Test evidence](TESTING.md) · [Security policy](../SECURITY.md)
