<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/dexcord-logo-dark-background.svg">
    <img src="docs/images/dexcord-logo.svg" alt="Dexcord" width="460">
  </picture>
</p>

<p align="center"><b>Plugins and themes for Discord's Phoenix client</b></p>

<p align="center">
  <a href="https://github.com/emrels/Dexcord/actions/workflows/ci.yml"><img src="https://github.com/emrels/Dexcord/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue" alt="License: GPL-3.0-only"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64-555" alt="Platform: Windows x64">
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#everyday-use">Use</a> ·
  <a href="#plugins">Plugins</a> ·
  <a href="#safety-and-privacy">Safety</a> ·
  <a href="#compatibility-table">Supported versions</a> ·
  <a href="#for-contributors">Contribute</a>
</p>

Dexcord adds plugins and themes to Discord's native Windows client, **Phoenix**. Plugins are written in TypeScript or JavaScript, run in a sandbox outside Discord and only do what their permissions allow.

> [!WARNING]
> Modding Discord violates Discord's Terms of Service. Use a **secondary account**; your main account may be banned.

## What you get

- **Plugins** that react to messages, change or stop what you send, hide or colour parts of Discord and add their own buttons and menus
- **A menu inside Discord** to turn plugins on and off, change their settings, pick a theme and set Dexcord itself up
- **Color themes**, your own included
- **Safe modes**: run without the native layer, without plugins, or start Discord untouched

<p align="center">
  <img src="docs/images/menu.png" alt="The Dexcord menu under its title bar button: its three tiles, its list of four plugins and its themes" width="100%">
  <br>
  <sub>The Dexcord menu on its tiles, its plugins and its themes, drawn by Dexcord's own code outside Discord. In the client, text and colours can differ slightly.</sub>
</p>

## Status

Dexcord is early-stage, and there is no download yet: you build it yourself.

| Part | State |
|------|-------|
| Network layer (proxy) | Works on your computer between Discord and its servers |
| Plugins | Work; the API is still small ([what is not there yet](docs/plugin-api.md#not-there-yet)) |
| Menu, plugin buttons, style rules, themes | Work on Phoenix `2.0.102170` only; other versions are left untouched |
| Command line | Partial: `check` prints a fixed summary, and `install` is not needed (it pins one Discord version folder in the config, which stops `launch` working after Discord updates) |

## Install

### Prerequisites

- Windows 10 or 11 (x64) with Discord Phoenix (stable, PTB or Canary) installed
- [Rust](https://rustup.rs) and the Visual Studio C++ build tools ([setup notes](docs/contributing.md#getting-started))

### 1. Build

```powershell
git clone https://github.com/emrels/Dexcord
cd Dexcord
cargo build --release --workspace
```

### 2. Build the plugin engine (once)

Plugins run in a JavaScript engine that is built separately. The script downloads the WASI SDK (about 650 MB) the first time. Run it again after updating Dexcord: the engine and Dexcord change together.

```powershell
cargo install wasm-tools --version 1.264.0 --locked
powershell -ExecutionPolicy Bypass -File dev/build-js.ps1
```

### 3. Set up (once)

```powershell
.\target\release\dexcli.exe setup
```

To run plugins, Dexcord reads Discord's traffic on your computer, so Windows has to trust a certificate. `setup` makes one for you alone, asks whether to trust it (Windows then asks you too) and offers to add Dexcord to the Start menu.

> [!CAUTION]
> The certificate can vouch for Discord's servers only, but its key is a plain file in Dexcord's data folder: whoever copies that file can pose as Discord to you. A certificate made by an earlier Dexcord can vouch for **any** website; `setup` offers to replace it. [Remove Dexcord](#removing-dexcord) when you stop using it. If you only want the menu and themes, skip this step and start with `launch --no-proxy`.

### 4. Add a plugin and start

```powershell
.\target\release\dexcli.exe plugin install plugins/dexcord-keep-deleted
```

`install` lists what the plugin asks for and asks you to accept it; answer `y` to switch it on. A plugin you have not answered about is also asked about inside Discord.

Quit Discord completely (from the tray too), then start **Dexcord** from the Start menu, or run:

```powershell
.\target\release\dexcli.exe launch
```

Discord opens with a **Dexcord** button in its title bar. Keep the terminal window open while you use it (the Start menu shortcut opens it minimized); `Ctrl+C` there stops both Dexcord and Discord.

## Everyday use

In the commands below, `dexcli` stands for `.\target\release\dexcli.exe`.

| To do this | Use |
|------------|-----|
| Open the menu | The **Dexcord** button in the title bar. Three tiles lead to the plugins, the themes and Dexcord's settings; `Esc` goes one level back and closes it from the tiles, as does a click outside |
| Turn a plugin on or off | Its switch in the menu, or `dexcli plugin enable <name>` / `disable <name>` |
| Accept what a plugin asks for, or take it back | Dexcord asks in Discord; the `⋯` page of a plugin changes or takes back what it holds, and **Permissions** above the menu's plugins lists who holds what. Also `dexcli plugin accept <name>` / `revoke <name>` |
| Change a plugin's settings | `dexcli plugin set <name> <key> <value>`, and for a list `dexcli plugin add-entry <name> <key> field=value...` / `remove-entry <name> <key> <number>`; on/off settings, choices and bounded integers also on its `⋯` page in the menu |
| See what is installed | **About** on a plugin's `⋯` page in the menu; `dexcli plugin list` (add a word to search names, titles and tags) and `dexcli plugin info <name>` |
| Update a plugin, keeping what it stored | `dexcli plugin update <folder or .zip>`, or an `https` address with `--sha256`. If it asks whether this is the same plugin, say yes only if you know it is |
| Go back to the version before an update | `dexcli plugin rollback <name>` |
| Remove a plugin | `dexcli plugin uninstall <name>` |
| Choose which plugin goes first | `dexcli plugin order` shows the order, `dexcli plugin order <name>...` puts those first |
| Look for newer plugin releases | `dexcli plugin updates` (asks GitHub) |
| Change Dexcord's own settings | **Settings** in the menu blocks Discord's crash reports or lets them through, and turns the plugin update check at start on or off; both are in `config.toml` and apply when Discord next starts |
| Undo plugins' hiding and colouring | `Ctrl+Alt+Shift+P` |
| Menu and themes only, no certificate | `dexcli launch --no-proxy` |
| Plugins only, nothing inside Discord | `dexcli launch --no-native` |
| No plugins | `dexcli launch --no-plugins` |
| Discord without Dexcord | Start Discord the usual way |

A running Dexcord applies plugin and setting changes within seconds. The menu follows what is installed or changed from the command line.

### Themes

The menu's **Themes** are color themes; choosing one carries Discord over to its colors. The menu itself takes its color from Discord's title bar under its button, and its switches the theme's accent. Your own go in `%APPDATA%\dexcord\Dexcord\data\themes\<name>.json`. Hues and saturation run from 0 to 1 (surface saturation is capped at 0.45), `radius` is the corner radius of Discord's rounded boxes in pixels at 100% scaling (up to 32; square corners and circles are left alone), and `surface`, `accent` and `radius` are all optional:

```json
{ "name": "Ocean", "surface": { "hue": 0.55, "saturation": 0.35 }, "accent": 0.5, "radius": 4 }
```

### If something does not work

| What you see | Likely cause |
|--------------|--------------|
| Discord cannot connect | The certificate is not trusted, or Dexcord was closed while Discord kept running: quit Discord and start again. The same applies if Discord restarted itself after an interface crash |
| No **Dexcord** button | Your Phoenix version is not [supported](#compatibility-table), or Discord was already running when you launched |
| A plugin does nothing | It is not accepted yet (the menu and `dexcli plugin list` say so) or switched off, the plugin engine (step 2) is missing, or the plugin failed: see the logs in `%APPDATA%\dexcord\Dexcord\data\logs\` |

## Plugins

A plugin is a folder with a manifest and readable `.ts` or `.js` files. Its manifest lists the permissions it needs; without any, it can only write to the log, read its settings and its own manifest, and set timers.

| Permission | What it allows |
|------------|----------------|
| `activity.read` | See the status and activities of others, and when they type |
| `directory` | See your servers, channels, roles and members, your friends and blocked users, who you message directly and who is in voice |
| `appearance` | Change how Discord looks |
| `interface` | Add its own buttons and menus |
| `messages.read` | Read all your messages, direct ones too |
| `messages.keep` | Keep deleted messages on screen, together with `messages.read` |
| `messages` | Both of the two above |
| `view.messages` | Read your messages and change how they look to you, your own included |
| `view.users` | See the names and pictures Discord shows you and change them for you, your own included |
| `block` | Stop Discord from showing others that you are typing, and from uploading usage statistics |
| `outgoing` | Read, change or stop messages before you send them |
| `presence` | Read and change the status and activities others see |
| `device.clipboard` | Replace what is on your clipboard, when you press its button |
| `device.open` | Open links in your browser, Spotify or Steam, when you press its button |
| `device.save` | Ask you where to save a text file, when you press its button |
| `storage` | Keep data on your computer |

> [!IMPORTANT]
> Accept only plugins whose code you trust. A plugin does not run until you accept what it asks for, and Dexcord says so if an installed one's files change afterwards. A `view.messages` plugin can make anyone, you included, seem to say what was never said; a `view.users` one can make anyone pass for someone else. An `outgoing` plugin can put what it has seen into the messages you send, and a plugin with `storage` plus `messages.read` or `outgoing` could keep copies of messages; with `presence` instead, it could show them to others. A `device.open` plugin that knows what is private could send it to a website in a link you open with its button.

[`plugins/dexcord-keep-deleted`](plugins/dexcord-keep-deleted) is an example to read. Plugins are always readable script files: compiled ones, Wasm built from Rust or any other language, are not loaded.

Write your own:

```powershell
.\target\release\dexcli.exe plugin new my-plugin
.\target\release\dexcli.exe plugin install my-plugin
```

Add `--typescript` for TypeScript. While you write it, `plugin dev my-plugin` installs it and follows every save. To share it, `plugin pack my-plugin` writes a `.zip` that `plugin install` and `plugin update` take, and prints the SHA-256 to publish beside it; with a key from `plugin keygen` it [signs](docs/plugin-api.md#signing) it too, so an update from someone else is pointed out. `plugin check my-plugin` says what is wrong or missing before you do. [Writing a Plugin](docs/writing-plugins.md) walks through it; the reference is [docs/plugin-api.md](docs/plugin-api.md), and every type is described in [`dexcord.d.ts`](crates/dexplugin/api/dexcord.d.ts).

## Removing Dexcord

1. Quit Discord and close Dexcord. Discord started the usual way is unchanged.
2. Remove what Dexcord put on your computer: its certificate, the Start menu shortcut, every plugin and what it stored, themes, settings and logs. It lists them and asks once; Windows asks about the certificate.

   ```powershell
   .\target\release\dexcli.exe uninstall --all
   ```

3. Delete the folder you cloned, and `%LOCALAPPDATA%\dexcord-build`, where the build script keeps the WASI SDK.

## Safety and privacy

- No telemetry. Dexcord does not store or log your token, password or message content; while a plugin that may read messages listens for deleted or edited ones, the latest are held in memory so it can be told what a deleted one said. Plugins are never given your token or password ([what they never see](docs/plugin-api.md#what-plugins-never-see)).
- A plugin cannot send, react, join or click on its own.
- The proxy opens Discord's encrypted traffic on your computer (`discord.com`, `discord.gg`, `discordapp.com`, `discord.media`); other connections pass through unopened. Its local port asks for no password.
- `launch` turns Discord's own crash and error reports off, because they record that the client was modified (`privacy.block_crash_reports = false` in the config, or the switch in the menu's Settings, keeps them). This does not make the modification undetectable.

What is protected and what is not yet: [threat model](docs/threat-model.md#gaps-and-residual-risks-not-yet-implemented).

## Compatibility Table

| Phoenix Version | Date Tested | Proxy | Menu and in-client features |
|-----------------|-------------|-------|-----------------------------|
| 2.0.102170      | 2026-12-26  | ✅ Verified | ✅ Verified |
| 2.0.101652      | 2026-12-16  | ✅ Verified | ❓ Untested |
| 2.0.101321      | 2026-12-14  | 🧪 Mock-tested | ❓ Untested |

What was tried on each version is recorded in [docs/phoenix-validation.md](docs/phoenix-validation.md#results-by-client-version). *Update this table after each Phoenix update verification.*

## Constraints (Non-Negotiable)

- **Never** read, store, log, or transmit user tokens, passwords, or message content beyond what a feature strictly needs in memory. **No telemetry.**
- **No** self-botting or automated actions on the user's account. What a plugin does within its permissions is not one, also when it looks automatic, as a status changing on a timer: it comes of the user's own doing, who accepted the plugin, switched it on and can switch it off at any time.
- **Do not** commit or redistribute Discord binaries, assets, or decompiled code.
- **Write our own code.** Other projects may be studied, but check licenses and ask before reusing.
- A crashing plugin **must not** take down the client where technically possible.
- A client update that breaks a hook **must** disable that hook safely.
- The user **must always** be able to start the client without the mod (safe mode), even when the mod is broken.
- Modding violates Discord's ToS. Test on a secondary account.

## For contributors

Dexcord is a local proxy, an optional native layer inside Discord and a sandboxed WebAssembly plugin runtime, written in Rust: see [docs/architecture.md](docs/architecture.md). The layout, code standards and workflow are in [docs/contributing.md](docs/contributing.md). Every change passes the quality gate:

```powershell
powershell -ExecutionPolicy Bypass -File .\dev\check.ps1
```

## License

Dexcord is free software licensed under the GNU General Public License v3.0 only (GPL-3.0-only). See `LICENSE` for the full license text.
