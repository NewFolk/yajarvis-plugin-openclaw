# Security policy

Report suspected vulnerabilities privately through GitHub's private vulnerability reporting (if enabled by the maintainer). If no private channel is configured, request one without disclosing tokens, exploits or private device details in a public issue. Include the affected plugin/core/Gateway versions and a sanitized reproduction.

## Trust model

This plugin is an authenticated Gateway operator, not a server-side authorization layer. It requests `operator.read` and `operator.write`. Configure OpenClaw's own permissions and tools so that a compromised or mistaken voice request cannot take excessive action. The local agent allowlist controls which IDs this plugin submits, not what a Gateway token can do. Never expose the Gateway or the JavaScript/YaJarvis management panel to the public Internet.

Connections are limited by the plugin code to RFC1918/ULA addresses; WSS verifies the CA and hostname. The optional CA is a public certificate, never a private key. Plain WS requires explicit opt-in and a private IP. Use network isolation and firewall rules; Rust does not inherit Lua's network sandbox.

Gateway credentials are held by YaJarvis settings. The plugin stores a private Ed25519 device key, a device token and a durable task journal in local files (0600). YaJarvis itself can log clipped tool arguments, results and speech. Do not place secrets in requests or publish diagnostics unredacted. If a device is removed or lost, revoke its credentials on the Gateway and rotate any exposed token; uninstalling the plugin is not server-side revocation.

Only task observation is retried after uncertain submission. Replaying a potentially destructive command or speech with uncertain delivery is intentionally avoided. Do not treat a speech ACK as proof of playback.
