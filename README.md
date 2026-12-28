# Dexcord

> **⚠️ IMPORTANT: Modding Discord violates Discord's Terms of Service.**
> Use a **secondary account** for testing. Your main account may be banned.

A Vencord-like mod for Discord's official native Rust client **"Phoenix"** (GPUI-based). Users can install, enable, disable, and configure plugins that customize the client.

## Status

Dexcord is early-stage. The proxy and plugin runtime work, and on one verified Discord build the native layer draws a management menu in the title bar.

| Area | State | What that means |
|------|-------|-----------------|
| Proxy (`dexproxy`) | Works, validated on real Phoenix `2.0.101652` (2026-12-16) | HTTP CONNECT tunneling, SNI-based TLS interception, Gateway WebSocket and REST interception, metadata-only logging; while a `gateway` plugin runs, message events in the server's compressed stream can be read and kept |
| Plugin runtime (`dexplugin`) | Works | Component Model runtime, capability-gated host imports, fuel limits, settings schema validation, trap isolation. Plugins are not given your token or password ([what they never see](docs/plugin-api.md#what-plugins-never-see)). `storage` is kept on disk for JavaScript plugins and in memory only for component plugins; `http` and `web-socket` calls return an error; `ui` plugins describe their own panels and buttons; `native` is not provided. [JavaScript plugins](docs/plugin-api.md#script-plugins) can react to new, edited and deleted messages, keep deleted ones, style them, change or stop the messages you send, add buttons to the title bar, open menus from them and keep values between runs; the rest of their API is not there yet |
| CLI (`dexcli`) | Partial | `proxy`, `launch` and `plugin list`/`info`/`set`/`enable`/`disable` load installed plugins. `plugin new` starts a JavaScript or, with `--typescript`, a TypeScript plugin; `plugin install`/`uninstall` copy and delete files. `plugin updates` asks GitHub for newer plugin releases (at proxy start only with `plugins.check_updates = true`). `launch` turns off Discord's own crash and error reports (`privacy.block_crash_reports = false` in the config keeps them). `check` prints a fixed summary; `install --native` only copies `dexhost.dll`; neither `install` nor `uninstall` manages the CA |
| Native layer (`dexnative`, `dexhost`) | Works on Phoenix `2.0.102170` only | A **Dexcord** button in the title bar launches an animated menu into the middle of the window, which folds back into the button when closed, with its own opening chime. The menu enables and disables plugins and changes their settings (a running proxy applies both within seconds; free text and lists are only shown). The button behaves like Discord's own title bar buttons: a dialog or the settings dim it and take its presses, and it is absent wherever the bar is; the open menu takes the keyboard and mouse. The pointer turns into a hand over what can be pressed. Drawn inside Discord's GPUI renderer. Every other build is refused and left untouched. The button and menu follow the monitor's display scaling (tested without Discord; not yet checked on a scaled screen). Plugins draw their own panels and buttons over Discord (verified on the real client, 2026-12-26), put buttons in its title bar and beside the message box (the latter checked in a direct message and with a thread beside its channel, 2026-12-29) and can hide or colour Discord's named elements and messages; `Ctrl+Alt+Shift+P` turns that off (on the real client a toolbar button was hidden and restored, and a message deleted from another device stayed on screen, on 2026-12-28; one deleted in this Discord still disappears) |

The title bar menu also offers color themes; choosing one bounces Discord and the menu over to its colors. Your own go in `%APPDATA%\dexcord\Dexcord\data\themes\<name>.json`; hues and saturation run from 0 to 1 (surface saturation is capped at 0.45), `radius` is the corner radius of Discord's rounded boxes in pixels at 100% scaling (up to 32; square corners and circles are left alone), and `surface`, `accent` and `radius` are all optional:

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
- For JavaScript and TypeScript plugins: the `wasm32-wasip1` target, to build their engine with `dev/build-js.ps1` (it downloads the WASI SDK, about 650 MB, once)

See [Getting Started](docs/contributing.md#getting-started) for the full prerequisite list and Windows setup notes.

## Project Layout

Dexcord is organized into workspace crates under `crates/`, example plugins under `plugins/`, docs under `docs/`, the committed test harness under `dev/`, and CI workflows under `.github/`. See [Repository Layout Rules](docs/contributing.md#repository-layout-rules) in the contributing guide for the annotated layout and local-only directories.

## Compatibility Table

| Phoenix Version | Date Tested | Proxy Works | Native Works | Notes |
|-----------------|-------------|-------------|--------------|-------|
| 2.0.102170      | 2026-12-26  | ✅ Verified | ✅ Menu verified | `dexcli launch`: Gateway connection through the proxy with a trusted CurrentUser CA, title bar menu drawn and clickable, `dexcord-panel` window drawn, updated and clickable, `dexcord-message-editor` replaced text in a sent message, `dexcord-no-analytics` emptied `/science` uploads. 2026-12-28: new and edited messages read out of the compressed Gateway stream with the client working; keeping a deleted message was not tried then; later that day the JavaScript `dexcord-keep-deleted` kept deletions with the client working (seen in the proxy log; the red marking on screen not yet confirmed). A JavaScript plugin's button after the title bar arrows showed, answered presses and left again when disabled; its menu opened, switched a setting, and closed by its button, a press outside and `Esc` (2026-12-28). Later that day, with a test plugin: a setting changed in Dexcord's menu reached the plugin and its stored press count survived the restart; a sent message was changed, a send cancelled (Discord shows its "could not be delivered" notice) and an edit cancelled; the channel's pins button was hidden and `Ctrl+Alt+Shift+P` brought it back; a message deleted from a phone stayed on screen, one deleted in this client did not |
| 2.0.101652      | 2026-12-16  | ✅ Verified | ❓ Untested | Proxy-only safe mode via `dexcli launch --no-native` + `--proxy-server`; CONNECT/Gateway/REST interception, Gateway frame metadata/modification/suppression, and cleanup/safe-mode recovery validated on a secondary account |
| 2.0.101321      | 2026-12-14  | 🧪 Mock-tested | ❓ Untested | Network stack research done; proxy protocol paths covered by local mock tests, real account validation pending |

*Update this table after each Phoenix update verification.*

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
