# Dexcord Threat Model

This document describes the security model of Dexcord as implemented today, and explicitly labels controls that are **not yet implemented**. It is based on the current `dexproxy`, `dexplugin`, `dexnative`, `dexhost`, and `dexcli` code.

## Scope and Assets

Dexcord handles some of the most sensitive data in a Discord session. Assets to protect:

- Discord account tokens and session credentials
- Message content, attachments, and personal data
- The user's Discord installation and local system trust store
- Plugin settings and storage
- Integrity of the host process (when the native layer is used)

Dexcord's stated constraints (see `README.md`) are non-negotiable: no telemetry, no self-botting, no redistribution of Discord binaries/assets, no logging of tokens/passwords/message content, safe mode must always work, and a crashing plugin must not take down the client.

## Trust Boundaries

```
Discord Phoenix  <──TLS──>  Dexcord Proxy (separate process)  <──TLS──>  Discord / Internet
       │
       └── optional in-process dexhost.dll (Wasmtime plugins + native hooks)
```

1. **Proxy process boundary**: The proxy terminates TLS for configured Discord hosts. It is a single-user local process with no authentication on its listening socket.
2. **Plugin boundary**: WASM plugins are untrusted code. They must only reach host functions gated by declared capabilities.
3. **Native layer boundary**: `dexhost.dll` and `dexnative` run in-process with Discord and can access arbitrary memory. `ui` and `native` capabilities represent high/critical risk.
4. **Filesystem boundary**: CA material, plugin files, and configuration live under user profile directories.

## Mitigations Implemented Today

### Proxy and TLS

- **Scoped interception**: By default only `discord.com`, `discord.gg`, `discordapp.com`, and `discord.media` suffixes are MITM-intercepted; other `CONNECT` targets are tunneled unchanged.
- **Trusted upstream validation**: Upstream connections use rustls with the web platform/root store (`UpstreamClient`). Certificate verification is not disabled.
- **TLS termination**: The proxy generates a local CA and per-host leaf certificates signed with ECDSA P-256 for the SNI/hostname, including IP SAN handling.
- **Safe defaults**: `ca_cert_path` and `ca_key_path` default to `None`, so the CA is generated in memory per run unless explicitly configured. In-memory keys are not written to disk.
- **Logging hygiene**: Proxy logs record host/path metadata and error messages, not headers or bodies. At `debug` level, path metadata can still contain channel/guild/user IDs or webhook tokens embedded in path segments; the validation procedure forbids copying raw debug logs or full paths. Plugin log calls are captured by the host and truncated at 8 KiB. The bundled logger logs only gateway direction and byte length; the gateway test fixture logs only direction, opcode/event name, and byte counts.
- **Real Phoenix validation**: On 2026-12-16 with Phoenix `2.0.101652`, TLS interception with a manually trusted CurrentUser Root CA succeeded for Discord hosts, REST and Gateway traffic was intercepted, and no client-side certificate-pinning block was observed. This does not guarantee future Phoenix versions will not pin certificates.
- **Connection limits**: The proxy caps concurrent connections (`MAX_CONNECTIONS = 1000`) and bounds HTTP head/body sizes.
- **No telemetry**: No network calls are made to Dexcord-controlled endpoints.

### Plugin Sandbox

- **WASM Component Model sandbox**: Plugins execute in Wasmtime; WASI is intentionally not linked.
- **Capability-gated imports**: The runtime constructs a per-plugin `Linker` with only the host interfaces implied by the manifest; the manifest/capability mapping is documented in [Capabilities](plugin-api.md#capabilities).
- **Capability gating for native**: Manifests declaring `ui` or `native` are rejected in proxy-only mode (`RuntimeOptions::native_enabled == false`).
- **Fuel metering**: Each store has a 50,000,000-unit fuel budget, reset before each call, so an infinite loop consumes fuel and traps instead of hanging the host.
- **Trap isolation**: Guest traps and errors are converted into `DexError::Plugin`; a failing plugin is logged and skipped while remaining plugins/connections proceed. No panic unwinds into the host from guest execution.
- **No secret logging convention**: Plugin API documentation and WIT comments prohibit logging tokens or message content.
- **Settings schema validation**: `settings_schema` is restricted to the JSON Schema subset documented in [docs/plugin-api.md](plugin-api.md#manifest).
- **Plugin loading**: Manifests are validated (non-empty `name`, required `version`/`description`/`entry` fields, semantic versions, compatibility ranges; `description` is not length-checked). Plugins are installed from local directories only; remote installation is not implemented.

### Native Layer (when present)

- **Process isolation in proxy mode**: Safe mode never loads `dexhost.dll`.
- **Version compatibility check API**: `dexnative::NativeLayer::check_compatibility` scans and compares signatures, intended to support automatic disable on Discord updates.
- **Opt-in native mode**: `RuntimeOptions::native_enabled` defaults to `false`.

## Gaps and Residual Risks (Not Yet Implemented)

The following controls are planned or assumed in documentation but are **not currently enforced** by code:

### Certificate Authority and System Trust

- **No CA trust-store installation**: `dexcli install` and `dexcli uninstall` are placeholders. There is no code that adds the Dexcord CA to the Windows certificate store or removes it.
- **No name constraints**: The generated CA is an unconstrained CA (`IsCa::Ca(BasicConstraints::Unconstrained)`), and leaves are issued for the requested SNI/host without name constraints limiting issuance to Discord domains.
- **Plaintext key storage**: When `ca_cert_path`/`ca_key_path` are configured, the PKCS#8 CA private key is written as DER with `fs::write` and no restrictive ACLs. The `.gitignore` entries `*.key`/`*.pem`/`*.der` reduce accidental commit risk but do not restrict filesystem access. The default config does not persist the key.
- **Hardcoded validity**: CA validity is 2025-01-01 to 2035-01-01; leaf validity is 2025-01-01 to 2028-01-01, independent of the current date.
- **Leaf signing reconstructs CA parameters**: `get_cert_for_host` rebuilds CA parameters from the stored CA key to sign each leaf rather than retaining the exact CA certificate object. The resulting chain was accepted by Windows and Phoenix during the 2026-12-16 real validation on `2.0.101652`; re-verify after certificate-generation changes.
- **No explicit upstream pinning**: The proxy relies on the system trust store for upstream TLS; any local root compromise would affect upstream verification.

### Proxy Listener and Request Handling

- **No client authentication on the local proxy port**: Any local process that can reach the bind address can use the proxy as a CONNECT tunnel or trigger MITM interception. The default bind address is `127.0.0.1`. A restrictive bind/default should be verified before distribution.
- **Direct TLS fallback assumes `discord.com:443`**: Connections that begin with a TLS ClientHello are handled as `discord.com:443`, which may be unexpected for non-Discord local clients.
- **No explicit header redaction layer**: While proxy code currently logs metadata only, there is no type-level guard preventing future log statements from including headers, tokens, or bodies. Plugin-provided gateway/REST payloads necessarily pass through plugin memory as designed by the gateway/rest capabilities.
- **REST header forwarding limits**: Only valid UTF-8 header values are serialized for plugins; non-UTF-8 values are dropped from the plugin view rather than blocking the request.

### Plugin Runtime

- **HTTP/WebSocket transports are not wired**: The `http` and `websocket` WIT imports exist and are capability-gated (see [Capabilities](plugin-api.md#capabilities)), but calls return an error envelope. No SSRF or egress filtering exists because no outbound connection is made.
- **Per-export capability checks are missing**: The proxy interceptor instantiates plugins that declare `gateway` or `rest` and calls every matching export the plugin provides. A `rest`-only plugin that exports `on-gateway-message` still receives gateway frames, and vice versa. Only host-import registration is capability-gated.
- **Runtime settings/storage maps are not persisted**: `settings` and `storage` host functions read/write per-instance in-memory `HashMap<String, String>` snapshots. `dexplugin::settings::PluginSettings` supports on-disk JSON persistence, schema validation, and migration and is wired into `PluginLoader`, but the runtime's per-instance maps are not yet synchronized with that store. There is no encryption or quota enforcement on storage keys/values at runtime.
- **Log content is not filtered**: The host truncates messages at 8 KiB and emits them via `tracing`, but does not detect or redact tokens/message content if a plugin logs them. Plugin code review and user trust remain the primary control.
- **No plugin signature verification**: `PluginLoader` accepts an `allow_unsigned` flag, but the loader does not verify signatures; distribution trust relies on obtaining plugin files from trusted sources.
- **Manifest/schema defaults**: `settings_schema` implementation and schema edges should be fuzzed before treating schema validation as a security boundary.
- **No UI/native WIT interfaces**: `ui` and `native` capabilities are validated but no host functions exist for them; the runtime cannot yet grant native access to plugins.
- **Core-Wasm vs Component gap**: The bundled logger still builds as a core module (see [Plugin API status](plugin-api.md#current-status)); `plugins/dexcord-gateway-test` is the only plugin converted to a Component Model component in CI (`wasm-tools component new` + `validate`). Loading arbitrary `.wasm` still goes through Wasmtime Component compilation, so malformed or core-only modules fail closed at compile time.

### Native Layer and Host DLL

- **Signature scanning and GPUI FFI implemented**: `dexnative` locates signatures by searching .text section for known event/function strings and following RIP-relative references; `GpuiBindings` recovers function pointers; `ElementBuilder` provides safe API for GPUI element construction.
- **Injection mechanisms implemented**: Standard DLL injection via `CreateRemoteThread` + `LoadLibraryW` in `dexcli::injector`; side-load persistence via `dexside` crate (`dwmapi.dll` export forwarding with .def file); `dexcli install --native` / `uninstall` deploy/remove native layer.
- **In-process crash risk**: Auto-disable on signature mismatch and fallback to proxy-only mode mitigates crash risk; proxy mode remains independent and always available.
- **`dexhost` plugin host instantiation**: `HostContext` initializes with optional native layer; `PluginHost` loads and instantiates plugins via Wasmtime; `ui`/`native` host interfaces registered in Wasmtime linker when capabilities declared and native layer enabled.

### CLI, Installer, and Supply Chain

- **Install/uninstall implemented**: `dexcli install --native` deploys `dexhost.dll` and `dwmapi.dll` (side-load proxy) to Discord directory; `dexcli uninstall` removes native layer files and clears configuration. CA certificate management still requires manual trust/removal in CurrentUser Root store.
- **CI supply chain**: CI runs `cargo-deny` across the root, `dev/`, and plugin manifests with `.github/deny.toml`, and a Windows plugin Wasm job builds/validates the gateway test fixture. The Wasm job downloads the `wasm-tools` `1.264.0` Windows zip from GitHub releases without checksum verification; plugin binaries are not signed or verified by the loader.
- **Third-party references**: The roadmap mentions `phoenix-sigs` and `rekindle-desktop`/`rekindle-ui-hook` as references only. Verify license compatibility and audit any code before reuse; do not copy code from them without review.

## Safe Mode Guarantees

- Proxy mode runs without `dexhost.dll`; disabling or removing native components leaves the proxy usable. `dexcli launch --no-native` starts the proxy as a separate child process, passes `--proxy-server` to Phoenix, and stops the child when Phoenix exits or on Ctrl+C; `--no-plugins` disables plugin loading for minimal safe mode.
- A plugin that exceeds fuel, traps, fails manifest compatibility, or fails compilation is rejected/skipped without terminating the proxy process.
- Starting Discord without Dexcord and uninstalling remain the ultimate recovery paths; until the installer/uninstaller exist, recovery means not launching through Dexcord and removing any manually installed CA certificate. This normal-launch recovery was verified on 2026-12-16 with Phoenix `2.0.101652`.

## Review Triggers

Re-assess this threat model whenever:

- CA generation, storage, or system store integration changes
- New WIT interfaces or capabilities are added (especially `http`, `web-socket`/`websocket`, `ui`, `native`)
- Native injection, signature scanning, or in-process hooks are implemented
- Plugin installation/update/remote-fetching is added
- Logging, telemetry, or crash reporting changes
