# Dexcord

> **⚠️ IMPORTANT: Modding Discord violates Discord's Terms of Service.**
> Use a **secondary account** for testing. Your main account may be banned.

A Vencord-like mod for Discord's official native Rust client **"Phoenix"** (GPUI-based). Users can install, enable, disable, and configure plugins that customize the client.

## Status

Dexcord is early-stage. The proxy and plugin runtime work, and on one verified Discord build the native layer draws a management menu in the title bar.

| Area | State | What that means |
|------|-------|-----------------|
| Proxy (`dexproxy`) | Works, validated on real Phoenix `2.0.101652` (2026-12-16) | HTTP CONNECT tunneling, SNI-based TLS interception, Gateway WebSocket and REST interception, metadata-only logging |
| Plugin runtime (`dexplugin`) | Works | Component Model runtime, capability-gated host imports, fuel limits, settings schema validation, trap isolation. `storage` is kept in memory only; `http` and `web-socket` calls return an error; `ui` plugins describe their own panels and buttons; `native` is not provided |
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

### Done

- **Proxy**: local proxy intercepting the Gateway and REST API, with safe mode (validated on real Discord, see [docs/phoenix-validation.md](docs/phoenix-validation.md)).
- **Plugin runtime**: WASM components with capability-gated host calls, settings schemas with migration, install, enable, disable, live reload and an opt-in update check.
- **Native layer**: on one verified build, a title bar button, the management menu with plugin settings and themes, and panels drawn by plugins. Other builds are refused.
- **Example plugins** tried on real Discord: `dexcord-panel`, `dexcord-message-editor`, `dexcord-no-analytics`.

The milestones below are in order of priority.

### Milestone 5: Safe to set up and remove

The local certificate authority can currently vouch for any website, and trusting and removing it are manual.

- [ ] Limit the CA to Discord's domains and shorten its validity; replace existing CAs. Verify on Windows and real Discord that the limit is enforced
- [ ] `dexcli ca trust`, `untrust` and `status`; trusting asks first
- [ ] `dexcli uninstall` removes everything Dexcord added, keeping plugin data unless asked
- [ ] Rotate `dexcord.log`
- [ ] **Acceptance**: a new user sets up and fully removes Dexcord without running certificate commands by hand, and the CA cannot vouch for another site

### Milestone 6: Survive Discord updates

Every Discord update switches the menu and plugin panels off until the new build is analyzed with scripts that only exist on the maintainer's machine.

- [ ] A committed tool that finds the needed functions in an installed `Discord.exe`, checks the layouts and prints a build entry to verify (no Discord code committed)
- [ ] A written procedure for verifying and adding a build
- [ ] `dexcli check` reports the installed Discord version and what works on it
- [ ] `dexcli launch` says when the native layer refused the build, instead of only that it was injected
- [ ] **Acceptance**: the next Discord build is supported by following the procedure; until then the proxy and plugins keep working and the user is told why the menu is missing

### Milestone 7: Plugins worth installing

- [ ] A `rest` plugin can drop or answer a request (today it can only rewrite it)
- [ ] `storage` survives a restart (today it is kept in memory)
- [ ] New plugins: silent typing, and removing tracking parameters from links you send
- [ ] Installing a plugin shows its capabilities before it is enabled
- [ ] Remove `http`, `web-socket` and `native` from the plugin contract: they only return errors, and network access would let a plugin send what it reads elsewhere
- [ ] Remove the `dexcord-theme` and `dexcord-ui-hider` stubs (themes are part of the menu)
- [ ] **Acceptance**: both new plugins work on real Discord, and every capability in the contract does something

### Milestone 8: First release

- [ ] The release workflow ships `dexcli.exe`, `dexhost.dll` and the plugins, with checksums, and does not push to `main` (today it ships only `dexcli.exe`)
- [ ] `dexcli setup` adds a shortcut that starts Discord with Dexcord without a console window; Discord's own shortcut stays as it is
- [ ] Opt-in notice that a newer release exists
- [ ] Check display scaling, secondary windows and IME input on real Discord
- [ ] **Acceptance**: on a clean Windows machine, a user installs the release from GitHub, uses it and removes it

### Not planned

| Idea | Why not |
|------|---------|
| Hiding or restyling Discord's own elements | GPUI's element builders are compiled inline; there is nothing to hook |
| Side-loading as `dwmapi.dll` | It would load on every start, leaving no plain way to start without the mod, and the existing crate forwards to itself. Remove the `dexside` crate and `dexcli install --native` |
| NSIS installer | A second build toolchain for what `dexcli setup` can do |
| Self-updating binaries | Silently replacing unsigned programs that inject code and hold a CA key is too much trust to ask for |
| Crash reporting | Logs are already local, and there is nowhere to report to without telemetry |
| Recoloring text and icons | Cosmetic; not scheduled |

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
