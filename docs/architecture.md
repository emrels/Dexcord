# Dexcord Architecture

## Overview

Dexcord uses a **hybrid architecture** combining a local proxy server with an optional native injection layer. This design ensures safe mode always works while enabling rich UI modifications when possible.

## System Components

The diagram shows the target design. Some paths are not functional yet; see [README Status](../README.md#status).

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
    │        Plugin Runtime (Wasm sandbox, JavaScript)   │
    │  events · requests · drafts · directory · scenes   │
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
- **Gateway interception**: WebSocket proxy for real-time events. No plugin is given a frame, and credentials are withheld from plugins; see [What Plugins Never See](plugin-api.md#what-plugins-never-see)
- **The server's compressed stream** (`zstd-stream`, `zlib-stream`) is one stream per connection. While a plugin that hears of the server runs, the proxy unpacks it and packs it again (`compressed.rs`), and tells the plugin the events it asked for; otherwise it passes through as it is, and is closed for Discord to resume once such a plugin is switched on. If it cannot be unpacked the connection is closed, and the client connects anew
- **Message history** (`dexplugin::history`): the latest messages, from Gateway message events and from the answers to a channel's history requests (as sent, before any plugin's view), held by the proxy while a running plugin listens for deletions or edits, so that a deletion or edit can be told with what was there. Memory only, bounded in number and bytes.
- **Views** (`dexproxy/src/plugin_interceptor/view.rs`): while a plugin with `view.messages` runs, new and changed messages and a channel's history are given to it before the client, and the proxy writes back what it set otherwise. The last few showings of each changed one are kept in memory with what it really says (`originals.rs`), which also keeps the stream unpacked (which ones were changed is also written down, `marked.rs`, since the client's own copy outlives the proxy), and a saved edit is put back onto it (`merge.rs`) before any plugin sees the request
- **Names** (`dexproxy/src/plugin_interceptor/names.rs`, `dexplugin/src/script/people.rs`): while a plugin with `view.users` runs, every dispatch and API answer is searched for accounts and members, on its way to the client and after everything else was done with it. Plugins are asked about each name once, with listed fields only, and the answer is written into `global_name`, `nick`, `avatar` or `banner`. A picture of a plugin's gets an id made of its content, marked as Dexcord's; the proxy answers the request for it on `cdn.discordapp.com` itself. The real name is put back when the client saves one it was shown, and a change of such plugins has the client sign in anew.
- **The directory** (`dexplugin::directory`): what the Gateway has told of servers, channels, roles, members, friends and voice, held by the host while a plugin with `directory` runs and answered from to scripts' lookups. Each message is read through types naming the fields taken. The client names the versions of the servers it has cached and is then told little of them, so such a sign-in is sent naming none (`full_state.rs`); a session that signed in before the plugin was on is closed, and the resume that follows is answered with "invalid session", after which the client signs in anew
- **REST interception**: HTTPS proxy for API requests
- **TLS termination**: Generates certificates on-the-fly for MITM; the CLI keeps the CA in the data directory so it can be trusted once. A new CA carries name constraints for the intercepted domains and the server-authentication purpose, so it can vouch for nothing else
- Runs as a separate process (safe, survives updates) and is started by `dexcli launch --no-native` when using safe mode
- Covered by local mock upstream tests and real Phoenix validation (2026-12-16, Phoenix `2.0.101652`, proxy-only safe mode)

### dexplugin
Plugin system infrastructure:
- **Capabilities**: which parts of the host a plugin's permissions need (`dexplugin::capability`); a manifest cannot name them
- **Plugin loader**: Discovers, validates and loads plugins; their code is `.js` and `.ts` files
- **Manifest**: `dexcord-plugin.toml` with metadata, the script to run and its permissions; schema in [docs/plugin-api.md](plugin-api.md#manifest)
- **Settings**: `dexplugin::settings::PluginSettings` and the loader provide per-plugin JSON persistence, schema validation and migration on disk. The proxy copies the stored values into each instance when it starts it, and restarts the plugins whose files changed. A plugin's storage (`dexplugin::storage`) is `storage.json` in each plugin's folder, written after a call that changed it (the watcher that reloads plugins ignores it); the interceptor holds it, so a restarted or replaced instance sees the same values
- **Budget**: `dexplugin::runtime::Budget` is what the plugins of one runtime may use together (memory through each store's limiter, time through a sum for each minute); the proxy keeps one across restarts of its plugins
- **Install records**: `dexplugin::record` keeps what was installed, outside the plugin's folder, and tells the menu, the CLI and the proxy when a plugin has changed since
- **Permission table**: `dexplugin::permission` holds each permission a plugin can ask for, with its risk, what the user is told and the part of the host it needs, and the combinations warned of
- **API table**: `dexplugin::api` lists every event and request of the script API with the permission it needs; an event also says where it comes from (Gateway frame types with the function that reads their fields and whether it can be kept, a message being sent, a message being shown, or Dexcord itself). The host refuses what is not listed, and tests keep `dexcord.d.ts`, the engine's prelude and the guide in step with it
- **Packages**: `dexplugin::package` says which files a plugin is made of, and writes and reads the `.zip` it is shared as; only those files are loaded, hashed, installed or packed (see [Files of a plugin](plugin-api.md#files-of-a-plugin)). It also makes signing keys, and signs and verifies a package (see [Signing](plugin-api.md#signing))
- **Update and rollback**: `dexcli` replaces an installed plugin's files in place, so that `storage.json` moves only when the new version may be another plugin (`dexcli/src/plugin_identity.rs`, see [What counts as the same plugin](plugin-api.md#what-counts-as-the-same-plugin); `storage.holder` is then changed first, which cuts a running instance off from the file), after checking a copy of the new version under `plugin-staging/`; the replaced version goes to `plugin-previous/<name>/` with its record, and comes back if the replacing fails (see [Updating](plugin-api.md#updating))
- **Install record**: `dexplugin::record` keeps, outside the plugin's folder, what `plugin install` installed: the folder, file or address it came from, the version, a SHA-256 of the manifest and code (every script file), the date, what it asked for and the key it is signed with. `plugin info` says whether the files still match; nothing refuses a plugin over it yet. Uninstalling keeps the record in `plugin-removed-records/`, to tell whose the settings left behind are
- **Acting on the computer**: `dexplugin::script::device` decides what a press allows and defines the `Device` trait that does it; `dexcli` implements it (`device.rs`: clipboard, `ShellExecuteW`, the save window) and gives it to the proxy. Without one, as when a plugin is only checked, every action is refused
- **Grants**: `dexplugin::grant` keeps in `plugin-grants.json`, beside the plugins' folders, what the user accepted or refused of each plugin, written by `dexcli` and by the menu. The loader hands out a plugin to run only if that covers what its manifest requires, and without the optional permissions it does not cover; a file it cannot read accepts nothing
- **Order**: `dexplugin::order` keeps the user's order of plugins in `plugin-order.json` beside them; a plugin joins at the end when first accepted. The proxy asks plugins in it and hands their scenes on in it, which is how the native layer decides between them
- **Runtime**: Wasmtime runs each plugin as an instance of one component, the engine, for sandboxed execution
- **Engine**: `crates/dexjs` is QuickJS built for `wasm32-wasip1` and made a component, `dexjs.wasm`, that every script plugin is an instance of. It imports only `host` (one JSON request, checked against the plugin's permissions) and `now-millis`; what the C library would ask of WASI is answered inside it, `random_get` by a two-line adapter. A `.ts` file has its types blanked out by `swc_ts_fast_strip` inside the engine, so the untrusted source is parsed only in the sandbox and keeps its lines and columns. Dexcord turns Gateway frames into events (`dexplugin::script`), calls the engine with their fields, and applies `keep()` itself. For `messageView` the engine is given a list of messages in one call and answers what to change of each. For `messageSend` the proxy reads the channel, text, silent flag, reply mention and file names out of a REST request that sends or edits a message (`dexproxy::outgoing`), writes back what was set otherwise, and answers a cancelled one itself with an error. There it also recognises the requests `dx.block` names, which the proxy answers without sending them. The client's presence (Gateway `op` 3) is read and rewritten by `dexproxy::presence`; the proxy remembers the last one as Discord sent it, so that it can ask the plugins again and send the result itself when a plugin asks for it, comes, goes or fails. `dev/build-js.ps1` builds it with the WASI SDK, pinned by digest. A script's timers are kept by the host (`dexplugin::script`), and the proxy calls the plugins whose timers are due (`dexproxy::plugin_interceptor`); before it switches off or replaces one that subscribed `stop`, it tells it so, unless something the plugin runs with has been taken from it

### dexnative
Draws Dexcord's own interface inside Discord:

- **Hooks**: entry detours on GPUI's `Window::draw`, `Window::draw_roots`, `Scene::insert_primitive` and `Scene::push_primitive`; the button and menu go into the main window's scene as quad and shadow primitives when `draw_roots` returns, after everything of Discord's; the `insert_primitive` detour only looks and recolors, and never adds or drops one, because GPUI replays cached views by their position in the frame (a blurred shadow under the panel). While it animates, the window is marked dirty (`WindowInvalidator::set_dirty`) so GPUI draws the next frame from its view cache; the from-scratch redraw message is only used to start an interaction and, every 16 ms, while a change of theme runs
- **Style rules**: a detour on `Interactivity::compute_style_internal`, which GPUI runs for layout, prepaint and paint, reads the element's own id out of the element (so a rule never reaches the unnamed children inside it). A name is either text written into Discord or, when it was made while running and is at most 23 bytes (as for the title bar and channel toolbar buttons), kept inside the id; a longer one made while running is on the heap and no rule reaches it. The detour then writes `display` or `background` into the computed style. Rules are swapped in only when a frame begins, so the three passes agree, and new rules ask for a from-scratch frame. A style whose bytes are not as verified is left alone
- **Themes**: the `insert_primitive` detour passes on a restyled copy of each quad (dark surfaces and the accent hue with lightness and alpha unchanged; optionally one corner radius for rounded boxes). Each rule leaves its own result alone, because GPUI replays cached primitives through the same detour. Text and icons are other primitives and keep their colors. Choosing another theme takes Discord and the menu straight over to it, in step, running past the new colors and back; cached views keep the colors they were given, so a from-scratch frame is asked for every 16 ms while that runs
- **Text**: glyphs are rasterized from Segoe UI, and icons from Segoe MDL2 Assets, and emitted as quads, so GPUI's text system is not used. The paintbrush, which that font has none of on its own, is drawn by `ui/brush.rs`
- **Title bar items**: a detour on the layout engine's `request_layout` adds one leaf of ours, as wide as the plugins' items need, to the row holding the back and forward arrows of Discord's title bar (the row with the id `title-bar` and a height of 32 that is laid out after an arrow's icon), with a copy of that icon's style. GPUI lays it out with them; `layout_bounds` then says where it landed, and Dexcord draws the items there on the layer of the bar's help and inbox buttons and takes their presses. Discord gets no new element
- **Message box items**: the same detour adds a leaf to the row of a message box's own buttons (`composer-scroller`, flex, 56 high). That row belongs to a layout tree of its own, so a detour on `Window::layout_bounds` reads where GPUI puts the row in the window and places the items from it. They are drawn while an icon of that row is painted, on its layer, so dialogs stay over them; a box that is not painted is forgotten. At most three boxes
- **Plugin menus**: a plugin hands over a small tree (`PopupNode`); Dexcord lays it out under the button it opened from (`ui/popup.rs`), draws it over Discord and takes the mouse and `Esc` for it. Discord is not involved. Presses wake the thread that talks to the proxy, which waits up to 50 ms for the plugin before it replies, so what a press changes shows at once
- **Display scaling**: the menu is laid out in logical pixels; the overlay divides pointer positions and the window size by the window's DPI scale and multiplies the quads by it, glyphs are rasterized at device size, and the title bar search grows its thresholds. A window too low for the panel shrinks it to fit. Discord's own zoom setting is not taken into account, and a second window on a monitor with another scale gets the main window's theme radius
- **Menu**: hangs under its title bar button and is modal below the title bar; while open it also keeps key presses from Discord (taken in a `WH_GETMESSAGE` hook, because GPUI takes keys before the window procedure). It opens on three tiles, Plugins, Themes and Settings (`ui/sections.rs`); the one pressed grows into a bar across all three and the panel stretches down over what belongs under it. The bar, and `Esc`, go one level up; `Esc` on the tiles, or a click outside, closes the menu. A plugin with settings, permissions or something to say of it has its own page, which slides in; the plugins keep one size across pages. The closed menu's button is painted only in frames that show Discord's help and inbox buttons, and is filed on their layer of the frame, so GPUI's own sorting puts dialogs, the settings backdrop and popovers over it, and it is absent whenever the bar is not painted (full screen). A quad at least 40% opaque or an image painted after those buttons over its place takes its presses. The window's own buttons are no reference: Discord keeps them above dialogs. A closing menu already leaves input to Discord, and pressing the button again turns it around
- **Opening**: the button stretches down and swells into the panel on springs, joined to it by a neck as wide as the button (`ui/unfold.rs`). The contents are laid out where they rest and clipped to the shape while it moves. A window too low for the highest part shrinks the whole panel, so nothing changes size between parts. `ui/wave/` holds the menu's first animation, its lights and its chime, kept for later and not used. `dump_menu_frames` in the tests and the local `dev/tools/preview.py` turn the menu into a GIF without Discord
- **Menu colors**: one flat color, that of Discord under the button. The `insert_primitive` detour composes the quads covering that point until the title bar's buttons are painted (`ui/ground.rs`; of a gradient, its color at that point), and `ui/tones.rs` derives the panel, its lines and its text from it, turning to black on a light one and shifting the theme's accent until switches keep a contrast of 3:1. Plugins' menus, title bar items and the permission question keep their fixed greys
- **Dexcord's settings**: `ui/preferences_page.rs` draws what `dexhost::preferences` reads from the configuration file and reports what is switched; `dexcli launch` names that file to Discord in `DEXCORD_CONFIG`
- **Permission questions**: `ui/consent.rs` holds the questions waiting and `ui/permission_page.rs` the permission pages. A question is painted last, over the menu, and makes the layer modal; while it shows, plugins' title-bar buttons, panels and popups take no press. `dexhost::consent` builds the questions from the permission table, looks at the plugin folders and `plugin-grants.json` every two seconds, and hands the menu new rows and questions (`dexnative::overlay::update`)
- **About a plugin**: `ui/about_page.rs` draws what `dexhost::details` gives it: how the plugin got here (`dexplugin::record::install_facts`) and what runs, apart from what its manifest says (`PluginManifest::claims`). `plugin info` reads the same two. The lines are wrapped by their measured width and cut to 20 when the plugin is read, as the menu does not scroll; the panel is longer only while the page shows
- **Input**: the main window procedure is subclassed; clicks on a visible button, and everything below the title bar while the menu is open, are not passed to Discord. Key releases and `Alt+F4` always are
- **Version detection**: `NativeLayer::initialize` accepts only builds whose BLAKE3 hash is on the verified list (currently Phoenix `2.0.102170` only); otherwise nothing is patched

### dexhost
Injected DLL (`dexhost.dll`) loaded into Discord process:
- **Bootstrap**: `DllMain` entry spawns an init thread, which checks the build, reads the installed plugins and their settings, installs the menu, writes what it changes (switches, settings, permissions, the theme, and in `config.toml` Dexcord's own two settings) and follows the plugin folders. Plugins are not instantiated inside Discord

### dexside
Side-load proxy DLL, built as `dwmapi.dll`, meant to forward DWM exports and load `dexhost.dll` from the same directory. No CLI command deploys it. `dwmapi.def` forwards each export to `dwmapi.<name>`, which is the DLL's own name, so forwarding is not expected to work as written (not tested).

### dexcli
Command-line interface (binary: `dexcli.exe`; clap display name `dexcord`) for running the proxy, proxy-only launch flow, plugin management (see [How Plugins Run](plugin-api.md#how-plugins-run); `plugin new` writes a [script plugin](plugin-api.md#script-plugins) to start from, `plugin check` reports on an author's folder (`plugin_check.rs`: the files a package takes, a start in the sandbox, and permissions compared with what `dexplugin::usage` reads in the code), `plugin dev` installs an author's folder again at each save that checks out (`plugin_dev.rs`)), a [plugin update check](plugin-api.md#update-check), a placeholder `check` command, status reporting, and native layer deployment.

`dexcli launch --no-native` resolves the Phoenix executable (`--discord-path`, `proxy.discord_path` in config, or the newest `%LOCALAPPDATA%\Discord\phoenix-*\Discord.exe`), spawns `dexcli proxy` as a separate child process, waits for the proxy listener, launches Phoenix with `--proxy-server=http://<bind>:<port>`, and terminates the proxy child on Discord exit or Ctrl+C. What plugins draw (slot items, menus and style rules) travels from the proxy to `dexhost` over a local named pipe, polled ten times a second. Enabled plugins are loaded with their settings and follow later changes; the proxy child ends with the launcher (a Windows job object) (see [How Plugins Run](plugin-api.md#how-plugins-run)); `--no-plugins` turns that off.

`dexcli launch` (without `--no-native`) does the same proxy launch and then injects `dexhost.dll` into Discord with `CreateRemoteThread` + `LoadLibraryW`. On a verified build the injected layer shows the management menu. Every launch also turns off Discord's own crash reports (see the [threat model](threat-model.md)).

`dexcli install --native` copies `dexhost.dll` and a `.dexcord-native` marker file to the Discord directory and saves the Discord path to the config. It does not deploy `dwmapi.dll`, so nothing loads the DLL on a normal Discord start.

`dexcli setup` (`setup.rs`) makes the CA if there is none, adds it to the current user's root store after a yes (`trust.rs`, the Windows certificate API; Windows asks too), offers to replace an unconstrained CA of an earlier version and to remove Dexcord CAs it does not use, and offers a Start menu shortcut that runs `launch` minimized (`shortcut.rs`).

`dexcli uninstall` removes `dexhost.dll` and the marker file and clears the saved Discord path. It does not remove the CA certificate or plugin data; `uninstall --all` removes those too, with the shortcut and the config, after listing them and asking once. `dexcli plugin uninstall` removes the plugin's folder, what it stored, the version kept from before an update and what was set aside under its name, not its settings.

See [Manual Testing](contributing.md#manual-testing) for commands and [README Status](../README.md#status) for current limits.

## Data Flow

### Proxy Mode (Safe Mode)
```
Discord → [TLS] → Dexcord Proxy → [TLS] → Discord Servers
                │
                ├── Gateway: events for plugins, kept deletions, presence (server stream unpacked)
                └── REST requests: messages on their way out, blocked requests
```

### Native Mode (Target Design)

The hooks shown below are the intended design; no registry hooks are installed today.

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

## Reaching Discord's Interface

What a plugin could be offered of Discord's own interface, as found on Phoenix `2.0.102170` (2026-12-27). None of this is part of Dexcord yet; it was tried with local probe scripts on a running client.

**Reading it: yes.** Discord publishes an accessibility tree through Windows UI Automation, readable from outside the process without injecting anything. One channel view held about 570 nodes, each with a role and bounds.

- Fixed ids name the header's title and buttons (`gdm-header-title`, `tb-pins`, `tb-members`), the message box (`chat-composer`), the user panel (`user-panel-mute`, `user-panel-settings`), the server rail (`rail-home`, `rail-guild`) and the window buttons. Messages are `chat-messages-<channel>-<message>`, which ties what is on screen to the traffic the proxy sees. Channel and member list entries have no id.
- Reading the whole tree took about 90 ms and finding one element by id about 8 ms. That is enough to place something beside an element that stays put; following one that scrolls has not been tried.
- Node names are user content (channel, people and message text), so anything built on the tree must pass plugins ids and bounds, not names.

**Naming elements from inside: yes.** While GPUI lays an element out, the window holds the element's id path, such as `root/…/workspace/app-title/…/title-bar/inbox`. One call view had 577 distinct paths containing 256 distinct names that are literals in the binary.

**Hiding: yes.** One GPUI function computes the style of an element for layout, prepaint and paint. Setting `display: none` in its result, switched only at the start of a frame, hid the server rail and the back and forward buttons and brought them back, with no crash.

- A part of the window drawn as a cached view also has its width reserved by a childless placeholder outside it. Taking that out of layout as well gave the space back: the controls beside the server rail moved left by its 72 pixels.
- For an element with content, setting `display: none` only in what layout is given panics Discord (`gpui/src/elements/text.rs:919`): text that was never measured is still painted.

**Replacing an icon: yes.** Icons are painted by asset path. Passing the paint function another of Discord's own paths drew a lock in place of the speaker of voice channels, everywhere it appears.

**Replacing text: not yet.** Handing line layout an altered copy of the text panicked Discord (`gpui_platform_windows/src/direct_write.rs`); how text travels to the shaper is not understood well enough yet.

**Making room for something new: yes** (in use since, at the other end of the bar; see the title bar items above). A layout node of our own, added to the children of the row at the right of the title bar, moved the buttons there by its width and the row's gap; they returned when it was left out again. Discord gets no new element, only space taken, so whatever goes there has to be drawn and clicked by Dexcord. Tried in that one row.

**Colouring an element: yes.** The computed style also holds the background. Setting it on one message, chosen by the message id in the element's id path, coloured that message and restored it afterwards. Measured by counting pixels of the colour in the window.

Moving and resizing Discord's elements have not been tried.

Discord's own crash reports record that the client was modified, and by what.

## Plugin Permissions

What a plugin can do, how it is accepted and what it is never given are documented in [docs/plugin-api.md](plugin-api.md#script-plugins). Security boundaries and gaps are covered in [docs/threat-model.md](threat-model.md).

## Security Model

Trust boundaries, implemented mitigations, residual risks and safe-mode guarantees are documented in [docs/threat-model.md](threat-model.md).

## Update Resilience

| Layer | Update Impact | Mitigation |
|-------|---------------|------------|
| Proxy | None (network protocol stable) | Always works |
| Native | Signatures break | The layer stays off for any unverified build |
| Plugins | API stable (a plugin names the API version it is written for) | A plugin for another version is not loaded; see [API Versioning](plugin-api.md#api-versioning) |

## Installation (Planned)

```
%APPDATA%\dexcord\Dexcord\data\   # Data directory (logs, plugins)
%APPDATA%\dexcord\Dexcord\config\ # Config directory (config.toml)
%LOCALAPPDATA%\Discord\phoenix-*\ # Discord installation (target)
```

Dexcord will install:
- `dexcli.exe` - CLI and proxy server (`dexcli proxy`)
- `dexhost.dll` - Native injection DLL
- `dexjs.wasm`, the engine plugins run in
- Plugins in `%APPDATA%\dexcord\Dexcord\data\plugins\`

`dexcli setup` prepares a computer in one step and `dexcli uninstall --all` removes what it and later use put there, all but the program itself (see [dexcli](#dexcli)).

## Safe Mode

Users can always start Discord without Dexcord: with no mod at all, or with Dexcord's proxy-only mode. `dexcli launch --no-native` runs the proxy as a separate child process and passes `--proxy-server` to Phoenix; `--no-plugins` disables plugin loading for the minimal mode. Stopping Dexcord and launching Phoenix normally restores the unmodified client (validated on Phoenix `2.0.101652`). See [Manual Testing](contributing.md#manual-testing) for commands and [README Status](../README.md#status) for current implementation status.
