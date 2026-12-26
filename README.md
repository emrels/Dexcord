# Dexcord

> **⚠️ IMPORTANT: Modding Discord violates Discord's Terms of Service.**
> Use a **secondary account** for testing. Your main account may be banned.

A Vencord-like mod for Discord's official native Rust client **"Phoenix"** (GPUI-based). Users can install, enable, disable, and configure plugins that customize the client.

## Status

Dexcord is early-stage. The proxy and plugin runtime work, and on one verified Discord build the native layer draws a management menu in the title bar.

| Area | State | What that means |
|------|-------|-----------------|
| Proxy (`dexproxy`) | Works, validated on real Phoenix `2.0.101652` (2026-12-16) | HTTP CONNECT tunneling, SNI-based TLS interception, Gateway WebSocket and REST interception, metadata-only logging |
| Plugin runtime (`dexplugin`) | Works | Component Model runtime, capability-gated host imports, fuel limits, settings schema validation, trap isolation. `http` and `web-socket` calls return an error; `ui` plugins describe their own panels and buttons; `native` is not provided |
| CLI (`dexcli`) | Partial | `proxy`, `launch` and `plugin list`/`info`/`enable`/`disable` load installed plugins. `plugin install`/`uninstall` copy and delete files. `plugin updates` asks GitHub for newer plugin releases (at proxy start only with `plugins.check_updates = true`). `check` prints a fixed summary; `install --native` only copies `dexhost.dll`; neither `install` nor `uninstall` manages the CA |
| Native layer (`dexnative`, `dexhost`) | Works on Phoenix `2.0.102170` only | A **Dexcord** button in the title bar opens an animated menu in the middle of the window, with its own opening chime (switchable), that enables and disables plugins and changes their settings (a running proxy applies both within seconds; free text and lists are only shown). The button behaves like Discord's own title bar buttons: a dialog or the settings dim it and take its presses, and it is absent wherever the bar is; the open menu takes the keyboard and mouse. The pointer turns into a hand over what can be pressed. Drawn inside Discord's GPUI renderer. Every other build is refused and left untouched. The button and menu follow the monitor's display scaling (tested without Discord; not yet checked on a scaled screen). Plugins draw their own panels and buttons over Discord (verified on the real client, 2026-12-26) |

The title bar menu also offers color themes. Your own go in `%APPDATA%\dexcord\Dexcord\data\themes\<name>.json`; hues and saturation run from 0 to 1 (surface saturation is capped at 0.45), `radius` is the corner radius of Discord's rounded boxes in pixels at 100% scaling (up to 32; square corners and circles are left alone), and `surface`, `accent` and `radius` are all optional:

```json
{ "name": "Ocean", "surface": { "hue": 0.55, "saturation": 0.35 }, "accent": 0.5, "radius": 4 }
```

`dexcli launch --no-proxy` starts Discord with only the title bar menu (no certificate needed, plugins do not run). `dexcli launch --no-native` runs only the proxy and plugins; plain `dexcli launch` does both. See [docs/threat-model.md](docs/threat-model.md#gaps-and-residual-risks-not-yet-implemented) for the known gaps and the [Compatibility Table](#compatibility-table) for tested versions.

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
| 2.0.102170      | 2026-12-26  | ✅ Verified | ✅ Menu verified | `dexcli launch`: Gateway connection through the proxy with a trusted CurrentUser CA, title bar menu drawn and clickable, `dexcord-panel` window drawn, updated and clickable, `dexcord-message-editor` replaced text in a sent message, `dexcord-no-analytics` emptied `/science` uploads |
| 2.0.101652      | 2026-12-16  | ✅ Verified | ❓ Untested | Proxy-only safe mode via `dexcli launch --no-native` + `--proxy-server`; CONNECT/Gateway/REST interception, Gateway frame metadata/modification/suppression, and cleanup/safe-mode recovery validated on a secondary account |
| 2.0.101321      | 2026-12-14  | 🧪 Mock-tested | ❓ Untested | Network stack research done; proxy protocol paths covered by local mock tests, real account validation pending |

*Update this table after each Phoenix update verification.*

## Roadmap

### Milestone 0: Project Setup ✓
- [x] Git repo, .gitignore, .gitattributes
- [x] README.md, LICENSE
- [x] Pinned toolchain, workspace Cargo.toml
- [x] dev/ test harness with check.ps1

### Milestone 1: Proxy Core & Validation ✓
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
- [x] CLI `plugin install`/`uninstall`
- [x] CLI loads installed plugins
- [x] `add_plugin`/`remove_plugin` on `PluginProxyInterceptor` (a running proxy follows plugin changes)
- [x] End-to-end tests: logger component + gateway-test component both validated

*Plugin runtime, WIT contract, and plugin install/uninstall are implemented and covered by in-memory component tests and proxy integration tests. Both `plugins/dexcord-logger` and `plugins/dexcord-gateway-test` build as validated Component Model components.*

### Milestone 3: Native Layer and Plugin Drawing — in progress
- [x] Inject with standard DLL injection (`dexcli launch`)
- [x] Build `dexhost.dll` with minimal bootstrap
- [x] Verified-build table (binary hash, addresses, checked prologues) instead of signature scanning
- [x] `dexnative` draw hooks and quad-based menu rendering
- [x] Recover the GPUI draw functions from a verified Phoenix binary
- [x] Automatic disable on unverified Discord builds
- [x] Plugins with the `ui` capability describe panels, text and buttons; Dexcord draws them and reports presses
- [x] **Acceptance**: A plugin draws its own UI in real Phoenix (2026-12-26), and on a mismatch the native layer is refused (covered by tests), leaving only the proxy

### Milestone 4: Plugin Ecosystem & Polish
- [ ] Example plugins: `dexcord-logger`, `dexcord-no-analytics` and `dexcord-panel` (draws its own window; verified on real Discord, as is no-analytics for `/science`), `dexcord-theme` and `dexcord-ui-hider` (stubs), `dexcord-message-editor` (text replacements in messages you send; verified on real Discord)
- [x] Plugin config UI: the in-client menu enables/disables plugins and edits switches, choices and bounded numbers; free text and lists are edited in the settings file
- [x] Auto-update check for plugins (GitHub releases; reports only, opt-in at proxy start)
- [x] Migration tool for plugin settings across versions
- [ ] Themes recolor text and icons
- [ ] Plugins hide or restyle Discord's own elements (needs research; not possible today)
- [x] **Acceptance**: 3+ example plugins working on real Discord, config UI works (2026-12-26)

### Milestone 5: Distribution & Hardening
- [ ] Installer (NSIS) for `dexcli.exe` + `dexhost.dll`
- [ ] Optional: load without `dexcli launch` through the `dwmapi.dll` side-load crate (does not work as written)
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
