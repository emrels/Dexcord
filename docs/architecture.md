# Dexcord Architecture

## Overview

Dexcord uses a **hybrid architecture** combining a local proxy server with an optional native injection layer. This design ensures safe mode always works while enabling rich UI modifications when possible.

## System Components

```
┌─────────────────────────────────────────────────────────────────┐
│                        Discord Phoenix                          │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────────────┐  │
│  │  Gateway     │  │  REST API    │  │  GPUI Renderer       │  │
│  │  (WebSocket) │  │  (HTTPS)     │  │  (DirectX 11)        │  │
│  └──────┬───────┘  └──────┬───────┘  └──────────┬───────────┘  │
└─────────┼─────────────────┼──────────────────────┼──────────────┘
          │                 │                      │
    ┌─────▼─────┐     ┌─────▼─────┐          ┌─────▼─────┐
    │  Proxy    │     │  Proxy    │          │  Native   │
    │  Layer    │     │  Layer    │          │  Layer    │
    │ (Always)  │     │ (Always)  │          │ (Optional)│
    └─────┬─────┘     └─────┬─────┘          └─────┬─────┘
          │                 │                      │
    ┌─────▼─────────────────▼──────────────────────▼─────┐
    │              Plugin Runtime (WASM)                 │
    │  ┌────────┐ ┌──────┐ ┌───────┐ ┌──────────┐        │
    │  │gateway │ │ rest │ │ http  │ │ storage  │        │
    │  └────────┘ └──────┘ └───────┘ └──────────┘        │
    │  ┌────────┐ ┌──────────┐ ┌────┐ ┌────────┐         │
    │  │timers  │ │web-socket│ │ ui │ │ native │         │
    │  └────────┘ └──────────┘ └────┘ └────────┘         │
    └────────────────────────────────────────────────────┘
```

## Component Details

### dexcore
Core infrastructure shared by all crates:
- Error types (`DexError`)
- Configuration (`DexConfig`)
- Logging (`tracing` setup)
- Path utilities (data dir, config dir)

### dexproxy
Local proxy server that intercepts Discord's network traffic:
- **Gateway interception**: WebSocket proxy for real-time events; plugin results preserve the original frame kind (text stays text; binary/ping/pong payloads are base64 in the plugin ABI and decoded back to the same frame kind; close/frame handled separately)
- **REST interception**: HTTPS proxy for API requests
- **TLS termination**: Generates certificates on-the-fly for MITM
- Runs as a separate process (safe, survives updates) and is started by `dexcli launch --no-native` when using safe mode
- Covered by local mock upstream tests and real Phoenix validation (2026-12-16, Phoenix `2.0.101652`, proxy-only safe mode)

### dexplugin
Plugin system infrastructure:
- **Capability system**: Gates host imports and native capabilities; see [Capabilities](plugin-api.md#capabilities) for the table, runtime status and export-gating limitation
- **Plugin loader**: Discovers, validates and loads WASM plugins
- **Manifest**: `dexcord-plugin.toml` with metadata, capabilities and entry point; schema in [docs/plugin-api.md](plugin-api.md#manifest)
- **Settings**: `dexplugin::settings::PluginSettings` and the loader provide per-plugin JSON persistence, schema validation and migration on disk; runtime `settings`/`storage` maps are per-instance in memory and not yet synchronized with that store
- **Runtime**: Wasmtime Component Model for sandboxed execution
- **WIT contract**: `dexcord:plugin@0.1.0` in `crates/dexplugin/wit/dexcord-plugin.wit`; see [WIT Contract](plugin-api.md#wit-contract)

### dexnative
Native layer for GPUI interaction:
- **Signature scanning**: Finds gateway registry, UI registries, GPUI functions by searching .text section for known event/function strings and following RIP-relative references
- **GPUI FFI**: Recovers function pointers and type layouts; provides safe `GpuiBindings` API
- **Element builder**: Safe `ElementBuilder` API for constructing GPUI elements (`div()`, `text()`, `child()`, `build()`); `UiRegistry` for injecting into Discord's UI
- **Version detection**: Auto-disables on binary mismatch via hash comparison

### dexhost
Injected DLL (`dexhost.dll`) loaded into Discord process:
- **Bootstrap**: `DllMain` entry, spawns init thread, finds Discord binary, initializes native layer with version checking
- **Plugin host**: Loads and instantiates WASM plugins via Wasmtime; supports both proxy-only and native-capable plugins
- **Native bridge**: Exposes GPUI bindings to plugins via `ui` and `native` host interfaces
- **Host functions**: Logging, settings, storage, timers, HTTP, WebSocket, UI injection, native FFI

### dexcli
Command-line interface (binary: `dexcli.exe`; clap display name `dexcord`) for running the proxy, proxy-only launch flow, plugin management, compatibility checks, status reporting, and native layer deployment.

`dexcli launch --no-native` resolves the Phoenix executable (`--discord-path`, `proxy.discord_path` in config, or the newest `%LOCALAPPDATA%\Discord\phoenix-*\Discord.exe`), spawns `dexcli proxy` as a separate child process, waits for the proxy listener, launches Phoenix with `--proxy-server=http://<bind>:<port>`, and terminates the proxy child on Discord exit or Ctrl+C. Proxy plugins load by default; pass `--no-plugins` for minimal plugin-free safe mode.

`dexcli launch` (without `--no-native`) injects `dexhost.dll` into Discord via standard DLL injection (`CreateRemoteThread` + `LoadLibraryW`), enabling native UI modification capabilities.

`dexcli install --native` deploys `dexhost.dll` and `dwmapi.dll` (side-load proxy) to the Discord directory for persistent native injection.

`dexcli uninstall` removes native layer files and clears configuration.

See [Manual Testing](contributing.md#manual-testing) for commands and [README Status](../README.md#status) for which commands are implemented versus placeholders.

## Data Flow

### Proxy Mode (Safe Mode)
```
Discord → [TLS] → Dexcord Proxy → [TLS] → Discord Servers
                │
                ├── Gateway frames: inspect/modify/suppress
                └── REST requests: inspect/modify/suppress
```

### Native Mode (Full Features)
```
Discord Process
├── dexhost.dll (injected)
│   ├── Wasmtime runtime
│   │   ├── Plugin 1 (WASM)
│   │   ├── Plugin 2 (WASM)
│   │   └── ...
│   └── Native bridge
│       ├── GPUI function pointers
│       ├── UI registry hooks
│       └── Gateway registry hooks
└── Discord code (unmodified)
```

## Plugin Capability Model

Capability definitions, manifest names, layer/risk mapping, runtime status and load-time gating rules are documented in [docs/plugin-api.md](plugin-api.md#capabilities). Security boundaries and gaps are covered in [docs/threat-model.md](threat-model.md).

## Security Model

Trust boundaries, implemented mitigations, residual risks and safe-mode guarantees are documented in [docs/threat-model.md](threat-model.md).

## Update Resilience

| Layer | Update Impact | Mitigation |
|-------|---------------|------------|
| Proxy | None (network protocol stable) | Always works |
| Native | Signatures break | Auto-detect mismatch, disable safely, fall back to proxy |
| Plugins | API stable (WIT versioned) | Semver compatibility check; see [API Versioning](plugin-api.md#api-versioning) |

## Installation (Planned)

```
%LOCALAPPDATA%\Dexcord\           # Data directory (logs, plugin settings)
%APPDATA%\Dexcord\                # Config directory (config.toml)
%LOCALAPPDATA%\Discord\phoenix-*\ # Discord installation (target)
```

Dexcord will install:
- `dexcli.exe` - CLI and proxy server (`dexcli proxy`)
- `dexhost.dll` - Native injection DLL
- Plugin WASM files in `%LOCALAPPDATA%\Dexcord\plugins\`

The installer and uninstaller are not implemented yet; see [README Status](../README.md#status).

## Safe Mode

Users can always start Discord without Dexcord: with no mod at all, or with Dexcord's proxy-only mode. `dexcli launch --no-native` runs the proxy as a separate child process and passes `--proxy-server` to Phoenix; `--no-plugins` disables plugin loading for the minimal mode. Stopping Dexcord and launching Phoenix normally restores the unmodified client (validated on Phoenix `2.0.101652`). See [Manual Testing](contributing.md#manual-testing) for commands and [README Status](../README.md#status) for current implementation status.
