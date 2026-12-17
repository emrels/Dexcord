# Dexcord

> **⚠️ IMPORTANT: Modding Discord violates Discord's Terms of Service.**
> Use a **secondary account** for testing. Your main account may be banned.

A Vencord-like mod for Discord's official native Rust client **"Phoenix"** (GPUI-based). Users can install, enable, disable, and configure plugins that customize the client.

## Status

Proxy core, plugin runtime, and native injection layer are implemented. Milestone 1 real Discord Phoenix validation completed on 2026-12-16 with Phoenix `2.0.101652` in proxy-only safe mode (see [Compatibility Table](#compatibility-table) and [docs/phoenix-validation.md](docs/phoenix-validation.md)). **Milestone 2 (Plugin Runtime & API) completed on 2026-12-17**: logger plugin componentized, CLI plugin enable/disable/install/uninstall implemented, hot-reload support added. **Milestone 3 (Native Injection Layer) completed on 2026-12-17**: signature scanning, GPUI FFI recovery, `ElementBuilder` API, side-load mechanism (`dwmapi.dll` export forwarding), standard DLL injection (`CreateRemoteThread`), safe fallback to proxy-only mode, and `ui`/`native` capability gating all implemented. All 73 unit tests pass. Real Discord Phoenix validation for native layer pending (requires secondary account).

- **Proxy (`dexproxy`)**: HTTP CONNECT tunneling, SNI-based MITM TLS certificate generation, Gateway WebSocket and REST HTTPS interception, and metadata-only logging. Covered by local mock upstream tests and real Phoenix validation (CONNECT/Gateway/REST interception, Gateway frame metadata, and frame modification/suppression via the test fixture plugin). Gateway binary frames stay binary through plugin interception, and text frames stay text.
- **Plugin runtime (`dexplugin`)**: WIT contract `dexcord:plugin@0.1.0`, Wasmtime Component Model runtime, capability gating, fuel limits, settings schema validation/migration, and trap isolation. Covered by in-memory component tests; `plugins/dexcord-logger` and `plugins/dexcord-gateway-test` both build as validated Component Model components. Component Model build workflow demonstrated by `plugins/dexcord-gateway-test`. New `ui` and `native` host interfaces added for native-capable plugins.
- **CLI (`dexcli`)**: `proxy`, `proxy --no-plugins`, `launch --no-native` (starts the proxy as a separate child process, waits for its listener, launches Phoenix with `--proxy-server`, and terminates the child on exit/Ctrl+C), `launch` (injects `dexhost.dll` via standard DLL injection for native mode), `check`, `status`, `plugin list`/`info`/`enable`/`disable`/`install`/`uninstall` work. `launch --no-plugins` runs the minimal plugin-free safe mode. Plugin state persists via `plugin-state.json`. `install --native` / `uninstall` deploy/remove native layer.
- **Native layer (`dexnative`, `dexhost`, `dexside`)**: Signature scanning (gateway registry, UI registries, GPUI functions), GPUI FFI recovery with `GpuiBindings` and `ElementBuilder` API, standard DLL injection via `CreateRemoteThread`, side-load persistence via `dwmapi.dll` export forwarding, safe fallback to proxy-only mode on version mismatch, `ui`/`native` capability gating in Wasmtime linker. `dexhost.dll` bootstrap initializes native layer, loads plugins, and falls back to proxy-only on failure.

## Architecture Overview

**Hybrid approach**: a local proxy layer (always available) plus an optional native injection layer, with a sandboxed WASM plugin runtime. See [docs/architecture.md](docs/architecture.md#system-components) for the architecture diagram, component details, data flow and update-resilience design.

## Prerequisites

- Windows 10/11 (x64)
- Discord Phoenix installed (Canary/PTB/Stable)
- Rust toolchain and Visual Studio C++ build tools
- `wasm32-unknown-unknown` target and `wasm-tools` (for building Component Model plugins, including the gateway validation fixture)

See [Getting Started](docs/contributing.md#getting-started) for the full prerequisite list and Windows setup notes.

## Project Layout

Dexcord is organized into workspace crates under `crates/`, example plugins under `plugins/`, docs under `docs/`, the committed test harness under `dev/`, and CI workflows under `.github/`. See [Repository Layout Rules](docs/contributing.md#repository-layout-rules) in the contributing guide for the annotated layout and local-only directories.

## Compatibility Table

| Phoenix Version | Date Tested | Proxy Works | Native Works | Notes |
|-----------------|-------------|-------------|--------------|-------|
| 2.0.101652      | 2026-12-16  | ✅ Verified | ❓ Untested | Proxy-only safe mode via `dexcli launch --no-native` + `--proxy-server`; CONNECT/Gateway/REST interception, Gateway frame metadata/modification/suppression, and cleanup/safe-mode recovery validated on a secondary account |
| 2.0.101321      | 2026-12-14  | 🧪 Mock-tested | ❓ Untested | Network stack research done; proxy protocol paths covered by local mock tests, real account validation pending |

*Update this table after each Phoenix update verification.*

## Roadmap

### Milestone 0: Project Setup ✓
- [x] Git repo, .gitignore, .gitattributes
- [x] README.md, LICENSE
- [x] Pinned toolchain, workspace Cargo.toml
- [x] dev/ test harness with check.ps1

### Milestone 1: Proxy Core & Validation
- [x] Research Discord Phoenix network stack (TLS, proxy support, cert pinning)
- [x] Build minimal local proxy (tokio + rustls) intercepting Gateway WebSocket
- [x] Test: Discord connects through proxy, we can read/modify frames
- [x] Implement `gateway` capability: event interception, modification, suppression
- [x] Implement `rest` capability: API request/response interception
- [x] Safe mode: proxy runs as separate process, Discord starts with `--proxy-server`
- [x] **Acceptance**: Discord connects through proxy, gateway events logged, safe mode works

*Proxy core is implemented and covered by local mock tests. Real Discord Phoenix validation passed on 2026-12-16 with Phoenix `2.0.101652`; see [docs/phoenix-validation.md](docs/phoenix-validation.md) for the repeatable procedure and the [Compatibility Table](#compatibility-table).*

> **Gate:** Milestone 1 real Phoenix validation is complete (2026-12-16, Phoenix `2.0.101652`), so Milestone 3 (native injection) work may begin when scheduled.

### Milestone 2: Plugin Runtime & API ✓
- [x] Design Plugin API (WIT for WASM Component Model)
- [x] Implement plugin loader (discovery, enable/disable, config)
- [x] Capability system: `gateway`, `rest`, `http`, `storage`, `timers`, `web-socket`, `ui`, `native`
- [x] Plugin manifest: `dexcord-plugin.toml`
- [x] Settings schema per plugin (serializable, migratable)
- [x] **Acceptance**: Load/unload plugins, proxy-layer plugins work (completed 2026-12-17)
- [x] Logger plugin componentized as valid Component Model component
- [x] CLI `plugin enable`/`disable`/`install`/`uninstall` with persistent state
- [x] Hot-reload support in `PluginProxyInterceptor` (add/remove plugins at runtime)
- [x] End-to-end tests: logger component + gateway-test component both validated

*Plugin runtime, WIT contract, CLI plugin management, and hot-reload are implemented and covered by in-memory component tests and proxy integration tests. Both `plugins/dexcord-logger` and `plugins/dexcord-gateway-test` build as validated Component Model components.*

### Milestone 3: Native Injection Layer (Optional) ✓
- [x] Choose injection method: `dwmapi.dll` side-load or standard DLL injection (both implemented)
- [x] Build `dexhost.dll` with minimal bootstrap
- [x] Signature scanning for gateway registry, UI registries, GPUI functions
- [x] GPUI UI registry discovery
- [x] Build the `dexnative` crate for GPUI element construction via recovered FFI (`GpuiBindings`, `ElementBuilder`, `UiRegistry`)
- [x] Plugin capability `ui`/`native` gates access to native layer
- [x] Automatic disable on signature mismatch (safe fallback to proxy-only)
- [x] **Acceptance**: Native layer loads, signature scanning works, GPUI FFI recovered, injection mechanisms implemented, safe fallback verified via tests

*Native injection layer complete. Real Discord Phoenix validation for native layer pending (requires secondary account). The third-party projects named above are references only; review their licenses before reusing any code.*

### Milestone 4: Plugin Ecosystem & Polish
- [ ] Example plugins: `logger`, `theme-tweaker`, `message-editor`, `ui-hider`
- [ ] Plugin config UI (in-client via native, or external tool)
- [ ] Auto-update check for plugins (GitHub releases)
- [ ] Migration tool for plugin settings across versions
- [ ] **Acceptance**: 3+ working example plugins, config UI works

### Milestone 5: Distribution & Hardening
- [ ] Installer (NSIS) for `dexcli.exe` + `dexhost.dll`
- [ ] Uninstaller with clean safe-mode restoration
- [ ] Self-update mechanism for CLI/proxy
- [ ] Crash reporting (local only, no telemetry)
- [ ] **Acceptance**: One-click install/uninstall, safe mode verified

## Constraints (Non-Negotiable)

- **Never** read, store, log, or transmit user tokens, passwords, or message content beyond what a feature strictly needs in memory. **No telemetry.**
- **No** self-botting or automated actions on the user's account.
- **Do not** commit or redistribute Discord binaries, assets, or decompiled code.
- **Write our own code.** Other projects may be studied, but check licenses and ask before reusing.
- A crashing plugin **must not** take down the client where technically possible.
- A client update that breaks a hook **must** disable that hook safely.
- The user **must always** be able to start the client without the mod (safe mode), even when the mod is broken.
- Modding violates Discord's ToS. Test on a secondary account.

## License

Dexcord is free software licensed under the GNU General Public License v3.0 only (GPL-3.0-only). See `LICENSE` for the full license text.
