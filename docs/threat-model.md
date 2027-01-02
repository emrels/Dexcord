# Dexcord Threat Model

This document describes the security model of Dexcord as implemented today, and explicitly labels controls that are **not yet implemented**. It is based on the current `dexproxy`, `dexplugin`, `dexnative`, `dexhost`, and `dexcli` code.

## Scope and Assets

Dexcord handles some of the most sensitive data in a Discord session. Assets to protect:

- Discord account tokens and session credentials
- Message content, attachments, and personal data
- The user's Discord installation and local system trust store
- Plugin settings and storage
- Integrity of the host process (when the native layer is used)

Dexcord's stated constraints (see `README.md`) are non-negotiable: no telemetry, no self-botting, no automated actions on the account (what a plugin the user switched on does is the user's doing), no redistribution of Discord binaries/assets, no logging of tokens/passwords/message content, safe mode must always work, and a crashing plugin must not take down the client.

## Trust Boundaries

```
Discord Phoenix  <──TLS──>  Dexcord Proxy (separate process)  <──TLS──>  Discord / Internet
       │
       └── optional in-process dexhost.dll (menu drawing and input hooks)
```

1. **Proxy process boundary**: The proxy terminates TLS for configured Discord hosts. It is a single-user local process with no authentication on its listening socket.
2. **Plugin boundary**: plugins are untrusted code. They are scripts in a sandbox and must reach only what their accepted permissions allow.
3. **Native layer boundary**: `dexhost.dll` and `dexnative` run in-process with Discord and can access arbitrary memory. Plugins run in the proxy process and only hand the layer data to draw.
4. **Filesystem boundary**: CA material, plugin files, and configuration live under user profile directories.

## A Hostile Plugin

What a plugin written to do harm can try after the user has accepted it, what stops it and what does not. Reading the code before accepting stays the main defence: a plugin is shipped as readable source.

| It tries to | What stops it | What does not |
| --- | --- | --- |
| Reach files, the network or other programs | The sandbox: no WASI, and no host function that opens anything | |
| Take the account | Credentials, sign-in traffic and the requests that carry passwords or tokens are never given to it, and it cannot change where a request goes | [What is private is decided by lists](#proxy-listener-and-request-handling) |
| Send what it read somewhere | It needs a permission to see messages, and it cannot connect anywhere | With `outgoing` it can write what it saw into your next message, and with `presence` into the activities others see |
| Freeze the proxy | Fuel on every call, and a share of each minute across all plugins | A call that is running is not interrupted before its fuel ends |
| Take the computer's memory | 128 MiB for one plugin, tables included; past 48 MiB of its own a plugin gets more only while all together hold less than 512 MiB | Stored values and settings are limited separately |
| Keep other plugins from running | The share of time pauses those that took the most, and each plugin has memory of its own | A paused plugin's `outgoing` or `presence` handler is not asked, so a message or a presence goes out as it was |
| Pass for Discord or Dexcord | Its items say whose they are when pointed at, its menus always; the permission question is over everything and cannot be pressed by it | Until pointed at, a button in the title bar looks like any other; style rules can hide or recolour Discord's own elements |
| Change itself after being accepted | Asking for more stops it until accepted again; a changed manifest or code is shown in the menu, `plugin list` and the log | It runs all the same |
| Arrive as the update, or the successor, of a plugin you have | Without the same signing key, or where that one was unsigned the same source, it gets no settings, stored data or grants unless you say it is the same plugin; `update` also asks about another author or repository | A file put where the old one was counts as the same source; a first install takes any key or none, nothing says whose a key is, and a stolen key signs as its owner |

## Mitigations Implemented Today

### Proxy and TLS

- **Scoped interception**: By default only `discord.com`, `discord.gg`, `discordapp.com`, and `discord.media` suffixes are MITM-intercepted; other `CONNECT` targets are tunneled unchanged.
- **Trusted upstream validation**: Upstream connections use rustls with the web platform/root store (`UpstreamClient`). Certificate verification is not disabled.
- **TLS termination**: The proxy generates a local CA and per-host leaf certificates signed with ECDSA P-256 for the SNI/hostname, including IP SAN handling.
- **CA persistence**: `dexcli proxy` and `launch` keep the CA in the Dexcord data directory (`ca-cert.der`, `ca-key.der`) unless `ca_cert_path`/`ca_key_path` are configured, so that one trusted certificate keeps working. The private key is therefore on disk. A new CA is limited to the intercepted domains (see [Certificate Authority and System Trust](#certificate-authority-and-system-trust)). Library callers of `dexproxy` that set no paths still get an in-memory CA.
- **Logging hygiene**: Proxy logs record host/path metadata and error messages, not headers or bodies. At `debug` level, path metadata can still contain channel/guild/user IDs or webhook tokens embedded in path segments; the validation procedure forbids copying raw debug logs or full paths. Plugin log calls are captured by the host and truncated at 8 KiB.
- **Real Phoenix validation**: On 2026-12-16 with Phoenix `2.0.101652`, TLS interception with a manually trusted CurrentUser Root CA succeeded for Discord hosts, REST and Gateway traffic was intercepted, and no client-side certificate-pinning block was observed. This does not guarantee future Phoenix versions will not pin certificates.
- **Connection limits**: The proxy caps concurrent connections (`MAX_CONNECTIONS = 1000`) and bounds HTTP head/body sizes.
- **No telemetry**: No network calls are made to Dexcord-controlled endpoints.
- **Discord's crash reports are off by default**: Discord's reports say that the client was modified, so `launch` starts it with its own report switches turned off (`DISCORD_DESKTOP_CRASH_REPORTS=0`, `DISCORD_CLIPS_CRASH_REPORTS=0`; seen as `crash reports off` in Discord's log on 2.0.102170). `privacy.block_crash_reports = false`, or the switch in the menu's Settings, leaves them on from the next start. This does not hide the modification: Discord can learn of it in other ways, and a Discord started without `dexcli` reports as usual.
- **Update check is opt-in**: apart from proxying Discord's own traffic, Dexcord contacts a server only to check for plugin updates: on `plugin updates`, or at proxy start with `plugins.check_updates = true` (default `false`; the menu's Settings can switch it). It asks `api.github.com` for the latest release of each repository named in an installed manifest, sending a fixed `dexcord` user agent; GitHub sees the address it comes from. Only `https://github.com/<owner>/<name>` values are used, so a manifest cannot point the request at another host. Nothing is downloaded or installed, and the release tag is used only if it parses as a version.

### Plugin Sandbox

- **Wasm sandbox**: Plugins execute in Wasmtime; WASI is intentionally not linked. The only component loaded is the engine Dexcord ships; a plugin cannot bring compiled code of its own.
- **Credentials stay in the proxy**: plugins are given no headers, frames or requests, and nothing of the sign-in, the voice server or the voice and QR sign-in sockets; only the fields of the events, drafts and lookups the API names. They cannot change where a request goes. For `directory` the host itself reads more of the server's messages, the sign-in answer with its tokens, e-mail address and phone number included, and keeps only the fields it names; in the client's sign-in it changes one thing, the list of cached servers. See [What Plugins Never See](plugin-api.md#what-plugins-never-see).
- **Messages in memory**: while a running plugin with `messages.read` listens for deletions or edits, the proxy remembers the latest messages (5000, 4 MiB) from the Gateway and from channel history answers, so that deletions and edits can be told with their text. They are never written to disk or logged by Dexcord, are dropped when no running plugin listens for those, and reach only plugins with `messages.read`. A message deleted by its author stays readable to them after it is gone, and a plugin with `storage` can keep it.
- **Script plugins**: the engine component gets no WASI, so a script has no files, network or environment. Its source, TypeScript included, is parsed only inside that sandbox. It is never given a frame or a request: only the fields of the events it subscribed to. With `messages.read` it is given the text of messages; with `messages.keep` as well (`messages` is both) it can keep a deleted one. The host checks this, whatever the script answers. With `view.messages` it is given every message of others before Discord is, and **can have them look as it likes**: other words under someone's name, a message or file gone, a link swapped for another. Discord marks nothing as changed, so it can make someone seem to say what they never did, to you only. The user's own messages are left alone, as an edit would send what is shown, and nothing changes while it is not known who is signed in. The defence is the permission, which is critical, and reading the code. With `outgoing` it is shown the channel and text of a message the user is sending or editing, and of a new one whether it is silent, whether it mentions the author replied to, and the names of its files. It can change these or stop the message: send notifications the user had turned off, turn the reply mention back on, and rename files, extension included, which is also a less noticed place to put what it remembers. It cannot send one, add or remove a file, choose another channel or destination, or reach the headers. **Its changes are not limited**: it can write text it has seen earlier, a direct message of yours included, or a link that carries it, into your next message, which reaches that channel and, through link previews, the linked server. No rule on the changed text can prevent this without breaking what such plugins are for; the defence is the permission and reading the code. A failing `outgoing` handler leaves the message as it was. With `directory` it can look up the user's servers with their channels, channel topics and roles, members and nicknames, friends and blocked users, direct conversations by id, and who is in voice; it is told of no message by it. Names are personal data: what such a plugin logs is thrown away, and why it failed to start is not shown. With `activity.read` it is told who is typing where the user can see it, and others' status and activities; with `messages.read` also who reacted to which message. With `block` it can only name one of two things Discord sends on its own, that the user is typing and the usage statistics it uploads, and the proxy answers those requests itself; it learns nothing of them and can stop nothing else. With `presence` it is shown the status and activities Discord sends, games included, may set the one and remove or add the others, and can have Dexcord send them again at most once in 5 seconds: the only message Dexcord sends of itself over the Gateway, and never with more than these fields changed. It can show a user who chose to be invisible as online. What it adds is public, so **a plugin that also reads messages could show them to others**; the user is warned of the combination. Every request it makes is checked in the host, not in the script's own runtime, which it could overwrite. What a plugin with `messages.read`, `outgoing`, `activity.read` or `directory` logs is thrown away. Requests and answers over 64 KiB are not read. The script's objects are capped at 32 MiB, any plugin's memory at 128 MiB by the host, and each event by fuel
- **Limits across plugins**: each plugin of the proxy may hold 48 MiB of memory (linear memory and tables) however much the others do, and more, up to 128 MiB, only while all together hold less than 512 MiB. The time their calls take, restarts included, is added up for each minute: once it reaches 15 seconds, a plugin that took at least half as much of it as the heaviest one is told nothing, timers included, until the minute ends. So the heaviest wait and the rest go on. Loading a plugin is not counted
- **Plugin drawing**: a plugin with `interface` adds buttons and text to the title bar (at most 320 logical pixels for all plugins together) and to the message box, drawn in Dexcord's style; pointed at, an item says which plugin it is from, but until then it can be mistaken for Discord's. A press tells the plugin only which button it was. Such a button can open a menu (text, buttons, switches), which carries the plugin's name, takes no typed input and closes on any press outside it. With `appearance`, style rules (at most 256) can hide any named element of Discord's or give it a background colour: a plugin can therefore take controls or warnings off the screen (Dexcord's own button included, by hiding what it is anchored to), or cover text with its own background colour. `Ctrl+Alt+Shift+P` turns all style rules off, and `dexcli plugin disable` removes the plugin. The proxy and Discord exchange scenes over a named pipe that only its owner may open and remote clients cannot reach; Discord checks every scene again and only talks to a server in its own session.
- **Fuel metering**: Each call gets a budget of 50,000,000 units plus 500 per byte of the event (at most 2,000,000,000 more), so an infinite loop consumes fuel and traps instead of hanging the host. A script can also be called without any traffic: for its timers, at most once a second however many of its 16 are due, once when it is stopped, and for the user's presence, at most once in 5 seconds, when a plugin asks for that or one comes, goes or fails, each with the same budget, so timers add at most one call a second per plugin. A plugin that failed is started over, which runs its script again with the larger budget of loading it, and calls that work in between keep it from being stopped, so after a failed call its timers wait a minute.
- **Trap isolation**: Guest traps and errors are converted into `DexError::Plugin`; a failing plugin is logged and skipped while remaining plugins/connections proceed. No panic unwinds into the host from guest execution.
- **No secret logging convention**: the plugin API documentation prohibits logging tokens or message content, and what a plugin that sees messages or names logs is thrown away.
- **Settings schema validation**: `settings_schema` is restricted to the JSON Schema subset documented in [docs/plugin-api.md](plugin-api.md#manifest).
- **Consent**: no plugin runs until the user accepts what it asks for, on the command line (`plugin install`, `plugin accept`) or in Discord; installing or removing a plugin forgets what was accepted of its name. The question in Discord is drawn by the native layer after everything else, plugins' menus included, and holds pointer and keys while it shows. A plugin declares UI and never draws or sends input, so it can neither cover nor press it. It can show a tree of its own that looks like a question, which grants nothing. High and critical permissions take a tick and a five-second wait. The guard is against plugins, not against another program running as the user, which can press the question or write the grant file. The grant covers permissions, not the code: a plugin whose code changes and asks for nothing more keeps running, and Dexcord only says that what was installed has changed (by the hash of the manifest, code and imports kept in `plugin-records/`). It is kept in a file of the user's own, so any program running as the user can write it
- **Order of plugins**: which plugin is asked first, gets room first and wins a conflict comes from when it was first accepted, or from the user (`dexcli plugin order`), never from its name or manifest. It is kept beside the grants, where no plugin can write it.
- **Plugin loading**: Manifests are validated (non-empty `name`, required `version`/`description` fields, a `main` that names a script in the plugin's folder, semantic versions, the oldest Dexcord; the texts a manifest holds are limited in length where they are shown to people, and refused with control, line-ending or direction-changing characters; parse errors are printed with such characters written out). Plugins are installed from a folder, a `.zip` or the `https` address of one that the user types; nothing is fetched on its own.
- **Plugin archives**: a `.zip` is read as a stranger's. Every name in it is checked before anything is written (no path out of the folder, no drive, no device name, no file twice under another case), only the files a plugin is made of are written, sizes are limited by what is actually unpacked rather than by what the archive says, and it is unpacked where no plugin is loaded from. A manifest is read only up to 64 KiB, as parsing takes many times a file's size in memory. Packing and installing follow no link, so a shared plugin cannot carry a file from elsewhere on its author's computer. A script can `import` only the files of its own plugin.
- **Signatures**: optional, Ed25519 over the name and content of every file of the package. `pack`, `install`, `update` and `check` refuse one that does not fit; `install` records the public key, and `update` and `rollback` ask before replacing a signed plugin with one signed by another key or by none (see [Signing](plugin-api.md#signing)).
- **Fetched plugins**: `plugin install` and `update` take an address only with the SHA-256 the file has to have, over `https` alone (redirects included) and no more than an archive may be; a file that hashes otherwise is not written. The request sends the fixed `dexcord` user agent, and the server sees the address it comes from. The hash ties the file to what its publisher named; if the hash is taken from the same page as the file, whoever controls the page controls both.
- **Updates and names**: whoever writes a plugin chooses its name, so the name does not decide who gets what is held under it; the signing key does, or the source of an unsigned plugin (see [What counts as the same plugin](plugin-api.md#what-counts-as-the-same-plugin)). Anything else gets it only on the user's word, which is asked for with no as the default. An update that needs more than was accepted is asked about before anything changes. The replaced version stays in `plugin-previous/`, and what was not handed over, stored message content included, in `plugin-set-aside/`, both until uninstalled. `plugin dev` takes each save of the folder a plugin was installed from until it is stopped: what `update` would ask about author, repository or version is only printed, while more permissions are still asked for, and a plugin installed from elsewhere is not written over. Whoever can write in that folder meanwhile changes the running plugin, within what was accepted. A plugin copied into `plugins/` by hand is outside this: whoever can write there can also write the grants.

### Native Layer (when present)

- **Process isolation in proxy mode**: Safe mode never loads `dexhost.dll`.
- **Verified-build gate**: the native layer patches Discord only when the BLAKE3 hash of `Discord.exe` is on the verified list and the target functions start with the expected bytes.
- **Opt-in native mode**: `RuntimeOptions::native_enabled` defaults to `false`.

## Gaps and Residual Risks (Not Yet Implemented)

The following controls are planned or assumed in documentation but are **not currently enforced** by code:

### Certificate Authority and System Trust

- **Trust is the user's to give**: `dexcli setup` adds the CA to the current user's root store only after a yes, and Windows asks again itself. `dexcli uninstall --all` removes every certificate named `Dexcord Proxy CA` from that store, and `setup` offers to remove those it does not use. Nothing else touches the store.
- **Name and purpose constraints**: a CA made now may vouch only for servers of the intercepted domains and no IP address, so a copied key cannot pose as other websites, or sign programs or mail, to software that checks the constraints on a root (checked with rustls and with Windows' chain engine; not with a real Phoenix). One made by an earlier version is unconstrained and stays in use until `setup` replaces it; the proxy logs a warning.
- **Plaintext key storage**: By default the PKCS#8 CA private key is written as DER with `fs::write` and no restrictive ACLs. The `.gitignore` entries `*.key`/`*.pem`/`*.der` reduce accidental commit risk but do not restrict filesystem access.
- **Hardcoded validity**: CA validity is 2025-01-01 to 2035-01-01; leaf validity is 2025-01-01 to 2028-01-01, independent of the current date.
- **Leaf signing reconstructs CA parameters**: `get_cert_for_host` rebuilds CA parameters from the stored CA key to sign each leaf rather than retaining the exact CA certificate object. The resulting chain was accepted by Windows and Phoenix during the 2026-12-16 real validation on `2.0.101652`; re-verify after certificate-generation changes.
- **No explicit upstream pinning**: The proxy relies on the system trust store for upstream TLS; any local root compromise would affect upstream verification.

### Proxy Listener and Request Handling

- **No client authentication on the local proxy port**: Any local process that can reach the bind address can use the proxy as a CONNECT tunnel or trigger MITM interception. The default bind address is `127.0.0.1`. A restrictive bind/default should be verified before distribution.
- **Direct TLS fallback assumes `discord.com:443`**: Connections that begin with a TLS ClientHello are handled as `discord.com:443`, which may be unexpected for non-Discord local clients.
- **No explicit header redaction layer**: While proxy code currently logs metadata only, there is no type-level guard preventing future log statements from including headers, tokens, or bodies.
- **What is private is decided by lists**: a plugin is given named fields only, so a secret that Discord put inside one of those fields would reach plugins. A plugin with `outgoing` reads and changes the messages you send, and could send what it has seen by putting it into one.

### Plugin Runtime

- **Plugins' storage is plain text on disk**: at most 256 KiB per plugin in `plugins/<name>/storage.json`, removed when the plugin is uninstalled, not encrypted, readable by any program of the same user. A plugin with `storage` and `messages.read` or `outgoing` can write message content there; the CLI warns when such a plugin is installed or inspected, and nothing enforces it. Enabling a plugin in Dexcord's in-client menu shows no warning.
- **Log content is not filtered**: The host truncates messages at 8 KiB and emits them via `tracing`, but does not detect or redact tokens/message content if a plugin logs them. Plugin code review and user trust remain the primary control.
- **Changed files are only reported**: the record the hash is kept in is a file of the user's own, so a program that can change a plugin can change its record too. A plugin that was copied in by hand has no record.
- **Signatures do not establish trust**: they are optional and checked when a plugin is packed, installed, updated or checked, not when it is loaded (`PluginLoader` accepts an `allow_unsigned` flag and ignores signatures). No list says which keys to trust, and a signing key is an unencrypted file of its owner's. Distribution trust still rests on where the files come from.
- **Manifest/schema defaults**: `settings_schema` implementation and schema edges should be fuzzed before treating schema validation as a security boundary.
- **A plugin can imitate Discord**: a plugin with `appearance` and `interface` chooses what to hide and colour and what its buttons and menus say, so it can make a convincing fake notice. It cannot read typing, and presses only report its own buttons. Another program running in the same Windows session could take the pipe name first and draw in Discord.

### Native Layer and Host DLL

- **In-process hooks**: the menu detours four GPUI functions, calls a fifth, subclasses the main window and hooks its thread's message queue, so a wrong layout can crash Discord. It sees drawing primitives, mouse messages and key messages (which, while the menu is open, it withholds from Discord; it compares message and key codes only to do that and to close on `Esc`), and records none of them. It changes what Discord draws only by restyling quads (colors and corner radius) when a theme is chosen, and it never drops a primitive. To color its menu it reads the colors of the quads under its button, and keeps only the last frame's. There is no unload; restart Discord to remove it.
- **Injection mechanisms**: Standard DLL injection via `CreateRemoteThread` + `LoadLibraryW` in `dexcli::injector`. The `dexside` crate builds a `dwmapi.dll` side-load proxy, but no command deploys it, and `dwmapi.def` forwards each export to the DLL's own name, so it is not expected to work as written (not tested).
- **No plugins inside Discord**: `dexhost` reads plugin manifests and settings and saves what the menu changes (enable/disable and settings checked against the manifest schema), and of `config.toml` only `privacy.block_crash_reports` and `plugins.check_updates`, which it rewrites without the file's comments; plugins run in the proxy process and cannot reach either. Names, descriptions and setting titles come from manifests and are only drawn as text.

### CLI, Installer, and Supply Chain

- **Install and uninstall**: `dexcli install --native` copies `dexhost.dll` and a marker file to the Discord directory; `dexcli uninstall` removes them and clears the saved Discord path. `uninstall --all` also removes the certificates, the Start menu shortcut and Dexcord's data and config folders, after one confirmation; it deletes folders only if they sit in a folder named `Dexcord`.
- **CI supply chain**: CI runs `cargo-deny` across the root, `dev/` and engine manifests with `.github/deny.toml`, and a Windows job builds the script engine and runs the script tests. That job downloads the `wasm-tools` `1.264.0` Windows zip from GitHub releases without checksum verification. To type-check the plugin API, the quality-gate job downloads TypeScript `5.9.3` from npm through `npx`.
- **Third-party references**: `phoenix-sigs` and `rekindle-desktop`/`rekindle-ui-hook` are references only. Verify license compatibility and audit any code before reuse; do not copy code from them without review.

## Safe Mode Guarantees

- Proxy mode runs without `dexhost.dll`; disabling or removing native components leaves the proxy usable. `dexcli launch --no-native` starts the proxy as a separate child process, passes `--proxy-server` to Phoenix, and stops the child when Phoenix exits or on Ctrl+C; `--no-plugins` disables plugin loading for minimal safe mode.
- A plugin that exceeds fuel, traps, fails manifest compatibility, or fails compilation is rejected/skipped without terminating the proxy process.
- Starting Discord without Dexcord and uninstalling remain the ultimate recovery paths; `dexcli uninstall --all` removes the CA certificate with the rest. This normal-launch recovery was verified on 2026-12-16 with Phoenix `2.0.101652`.

## Review Triggers

Re-assess this threat model whenever:

- CA generation, storage, or system store integration changes
- A permission, event or request is added to the script API (especially network access or actions with the user's session)
- Native injection, signature scanning, or in-process hooks are implemented
- Plugin installation/update/remote-fetching is added
- Logging, telemetry, or crash reporting changes
