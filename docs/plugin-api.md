# Dexcord Plugin API

> **Two kinds of plugin run today.** New plugins should be [script plugins](#script-plugins) in TypeScript or JavaScript; their API is still small ([not there yet](#not-there-yet)). The WebAssembly components the rest of this document describes are what the API started with and will be replaced.

## Overview

Plugins are WebAssembly **Component Model** components (`.wasm`) using the **WASM Component Model** with WIT interfaces. They run in a sandboxed Wasmtime runtime with capability-based security, per-plugin fuel limits, and trap isolation.

The contract is defined in `crates/dexplugin/wit/dexcord-plugin.wit`:

- Package: `dexcord:plugin@0.1.0`
- Host imports: `log`, `settings` (always available), plus `storage`, `timers`, `http`, `websocket` (manifest capability `web-socket`), and `ui` when the matching capability is declared
- Host-called exports: `init`, `on-gateway-message`, `on-rest-request`, `on-rest-response`

## Script Plugins

A script plugin is a folder with a manifest and readable `.ts` or `.js` files. It runs in QuickJS inside the Wasm sandbox. The whole API is described, type by type, in [`crates/dexplugin/api/dexcord.d.ts`](../crates/dexplugin/api/dexcord.d.ts); this is all of `plugins/dexcord-keep-deleted/`:

```toml
name = "dexcord-keep-deleted"
version = "0.2.0"
description = "Deleted messages stay on screen, marked in red"
main = "main.js"
api = 2
permissions = ["messages", "appearance"]

[reasons]
messages = "To hear of deletions and keep those messages on screen"
appearance = "To mark the kept messages in red"
```

```js
/** @type {import("dexcord").Plugin} */
const plugin = (dx) => {
  dx.on("messageDelete", (event) => {
    event.keep();
    dx.style({ message: event.id }, { background: "#da373c4d" });
  });
};

export default plugin;
```

**Writing one**: [Writing a Plugin](writing-plugins.md) goes from an empty folder to a `.zip`, step by step.

```bash
dexcli plugin new my-plugin       # a folder with a manifest and a working main.js
# or, in TypeScript:
dexcli plugin new --typescript my-plugin
dexcli plugin check my-plugin     # manifest, files, permissions, and whether it starts
dexcli plugin install my-plugin   # a running proxy loads it within seconds
```

With a build from source, build the engine once first (**Running one**, below). The folder also gets `dexcord.d.ts` and `jsconfig.json`, with which an editor such as VS Code checks `main.js` against the API as you type; `tsc -p my-plugin/jsconfig.json` does the same. Its button shows in the title bar once Discord runs under `dexcli launch`. `install` asks you to accept what it needs, copies only [the files a plugin is made of](#files-of-a-plugin), and refuses a plugin that is installed: after a change run `dexcli plugin update my-plugin` ([Updating](#updating)), or edit the installed copy under `plugins/` in the data directory, which the proxy reloads.

**What works today**

| Member | Permission | Notes |
|--------|------------|-------|
| `dx.on("messageCreate" \| "messageUpdate" \| "messageDelete", handler)` | `messages.read` | `keep()` on a deletion also needs `messages.keep` (without it, it throws and Dexcord logs that); it works except one the user makes in this Discord, which takes the message off the screen itself. A deletion names the message by id only |
| `dx.on("messageReactionAdd" \| "messageReactionRemove", handler)` | `messages.read` | Who reacted to which message, by ids. See [Notices](#notices) |
| `dx.on("typingStart" \| "presenceUpdate", handler)` | `activity.read` | Who is typing, and others' status and activities |
| `dx.on("voiceStateUpdate", handler)` | `directory` | Someone joined, left or moved in voice |
| `dx.on("relationshipAdd" \| "relationshipRemove", handler)` | `directory` | Friends, blocks and friend requests |
| `dx.on("guildCreate" \| "guildUpdate" \| "guildDelete", handler)` | `directory` | Servers |
| `dx.on("channelCreate" \| "channelUpdate" \| "channelDelete", handler)` | `directory` | Channels and threads |
| `dx.on("guildMemberAdd" \| "guildMemberUpdate" \| "guildMemberRemove", handler)` | `directory` | Members |
| `dx.on("messageSend", handler)` | `outgoing` | Change or stop a message you send or edit. See below |
| `dx.users.get(id)` | `directory` | A person. See [Directory](#directory) |
| `dx.users.me()` | `directory` | The one signed in |
| `dx.guilds.get(id)` | `directory` | A server, with its roles and the ids of its channels |
| `dx.channels.get(id)` | `directory` | A channel, thread or direct conversation |
| `dx.members.get(guildId, userId)` | `directory` | Someone's nickname and roles in a server |
| `dx.voice.get(userId)` | `directory` | Where someone is in voice |
| `dx.block("typing" \| "analytics")` | `block` | Keep Discord from sending it. See [Blocking](#blocking) |
| `dx.on("presenceSend", handler)` | `presence` | Change the status and activities others see. See [Presence](#presence) |
| `dx.presence.refresh()` | `presence` | Have that handler asked again |
| `dx.on("stop", handler)` | none | Just before the plugin is switched off or restarted. See [Stopping](#stopping) |
| `dx.style(target, {hidden, background})` | `appearance` | See [Style rules](#style-rules) for what they do; the newest 256 per plugin are kept |
| `dx.ui.slot("titleBar" \| "composer", render)` | `interface` | Buttons and text after the title bar's arrows, or after the message box's own buttons. See below |
| `dx.ui.menu(press, render)` | `interface` | A menu under one of those buttons. See below |
| `dx.setTimeout(run, ms)` | none | Run once, later. See [Timers](#timers) below |
| `dx.setInterval(run, ms)` | none | Run again and again until removed |
| `dx.log.info` / `warn` / `error` | none | What a plugin with `messages.read`, `outgoing`, `activity.read` or `directory` writes is thrown away |
| `dx.plugin` | none | Read only: `name`, `version`, `description`, `authors`, `tags`, `permissions` (what is held) and, if the manifest has them, `title`, `longDescription`, `license`, `homepage`, `repository`, `changelog`; `metadata` is the manifest's `[metadata]` table |
| `dx.permissions.has(name)` | none | Whether the plugin holds a permission; an optional one may have been refused |
| `dx.settings.get(key)` | none | A setting the manifest declares, of its declared type. See below |
| `dx.storage.get` / `set` / `delete` | `storage` | Values kept between runs. See below |

**Permissions**

A permission is an area or one action in it: `messages` is `messages.read` and `messages.keep` together. `dexcli plugin install` and `plugin info` list what a plugin asks for with its risk, the riskiest first.

| Permission | Risk | The plugin can |
|------------|------|----------------|
| `outgoing` | critical | read, change or stop the messages you send, and put what it has seen into them |
| `presence` | critical | read and change the status and activities others see, and put what it has seen into them |
| `messages` | high | what the next two say |
| `messages.read` | high | read all your messages, direct ones too |
| `messages.keep` | high | keep deleted messages on screen; asked together with `messages.read`, which tells of deletions |
| `activity.read` | high | see the status and activities of others, and when they type |
| `directory` | medium | see your servers, channels and roles, the people in them, your friends and blocked users, who you message directly and who is in voice |
| `appearance` | low | change how Discord looks |
| `interface` | low | add its own buttons and menus |
| `block` | low | stop Discord from showing others that you are typing, and from uploading usage statistics |
| `storage` | low | keep data on this computer |

Three combinations are warned of: with `messages.read` or `outgoing`, `storage` (it could keep copies of messages) and `presence` (it could show them to others), and `appearance` with `interface` (it could imitate Discord's warnings).

A manifest lists what the plugin cannot do without in `permissions` and the rest in `optional_permissions` (which may overlap neither with them nor with each other, as `messages` does with `messages.read`), and gives its reason for each, one line of at most 200 characters; `install` and `info` show it as the author's words. The user may refuse an optional one, and `dx.permissions.has` tells what the plugin holds.

**Accepting.** No plugin runs, whatever `enabled_by_default` says, until the user accepts what it asks for: `install` asks at once, `dexcli plugin accept <name>` asks again, and with `dexcli launch` Dexcord asks inside Discord about every plugin that has had no answer, one installed while Discord runs included. A compiled component is accepted by its `capabilities` the same way. `dexcli plugin revoke <name>` takes it back. A manifest changed to require more than was accepted stops the plugin until it is accepted again, and the question then says which of its permissions were not allowed before; a new optional permission is left out until then. What was accepted, or refused, is kept in `plugin-grants.json` beside the plugins' folders, which no plugin can write.

**Changed files.** Where an installed plugin's manifest, code or imported files are no longer what was installed, as after editing the installed copy, the plugin's line in Dexcord's menu says `Changed since it was installed`, `dexcli plugin list` and `info` say so, and the proxy logs it. The plugin runs as before; asking for more still needs a new yes.

- **On the command line** a critical permission and each optional one are asked on their own, and anything but `y` is a no.
- **In Discord** the question is drawn over everything, plugins' own panels and menus included, and takes all input below the title bar while it shows; no plugin can draw over it or press it. Optional permissions are switches that start off; `messages.keep` switches `messages.read` on with it, being of no use without. Allowing a high or critical permission (and, for a compiled component, `gateway`, `rest` or `native`) takes a ticked box and a five-second wait; a no takes neither, but no press counts in the first moment after the question appears. `Esc` puts the question off until Discord starts again, and a no is not asked again.
- **Afterwards** the `⋯` page of a plugin in the menu switches its optional permissions (a high or critical one is asked about again), takes everything back, or asks about one that is not allowed; **Permissions** on the menu's first page lists each permission and the plugins that hold it.

```toml
permissions = ["messages.read"]
optional_permissions = ["storage"]

[reasons]
"messages.read" = "To find the words you chose"
storage = "To remember them between runs"
```

**A message on its way out**

```js
export default (dx) => {
  dx.on("messageSend", (draft) => {
    if (draft.content.includes("password")) draft.cancel();
    else draft.content = draft.content.replace(":shrug:", "¯\\_(ツ)_/¯");
  });
};
```

The handler is called while Discord waits, for a new message, an edit and the first message of a new forum post. It is given:

| Field | What it is | Setting it |
|-------|------------|------------|
| `channelId`, `editing` | Where the message goes, and whether it is an edit | Read only |
| `content` | The text; empty for attachments or a sticker alone | Changes what is sent |
| `silent` | Whether nobody is notified of it | Sends it that way, or not |
| `mentionReply` | For a reply, whether its author is notified; `null` otherwise | Turns the mention on or off |
| `attachments` | `{ name }` for each file, in order | A file's `name` can be set; none can be added or removed |

An edit has `silent` `false`, `mentionReply` `null` and no `attachments`, and stays as it was in all three. A name that is a path, empty or over 255 characters is not used, and a spoiler stays one: `SPOILER_` is put in front again. Renaming changes what the channel is shown, not necessarily what Discord was told when the file was uploaded. `cancel()` sends nothing, and Discord shows the message as failed or does not save the edit. The handler sees nothing else of the request and cannot send anything by itself. **It can still leak**: it remembers what it has been shown and can put that, or a link carrying it, into a later message of yours, which the people of that channel read and Discord fetches for a preview. Give `outgoing` only to a plugin whose code you trust. It works without the native layer. A handler that throws or runs out of its budget changes nothing, and **the message goes out as it was**: do not rely on a plugin to keep something secret. A request whose body is not JSON is sent without asking.

**Settings**

The manifest declares them, one table each, at most 12, with titles of 100 characters and text defaults of 1000:

```toml
[settings.from]
type = "string"      # "string", "number" or "boolean"
title = "Text to replace"
default = ""
```

`dx.settings.get("from")` returns the user's value, or the default when there is none or it is not of the declared type, as after an update that changed the type; asking for an undeclared key throws. The user changes a setting with `dexcli plugin set <name> <key> <value>`, or, for a `boolean`, in Dexcord's menu; `dexcli plugin info <name>` shows the values. A plugin cannot change its own settings, and a change restarts it, so it reads them once when it starts.

**Storage**

With the `storage` permission a plugin keeps JSON values between runs:

```js
const runs = (dx.storage.get("runs") ?? 0) + 1;
dx.storage.set("runs", runs);
dx.storage.delete("old");
```

`get` returns `undefined` for a name that was never set. A name is at most 128 bytes, all of a plugin's names and values together at most 256 KiB, and one value must fit in a request of 64 KiB; `set` throws past any of these, or for a value JSON cannot hold. A value comes back as JSON gives it: the names in an object in alphabetical order, and half of a split character (as of an emoji cut by `slice`) as `\uFFFD`. A large value is costly to write: 60 KiB takes about a sixth of the instruction budget of a call, so keep values small or spread over several events. The values are in `storage.json` in the plugin's folder under the data directory, as plain text, written after each call of the plugin that changed them; `dexcli plugin update` and `rollback` leave them, and `dexcli plugin uninstall` deletes them with the folder. If the file cannot be written, Dexcord's log says so and the values last until Dexcord closes. A file that cannot be parsed is renamed to `storage.json.bak` and the plugin starts empty. A plugin that has `storage` together with `messages.read` or `outgoing` could keep copies of messages: `dexcli plugin install` and `info` warn of that, Dexcord cannot prevent it, so install such a plugin only if you trust its code. When such a plugin fails to start, the log does not say why, as the reason may hold a stored message; `dexcli plugin check` says it, as it gives the plugin no message and empty storage.

#### Directory

```js
export default (dx) => {
  dx.on("messageCreate", (message) => {
    const server = message.guildId && dx.guilds.get(message.guildId);
    const member = server && dx.members.get(server.id, message.author.id);
    const owner = server?.ownerId === message.author.id;
    // member?.nick, member?.roles, owner, …
  });
};
```

Each lookup gives what Discord's server has told since the client signed in, with the fields of `dexcord.d.ts` and no others, or `undefined` for what is not known. Servers, channels, roles, friends and direct conversations are known from the sign-in on. Members are known as Discord tells of them: yourself in every server, and others once the client lists them, a message or typing names them, or they join voice. At most 200,000 people and as many members are kept. What a plugin with this permission logs is thrown away, as it may name people, and why it failed to start is not shown; `dexcli plugin check` shows both.

A client that has run before names the versions of the servers it has cached, and the server then leaves out their names, roles and channels. So while a plugin with this permission runs, Dexcord has the client's sign-in name none, as on its first start: the sign-in answer is larger (2.3 MB instead of 240 KB on a test account with 21 servers), and nothing else the client sends is changed. A plugin switched on while Discord runs makes Discord connect and sign in anew, which takes a few seconds.

#### Notices

```js
export default (dx) => {
  const names = new Map();
  dx.on("guildDelete", ({ id }) => {
    const gone = dx.guilds.get(id); // still there in this handler
    names.set(id, gone?.name);
  });
};
```

These events tell what the server says happened, with ids and the fields of `dexcord.d.ts`; none can be answered or held back. They are what Discord tells this client: of members, typing and presence it tells mostly for what is open, and of reactions in large servers only for some. While a handler of a `...Delete` or `...Remove` event or of `voiceStateUpdate` runs, [lookups](#directory) still give what was there before; in every other handler they give what is new. A plugin that wants both takes `directory` too. Where Discord sends the same change twice, the event comes twice.

#### Blocking

```js
export default (dx) => {
  const typing = dx.block("typing");
  dx.setTimeout(() => typing.remove(), 3_600_000);
};
```

| Name | What is not sent |
|------|------------------|
| `typing` | That you are typing, which others see (`POST` to a channel's `typing`) |
| `analytics` | The usage statistics Discord uploads (`POST` to `/science` and `/metrics`) |

Dexcord answers such a request itself with an empty `204`, and nothing of it leaves the computer. It stays blocked while any running plugin blocks it, also while that plugin is over its share of time, and until `remove()` or the plugin stops; one left stopped after failures blocks nothing. The plugin is not told what was stopped, and no other plugin sees the request. A plugin has at most 16 blocks at once, and any other name throws.

No upload to `/metrics` has been seen from Phoenix yet. What Discord reports over its Gateway connection, such as the time a session was in use, is not part of `analytics`. Neither are crash reports: they go to another host, which Dexcord does not open, and `dexcli launch` turns them off unless `privacy.block_crash_reports` is `false`.

#### Presence

```js
export default (dx) => {
  const since = Date.now();
  dx.on("presenceSend", (presence) => {
    for (const activity of presence.activities) {
      if (activity.name === "Secret Game") activity.remove();
    }
    if (presence.activities.length > 0) presence.status = "dnd";
    presence.add({ type: "listening", name: "the rain", startedAt: since });
  });
};
```

The handler is called each time Discord tells others what the user is doing: after signing in, when the user changes the status, and when a game Discord knows starts or ends. `dx.presence.refresh()` has it asked again, as from a timer; others are told only if the result is another, within seconds and at most once in 5. When the plugin stops, Dexcord sends what it would have been without it.

- `status` is `online`, `idle`, `dnd` or `invisible` and can be set. Only what others see changes, not what this Discord shows or whether it notifies.
- `activities` lists those so far, each with `type`, `name`, `details`, `state`, `startedAt` and `remove()`; `add()` puts up to 4 more: `playing`, `listening`, `watching` or `competing`, with texts of one line and 128 characters. Pictures, buttons and streams cannot be given.
- The **custom status** is not part of this: Discord keeps it in the account's settings.
- Everyone who can see the user's activities sees what a plugin adds.
- A plugin can change the presence on a timer. Discord may see that differently: its terms can count it as automation.
- **Do not rely on a plugin to keep an activity secret**: when the handler throws, runs out of its budget, or the plugin is over its share of time, others see the presence without its changes. Dexcord asks a handler that ran out of its budget again after 5 seconds.
- A compiled `gateway` plugin sees and may change what Discord sends after the scripts have, but not what Dexcord sends again itself.
- Until the first presence after signing in, others see what Discord sent as it signed in, without activities.

#### Timers

```js
export default (dx) => {
  const every = dx.setInterval(() => dx.log.info("a minute passed"), 60_000);
  dx.setTimeout(() => every.remove(), 3_600_000);
};
```

A timer takes from 1000 milliseconds (a second) to 86400000 (a day); anything else throws, as does a seventeenth timer at once. Both return a subscription whose `remove()` cancels it. Timers that fall due together run in one call, which shares one instruction budget, and a plugin is called for them at most once a second, so a run can be late; runs missed while the plugin was busy are not made up. A handler that throws is logged and the others still run; one that runs out of the budget restarts the plugin, and its timers with it. After a call of the plugin has failed, its timers wait a minute. Timers live only while the plugin runs: they are gone when it is switched off or reloads, and when Dexcord closes. A menu cannot be opened from one, that takes a press. No permission is needed.

#### Stopping

```js
export default (dx) => {
  let presses = dx.storage.get("presses") ?? 0;
  dx.ui.slot("titleBar", () => ({ type: "button", label: "Count", onPress: () => presses++ }));
  dx.on("stop", () => dx.storage.set("presses", presses));
};
```

The `stop` handler runs when the user switches the plugin off, and before it starts again because its settings, files or permissions changed; what it saves is there for the plugin that follows. It is **not** called when something the plugin could do has been taken from it, when it is uninstalled or has failed, or when Discord or Dexcord closes, so save what matters as it happens and treat `stop` as a last chance. It has the budget of any call and nothing runs after it. If the new version then cannot start, the old one is started over. No permission is needed (saving takes `storage`).

**A button in the title bar or the message box**

```js
export default (dx) => {
  let presses = 0;
  const handle = dx.ui.slot("titleBar", () => ({
    type: "button",
    label: `Pressed ${presses}`,
    onPress: () => {
      presses += 1;
      handle.update();
    },
  }));
};
```

`render` runs when `slot` is called and on `update()`, never per frame; `null` shows nothing. It may return a `button` (`label`, `onPress`), a `text`, or a `row` of them, side by side; other node types and other fields (`icon`, `tooltip`, `color`, `size`, `gap` and the like) are refused as not available yet. A button keeps its identity by its place in the slot, so a press made while the last drawing is still on screen reaches the button now in that place. Limits: 4 slots per plugin, 8 items per slot, 32 characters per label. In the title bar all plugins together get 320 logical pixels, at the message box 160; items are placed in the user's [order of plugins](#order-of-plugins), and one that does not fit is left out. `titleBar` items sit after the back and forward arrows, at the left of the title bar. `composer` items sit after the emoji and other buttons of the message box, which gets narrower for them; with a thread open beside its channel both boxes have them (at most three boxes). Pointed at, an item says which plugin it is from. Discord's layout makes the room; Dexcord draws the items and takes their presses. Without the native layer, on a Discord version that is not verified, or in full screen, nothing shows.

**A menu**

```js
export default (dx) => {
  let on = false;
  dx.ui.slot("titleBar", () => ({
    type: "button",
    label: "Options",
    onPress: (press) => {
      const menu = dx.ui.menu(press, () => ({
        type: "column",
        gap: 8,
        children: [
          { type: "toggle", label: "Loud", on, onChange: (next) => { on = next; menu.update(); } },
          { type: "divider" },
          { type: "button", label: "Close", onPress: () => menu.close() },
        ],
      }));
    },
  }));
};
```

A menu opens from the press of a slot button and hangs under it, or above it at the bottom of the window, with the plugin's name at its top. Dexcord shows it only if the user has just pressed that button, once per press, so call `ui.menu` from `onPress`; it also closes when the title bar goes (full screen) or Dexcord's own menu opens. It may hold `column` and `row` (with `gap` and `padding`, 0 to 32), `text`, `button`, `toggle` and `divider`; at most 64 nodes, 4 deep, lines of 100 characters. One menu is open at a time across all plugins. Pressing outside it, `Esc` or dragging the window closes it, and that press does nothing else in Discord (another plugin button is still pressed). What does not fit in the window is cut off; there is no scrolling.

### Not there yet

`dexcord.d.ts` declares only what works, so your editor marks the rest. These are planned:

- The text of a deleted message, and of a message before its edit (the fields are absent).
- `dx.icons.replace`: one of Discord's icons in place of another.
- `dx.fetch`, with the `network` permission (a manifest that asks for it is refused): HTTPS to hosts listed in the manifest, without Discord's credentials, never to Discord's own hosts or webhooks, and not together with `messages.read` or `outgoing`.
- A `userPanel` slot, in the panel with the user's name.
- In menus: a text input and submenus. In slots and menus: icons, tooltips, text sizes and colours, and row backgrounds.

Apart from the message fields, using one throws an error.

**How it behaves**

- A plugin never sees a Gateway frame or changes one. Dexcord reads the frame, calls the handlers with the fields of the event, and drops a deletion itself when one of them kept the message.
- Handlers are synchronous. One that throws keeps nothing; rules it had already added and values it had already stored stay. An `async` handler counts as returned at its first `await`, or when it throws, which only rejects its promise: what it asked before that stands. One that runs out of its instruction budget is stopped, the plugin restarts with nothing remembered but its storage, and after three failures in a row it stays stopped.
- With several plugins, they are called in turn, in the user's [order](#order-of-plugins).
- It can `import` [its own files](#files-of-a-plugin) and nothing else, and it has no files, network or environment.

#### Files of a plugin

`main` is the file that runs, named exactly as it is on disk; it may not be a `.d.ts` file. Every `.ts` and `.js` file of the folder is part of the plugin, and one imports another by a path from itself, with the extension:

```ts
import { greet } from "./lib/greet.ts";
import type { Settings } from "../types.ts";
```

Nothing else can be imported: no package, and no path out of the folder. `.d.ts` files, files and folders whose name begins with a dot, `node_modules`, folders named as the files of storage (`storage.json`, `storage.json.bak`, `storage.tmp`) and links are not part of the plugin. A plugin may have 64 script files of 2 MiB together. Every `.ts` file has to parse, imported or not.

#### Sharing

```bash
dexcli plugin pack my-plugin                 # writes my-plugin-0.1.0.zip here
dexcli plugin install my-plugin-0.1.0.zip    # or a folder
```

Packing and installing take only these:

| File | Limit |
|------|-------|
| `dexcord-plugin.toml`, at the top | 64 KiB |
| The script files above, or the component as `plugin.wasm` | 2 MiB of scripts |
| `README.md`, `LICENSE`, `LICENSE.md`, `LICENSE.txt`, at the top | 256 KiB each |
| The PNG file the manifest names as `icon`, at the top | 256 KiB |
| `dexcord-plugin.sig`, at the top (see [Signing](#signing)) | 4 KiB |

A link in the place of one of these files is refused, not followed: it could lead to a file that was never meant to be shared. Any tool may make the `.zip`, Windows PowerShell's `Compress-Archive` included, as long as `dexcord-plugin.toml` is at its top.

An archive is at most 32 MiB, also unpacked, and lists at most 512 files. Other files in it are left out; one that names a place outside its folder, a device or the same file twice is refused whole. It is as trustworthy as whoever you got it from, signed or not, and `install` asks you to accept what it needs like any other.

`pack` prints the SHA-256 of the `.zip`. Publish it beside the file, as on a release page: with it others install straight from the address.

```bash
dexcli plugin install https://github.com/me/my-plugin/releases/download/v0.1.0/my-plugin-0.1.0.zip --sha256 <hash>
```

An address is fetched over `https` only, redirects included, no more than 32 MiB of it, and only a file with that hash is taken; `--sha256` with a `.zip` on disk checks it the same way. The address is kept in the record of the installation, so it may not hold a password. The hash says that the file is the one its publisher named, not that the publisher is to be trusted.

#### Signing

A signature is optional. It does not say who you are; it lets Dexcord tell your next version from one somebody else made under the same name.

```bash
dexcli plugin keygen my-plugins.key                    # once, outside any plugin's folder
dexcli plugin pack my-plugin --key my-plugins.key      # the .zip holds dexcord-plugin.sig
```

The signature (Ed25519) covers the name and content of every file of the package. Dexcord shows a key by its fingerprint, 16 hexadecimal digits that `keygen` and `pack --key` print, and `check` for a folder that holds a signature; publish it where people can compare it.

- A signature that does not fit the files is refused by `pack`, `install`, `update` and `check`. To change an unpacked signed plugin, sign it again with your own key or delete `dexcord-plugin.sig`.
- `install` records the key, and `plugin info` and the menu show its fingerprint.
- `update` and `rollback` ask you to confirm a version signed with another key, or not signed at all, where the installed one is signed. Saying yes records the new key, or none; `update` then also asks whether it is [the same plugin](#what-counts-as-the-same-plugin).
- A first version is taken with whatever key it has, and a plugin that gains a signature is not warned of.

The key is a file that is not encrypted: anyone who reads it can sign as you. If it is lost, make another and say so to your users, who will be asked once.

#### Updating

```bash
dexcli plugin update my-plugin-0.2.0.zip     # a folder or an address too, as for install
dexcli plugin rollback my-plugin             # back to the version that was replaced
```

`update` replaces the files of the installed plugin of that name. For [the same plugin](#what-counts-as-the-same-plugin), what it stored, its settings, its place in the order and whether it is switched on stay. A version that needs more than you accepted is asked about before anything changes, and if you say no the installed version stays; a permission the new version no longer asks for is no longer granted. It asks you to confirm when the new version may not be the same plugin: it comes from another folder, file or address (another release of the same GitHub repository does not count), or names another author or repository; also when its version is lower, you edited the installed files, or it is not [signed](#signing) with the key the installed one is.

The replaced version is kept whole, your own files in its folder included, one for each plugin, and `rollback` swaps it with the installed one; twice brings you back. Files are moved, not deleted, so an update that fails, as when another program holds the folder, leaves the installed version as it was. A plugin folder that is a link is neither updated nor rolled back. Between versions of the same plugin, stored values are not rolled back, so a version should still read what a later one wrote. `uninstall` removes the kept version too.

#### What counts as the same plugin

A name does not make two plugins one, since whoever writes a plugin chooses it. Dexcord takes a new one for the installed one, or for the one uninstalled before, when it is [signed](#signing) with the same key or, where that one was not signed, comes from the same place: the same folder, file or address, or another release of the same GitHub repository. Manifest texts, such as the author, prove nothing.

- `update` asks whether a version that may be another plugin is the same one. Unless you say yes, it gets none of the settings, stored data and permissions of the one it replaces, and no place in the order; it asks for permissions as a new plugin does. `rollback` then gives the replaced version its own back.
- `uninstall` keeps settings. `install` gives them to the same plugin alone.
- What is not handed over is moved to `plugin-set-aside/<name>/` in the data directory, and `dexcli` says where. Uninstalling the plugin of that name deletes it. A running instance of the replaced plugin reaches the storage no more. `rollback` does not bring back what was set aside from a plugin that was copied in by hand.

#### Order of plugins

The user has one order of plugins. A plugin takes the last place when it is first accepted, so no name puts it ahead; `dexcli plugin order` shows the order, and `dexcli plugin order <name>...` puts the named ones first. A running Dexcord applies a change within seconds. A plugin cannot read or change it.

| Two plugins | What happens |
|-------------|--------------|
| hear the same event | Both are called, the first first |
| hear of a deletion, one or both calling `keep()` | Every script plugin is told of it (unless a compiled plugin before it drops the frame); the message stays if any of them keeps it |
| handle the same message being sent | The first is asked first and the next sees what it made of it; once one cancels, no other is asked |
| colour the same element or message | The first wins; a rule for one message goes over a rule for every element of a name |
| hide the same thing | It is hidden: no plugin shows what another hides |
| put items in a row that has no room for both | The first gets the room |

**TypeScript**: a `main` ending in `.ts` runs as it is, with no build step. The engine blanks the types out inside the sandbox, so an error names the line and column of your own file (a mistake in the TypeScript is logged even for a plugin whose other reasons are hidden). Nothing is type-checked there; your editor does that with the `tsconfig.json` of `plugin new --typescript`. Only syntax that is nothing but a type can be used: `enum`, `namespace` with values and constructor parameter properties are refused, and an import of types is written `import type { … }`, not `import { type … }`.

**Running one**: build the engine with `powershell -ExecutionPolicy Bypass -File dev/build-js.ps1` (it puts `dexjs.wasm` next to the built programs; build it again after updating Dexcord, as the two change together), then `dexcli plugin install plugins/dexcord-keep-deleted` and accept what it asks for.

## Current Status

- The runtime (`dexplugin::runtime`) uses Wasmtime's Component Model API with async support and fuel metering.
- The bundled `dexcord-logger` plugin implements the WIT `Guest` trait with `wit-bindgen`. Building it with `cargo build --target wasm32-unknown-unknown --release` produces a core WebAssembly module, which is then converted to a **validated Component Model component** using `wasm-tools component new` and `wasm-tools validate`. CI builds and validates both `dexcord-logger` and `dexcord-gateway-test` component artifacts.
- `plugins/dexcord-gateway-test/` is the loadable Component Model fixture plugin used for real Phoenix validation. It builds as a core module, is converted with `wasm-tools component new`, validated with `wasm-tools validate`, and can be loaded by `dexplugin`/`dexproxy` (see [Building](#building)). CI builds and validates its component artifact and runs `cargo-deny` on its workspace.
- `plugins/dexcord-no-analytics/` is a `rest` plugin that replaces the bodies of Discord's `/science` and `/metrics` uploads with empty lists, keeping only the upload's own `token` (without it Discord answers `401`); each of the two is a setting. `/science` is verified on real Discord (2026-12-26, answered `204`); no `/metrics` upload was seen.
- `plugins/dexcord-panel/` draws its own window: a corner button opens a panel counting Gateway frames (see [Plugin UI](#plugin-ui)). It is off until enabled.
- `plugins/dexcord-message-editor/` rewrites a message you send or edit by your own `from => to` lines (setting `rules`, edited in the settings file). It never logs content or sends anything itself, and is off until enabled. Verified on real Discord (2026-12-26); Discord's own emoji autocomplete can take over a `:name:` rule such as `:shrug:` before it is sent.
- `plugins/dexcord-keep-deleted/` is a [script plugin](#script-plugins) that keeps a deleted message on screen on a red background. It uses ids only, marks the newest 256, and also keeps messages you delete yourself. Without the native layer (`--no-native`, or a Discord version that is not verified) the messages still stay but **look like any other**. It is off until enabled.
- `plugins/dexcord-theme/` and `plugins/dexcord-ui-hider/` are early `extern "C" fn init` stubs without WIT bindings; they are not loadable Component Model plugins yet.
- `ui` plugins draw through `set-scene` (see [Plugin UI](#plugin-ui)). The `native` capability has no host interface; plugins that declare it are rejected. Plugin drawing is verified on the real client (2026-12-26, `dexcord-panel`).
- `dexcli proxy` and `launch` load every enabled script plugin, and every enabled component that has the `gateway`, `rest` or `ui` capability; a plugin that fails to instantiate is logged and skipped.
- A running proxy looks at the plugin and settings directories every two seconds and, once they have stayed the same that long, applies what changed: enabled or disabled, installed, removed or reconfigured. Only changed plugins restart; what such a plugin held in memory is gone. If the new version cannot start, the running one stays.
- A plugin that traps is restarted on its next event (a script that has set timers, within a second), keeping its settings and storage, and is left stopped after three failures in a row. The event that trapped it passes through unchanged. Each event gets 500 units of fuel per byte (at most 2,000,000,000) on top of the fixed budget.
- A plugin may hold 128 MiB of memory, of which it always gets 48 MiB; past that it grows only while all plugins together hold less than 512 MiB, and otherwise fails as when out of memory. Their calls share 15 seconds of each minute: once it is used up, the plugin that took the most, and any that took at least half as much, are told nothing until the minute ends, so a message being sent or a presence goes out without asking them, and their timers run afterwards.

## What Plugins Never See

Credentials stay in the proxy. This holds for every plugin, whatever its capabilities:

- **Headers**: `authorization`, `cookie`, `set-cookie`, `proxy-authorization`, `x-fingerprint`, `x-discord-mfa-authorization`, `x-captcha-key`, `location` and `refresh` are not in the envelopes. They travel on unchanged, and a plugin cannot set them.
- **Destination**: `method`, `uri` and `host` are read-only. What a plugin returns for them is ignored. A response's status may be changed to a `2xx`, `4xx` or `5xx` one only (anything else refuses the whole answer), and its reason phrase is never the plugin's.
- **Other hosts**: REST exports see only `/api/` on `discord.com`, `ptb.discord.com` and `canary.discord.com`, not the updater, the file CDN or the status page.
- **Private requests**: no export is called for a request, or its answer, whose path has an `auth`, `mfa`, `oauth2`, `connections`, `webhooks`, `phone-verifications`, `distributions`, `modules`, `module-assets` or `updates` segment, which changes your own account (anything but `GET` under `users/@me`), or whose JSON body has a `password`, `new_password` or `code` field. An answer whose JSON body has a `token` field is not shown either.
- **Gateway tokens**: the client's Identify (`op` 2) and Resume (`op` 6) frames, and `READY`, `VOICE_SERVER_UPDATE` and `STREAM_SERVER_UPDATE` from the server, pass without being shown.
- **The server's messages**: Dexcord reads them for the [directory](#directory) and for script [notices](#notices), which carry only the fields `dexcord.d.ts` names; no plugin is given one of those. Of the compressed stream, only message events (`MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE`, `MESSAGE_DELETE_BULK`) are shown, unpacked, to plugins with `gateway`. Every other message arrives as an empty payload, like any binary frame.
- **Other sockets**: only the main Gateway (`gateway*.discord.gg`) reaches plugins, not voice or QR sign-in sockets.

Request and response bodies of everything else are shown as they are, including message content. The `/science` upload carries an analytics `token` in its body, which `dexcord-no-analytics` has to keep.

## Plugin Structure

```
plugins/dexcord-logger/
├── Cargo.toml                  # Standalone workspace, cdylib, wit-bindgen dependencies
├── build.rs                    # Generates Rust bindings from the plugin's WIT world
├── src/lib.rs                  # Plugin entry point and WIT Guest implementation
├── dexcord-plugin.toml         # Manifest
└── wit/
    ├── dexcord-logger.wit      # Plugin world
    └── dexcord-plugin/         # Copy of the host contract used during build
        └── dexcord-plugin.wit
```

The Component Model fixture `plugins/dexcord-gateway-test/` follows the same layout with a `gateway-test` world (`wit/dexcord-gateway-test.wit` and the copied `dexcord-plugin.wit` contract). It imports `log` only.

There is no separate `settings.schema.json`; the settings schema lives in the manifest as a JSON Schema subset expressed in TOML.

## Manifest

The manifest file is `dexcord-plugin.toml`. Field names, defaults, and validation come from `dexplugin::manifest::PluginManifest`:

| Field | Required | Default | Notes |
|-------|----------|---------|-------|
| `api` | No | `2` | Script plugins only: the [script API version](#api-versioning) the plugin is written for |
| `permissions`, `optional_permissions`, `reasons` | No | — | Script plugins only: what they ask for and why; see [Script Plugins](#script-plugins) |
| `name` | Yes | — | Unique identifier of letters, digits, `-` and `_`, at most 64; kebab-case recommended |
| `version` | Yes | — | Semantic version, validated |
| `description` | Yes | — | One line, at most 300 characters |
| `author` | No | — | At most 100 characters |
| `repository` | No | — | Web address; a GitHub one enables the [update check](#update-check) |
| `capabilities` | No | `[]` | Serde kebab-case capability names: `gateway`, `rest`, `ui`, `native`, `http`, `storage`, `timers`, `web-socket` (the WIT interface name remains `websocket`) |
| `entry` | No | `"init"` | Runtime uses the final `::` segment as the WIT export name (`"my_plugin::init"` → `"init"`) |
| `icon` | No | — | A PNG file at the top of the plugin's folder, at most 256 KiB; shipped with it, not shown anywhere yet |
| `wasm_file` | No | — | Optional explicit component file name, in the plugin's folder; otherwise the loader tries `plugin.wasm`, `<name>.wasm`, and `<name_with_underscores>.wasm` |
| `min_api_version` | No | `"0.1.0"` | Inclusive lower bound (`api >= min`) |
| `max_api_version` | No | — | Optional exclusive upper bound (`api < max`) |
| `enabled_by_default` | No | `true` | Whether it is switched on; no plugin runs before the user accepts it |
| `settings_schema` | No | — | JSON Schema subset as a TOML table/inline table |
| `settings_version` | No | `1` | Raise when stored settings must be migrated; see below |
| `default_settings` | No | — | Optional defaults table |
| `title`, `long_description`, `authors`, `license`, `homepage`, `tags`, `changelog`, `min_dexcord_version`, `[metadata]` | No | — | See [About a plugin](#about-a-plugin) |

Example:

```toml
name = "my-plugin"
version = "0.1.0"
description = "Does something useful"
author = "Your Name"
repository = "https://github.com/example/my-plugin"
capabilities = ["gateway", "rest"]
entry = "my_plugin::init"
min_api_version = "0.1.0"
# max_api_version = "0.2.0"
enabled_by_default = true
# wasm_file = "my_plugin.wasm"
# default_settings = {}

[settings_schema]
type = "object"
additionalProperties = false

[settings_schema.properties.some_setting]
type = "string"
default = "value"
```

### About a plugin

Optional, for people to read; none of it gives a plugin any right.

| Field | Holds |
|-------|-------|
| `title` | Name shown to people, at most 64 characters; `name` stays what the plugin is known by |
| `long_description` | Up to 8000 characters, in several lines |
| `authors` | Up to 8 of `{ name, url }`, beside or instead of `author`; `url` is optional |
| `license` | At most 64 characters, such as an SPDX identifier |
| `homepage` | Web address |
| `tags` | Up to 8, each up to 24 small letters, digits and `-` |
| `changelog` | Up to 8000 characters |
| `min_dexcord_version` | The oldest Dexcord the plugin runs on; an older one does not load it |
| `[metadata]` | The plugin's own values, at most 8 KiB as JSON; no dates |

```toml
title = "My Plugin"
authors = [{ name = "Your Name", url = "https://example.com" }]
license = "GPL-3.0-only"
tags = ["chat"]
min_dexcord_version = "0.1.0"

[metadata]
emoji = "wave"
```

Every text of a manifest may go to a terminal or the screen, setting titles and defaults included: a manifest with control characters, line separators or characters that change the reading direction in them is refused (line breaks and tabs are allowed in the two long texts and in setting values). Web addresses are `http://` or `https://`, at most 300 characters.

Keys come before the first `[table]` of a TOML file, or they belong to that table. `min_dexcord_version` and the rest of this section are stored and checked; `dexcli plugin info` shows them as the plugin's own claims, apart from what Dexcord knows of it; the menu shows the same two parts on the page **About** of a plugin's `⋯` page, cut after 20 lines. `dexcli plugin list <text>` finds plugins by name, title or tag. A script plugin reads them, except `min_dexcord_version`, as [`dx.plugin`](#script-plugins).

### Settings

A script plugin declares its settings in `[settings]` tables (above); what follows about `settings_schema` is for component plugins, though storage and the menu work the same for both.

Every property of `settings_schema` is one setting. Its value is the stored one, else the one in `default_settings`, else the property's own `default`. A plugin reads it with `settings.get`: strings as they are, everything else as JSON (`"true"`, `"3"`). Values are stored in `plugin-settings/<name>.json` in the data directory and read by the proxy when it starts and whenever they change.

The in-client menu offers a settings page for a plugin with at least one property, labelled with the property's `title` (or its name):

| Property | Control |
|----------|---------|
| `type = "boolean"` | switch |
| `enum` | button that steps through the values |
| `type = "integer"` with `minimum` and `maximum` | `-` / `+` |
| anything else | shown, changed with `dexcli plugin set` or in the settings file |

When the stored settings are older than `settings_version`, loading keeps the stored values, adds new defaults, drops keys a schema with `additionalProperties = false` no longer declares, and keeps the previous file as `<name>.json.bak`. If the result does not satisfy the schema, the file is left unchanged and an error is logged.

The manifest is parsed as TOML. YAML syntax inside a TOML value is invalid. Supported settings-schema keywords are `type`, `properties`, `required`, `additionalProperties`, `items`, `enum`, `minimum`, `maximum`, `minLength`, and `maxLength`.

### Update Check

`dexcli plugin updates` compares each installed plugin's `version` with the tag of the latest release of its `repository` (`1.2.0` or `v1.2.0`) and prints the release page of a newer one. Only `https://github.com/<owner>/<name>` repositories are asked. Nothing is downloaded or installed. To have the proxy log newer versions when it starts, set in `config.toml`:

```toml
[plugins]
check_updates = true
```

A repository that holds several plugins has one latest release, so their versions must move together.

### API Versioning

Script plugins declare `api` (today `2`, also what a manifest without it means). A plugin written for another version is not loaded or installed, and the reason says which side needs the update. Within a version things are only added; removing a member, or changing what it does, makes a new version. Once Dexcord has releases, the version before keeps working for at least one of them.

Component plugins declare a range of WIT versions instead:

- The runtime ships WIT version `0.1.0` (`dexplugin::runtime::WIT_VERSION`).
- `min_api_version` is inclusive: `api >= min_api_version`.
- `max_api_version` is exclusive: `api < max_api_version`.
- Missing or invalid semantic versions fail validation or compatibility checks.

## Capabilities

| Capability | Description | Layer | Risk | Runtime status |
|------------|-------------|-------|------|----------------|
| `gateway` | Read, modify, or suppress Gateway WebSocket frames | Proxy | Low | Host-backed; plugin proxies invoke `on-gateway-message` if present |
| `rest` | Read or modify REST requests/responses | Proxy | Low | Host-backed; plugin proxies invoke REST exports if present |
| `http` | External HTTP requests | Proxy | Low | WIT import registered; returns `{"error"}` because transport is not wired |
| `storage` | Key-value storage | Both | Low | WIT import registered; per-instance in-memory map for component plugins, kept in a file for [script plugins](#script-plugins) |
| `timers` | Clock access (`now-millis`) | Both | Low | WIT import registered |
| `web-socket` | External WebSocket connections | Proxy | Medium | WIT import registered; returns `{"error"}` because transport is not wired |
| `ui` | Draw its own panels and buttons over Discord, hide or colour parts of it | Any (drawn only with the native layer) | High | Implemented; see [Plugin UI](#plugin-ui) |
| `native` | Direct access to Discord's memory | Native | Critical | Not provided: no host interface |

`log` and `settings` are always available and do not require a capability. The runtime registers only the host-import interfaces matching declared capabilities, so a plugin that imports an undeclared interface fails instantiation.

Plugins that declare `native` are rejected when `RuntimeOptions::native_enabled` is `false` (safe/proxy mode). `PluginProxyInterceptor` runs plugins with `gateway`, `rest` or `ui`, and skips those that require native access.

A plugin is called with Gateway frames only if it has `gateway`, and with requests and answers only if it has `rest`, whatever it exports.

## WIT Contract

Full contract: `crates/dexplugin/wit/dexcord-plugin.wit`.

```wit
package dexcord:plugin@0.1.0;

interface log {
  // level: 0=trace, 1=debug, 2=info, 3=warn, 4=error
  log: func(level: u32, message: string);
}

interface settings {
  get: func(key: string) -> string;
  set: func(key: string, value: string);
}

interface storage {
  get: func(key: string) -> string;
  set: func(key: string, value: string);
  delete: func(key: string);
}

interface timers {
  now-millis: func() -> u64;
}

interface http {
  request: func(request: string) -> string;
}

interface websocket {
  connect: func(url: string) -> string;
  send: func(id: string, payload: string) -> string;
  close: func(id: string);
}

interface ui {
  set-scene: func(scene: string) -> string;
}

world plugin {
  import log;
  import settings;
  import storage;
  import timers;
  import http;
  import websocket;
  import ui;

  export init: func();
  export on-gateway-message: func(direction: string, payload: string) -> string;
  export on-rest-request: func(request-json: string) -> string;
  export on-rest-response: func(response-json: string) -> string;
}
```

### Host Interface Behaviour

- **`log`**: levels `0`=trace, `1`=debug, `2`=info, `3`=warn, `4`=error (other values map to error). Messages are truncated at 8 KiB. Never log tokens or message content.
- **`settings`**: plugin-scoped string key/value map; missing keys return an empty string. The proxy fills it from the stored settings when it starts a plugin (see [Settings](#settings)); what a plugin writes with `set` stays in memory and is not persisted.
- **`storage`**: same string key/value semantics plus `delete`, gated by the `storage` capability.
- **`timers`**: `now-millis` returns milliseconds since the Unix epoch.
- **`http`**: per the WIT comment, the request envelope is JSON `{"method","url","headers","body"}` and the response envelope is `{"status","headers","body"}` or `{"error"}`. In the current build the transport is not wired, so calls return an error envelope (`{"error": ...}`).
- **`websocket`**: `connect`/`send` return JSON envelopes; in the current build the transport is not wired and calls return `{"error": ...}`. `close` is a no-op.
- **`ui`**: `set-scene` replaces what the plugin shows, its panels and its [style rules](#style-rules); presses come back through the `on-ui-event` export. See [Plugin UI](#plugin-ui).

## Entry Point and Exports

The runtime looks up the manifest `entry` export (default `init`) and calls it once after instantiation. The call is fuel-metered and traps are reported as `DexError::Plugin`.

### Gateway Interception

`on-gateway-message(direction, payload) -> string` is called for each frame when the plugin has the `gateway` capability and the `on-gateway-message` export:

- `direction` is `"c2s"` (client to server) or `"s2c"` (server to client).
- `payload` is text for WebSocket text frames, base64 for ping/pong frames and empty for binary frames; close/frame messages bypass plugin interception.
- Discord compresses what its server sends. While a plugin with `gateway` is running, the proxy unpacks that stream: **message events** (`MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE`, `MESSAGE_DELETE_BULK`) are then shown as text, and returning an empty string keeps one from reaching Discord. Keeping a `MESSAGE_DELETE` leaves the message on screen until Discord loads the channel again. For all other server messages a plugin only learns that one arrived.
- Whether the stream is unpacked is settled when Discord connects. When a plugin that reads it is enabled later, the proxy closes the connection within a second of loading it and Discord resumes on a new one, which the plugin sees.
- Return the (possibly modified) payload, or an empty string to suppress a text frame. What is returned for a binary frame is ignored. For ping/pong frames an empty result leaves the frame unchanged.
- The proxy handler preserves the original frame type: text results are sent as text frames, and ping/pong results are base64-decoded back to their original frame kind. Invalid base64 for a ping/pong result is logged and the frame is left at the state produced by earlier plugins.
- A plugin trap or error is logged and the frame continues with the remaining plugins.

### REST Interception

`on-rest-request(request-json)` and `on-rest-response(response-json)` are called when the plugin has the `rest` capability and exports them. Return the modified JSON envelope, or an empty string to leave it unchanged. Of a request only `headers` and `body` can be changed; see [What Plugins Never See](#what-plugins-never-see).

Request envelope (JSON):

```json
{
  "method": "POST",
  "uri": "/api/v9/channels/1/messages",
  "host": "discord.com",
  "headers": { "content-type": "application/json" },
  "body": "<base64>"
}
```

Response envelope (JSON):

```json
{
  "status": 200,
  "reason": "OK",
  "headers": { "content-type": "application/json" },
  "body": "<base64>"
}
```

Headers are serialized as string maps (only valid UTF-8 header values are forwarded). Request/response bodies are base64-encoded. No real Discord message or token data should be logged.

## Rust Plugin Implementation (wit-bindgen Flow)

Plugins use `wit-bindgen` macros (`Guest` trait) and a `build.rs` that compiles the plugin WIT world. The bundled logger's `build.rs` parses `wit/` and generates `generated.rs` for the `logger` world.

Declare `wit-bindgen` with `default-features = false, features = ["macros", "realloc"]`: its default `std` feature clashes with the `#[panic_handler]` of a `no_std` plugin. Keep the `wit-bindgen*` and `wit-parser` crates on matching releases.

Skeleton (`src/lib.rs`):

```rust
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::format;

#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

use generated::{Guest, export};
use generated::dexcord::plugin::log;

struct MyPlugin;

impl Guest for MyPlugin {
    fn init() {
        log::log(2, "my-plugin: initialized");
    }

    fn on_gateway_message(direction: String, payload: String) -> String {
        // Log metadata only; never log payload content or tokens.
        log::log(2, &format!("my-plugin: gateway [{}] {} bytes", direction, payload.len()));
        payload
    }
}

export!(MyPlugin with_types_in generated);
```

The plugin's WIT world only needs the imports and exports it actually uses, for example:

```wit
package dexcord:logger@0.1.0;

use dexcord:plugin/log@0.1.0;
use dexcord:plugin/settings@0.1.0;

world logger {
    import log;
    import settings;

    export init: func();
    export on-gateway-message: func(direction: string, payload: string) -> string;
}
```

## Example: Logger Plugin

`plugins/dexcord-logger/` is the reference implementation:

- `capabilities = ["gateway"]`, `entry = "dexcord_logger::init"`, `min_api_version = "0.1.0"`.
- On init, logs `"dexcord-logger: plugin initialized"`.
- On each gateway frame, logs only direction and byte length (never payload content) and returns the payload unchanged.
- Build script uses `wit-bindgen-core`, `wit-bindgen-rust` and `wit-parser` to generate bindings for the `logger` world.

Do not copy logging patterns that include message content, tokens, or raw payloads.

## Building

Plugins build as `wasm32-unknown-unknown` core modules and must be converted into Component Model components before `PluginRuntime`/`PluginLoader` can load them.

Both `plugins/dexcord-gateway-test` and `plugins/dexcord-logger` demonstrate the full build-to-component flow (`wasm-tools` `1.264.0` is installed in CI):

```powershell
# Build gateway-test component
cargo build --manifest-path plugins/dexcord-gateway-test/Cargo.toml --target wasm32-unknown-unknown --release --locked
$out = 'plugins\dexcord-gateway-test\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_gateway_test.wasm" -o "$out\dexcord_gateway_test.component.wasm"
wasm-tools validate "$out\dexcord_gateway_test.component.wasm"

# Build logger component
cargo build --manifest-path plugins/dexcord-logger/Cargo.toml --target wasm32-unknown-unknown --release --locked
$out = 'plugins\dexcord-logger\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_logger.wasm" -o "$out\dexcord_logger.component.wasm"
wasm-tools validate "$out\dexcord_logger.component.wasm"
```

Output: core modules (`dexcord_gateway_test.wasm`, `dexcord_logger.wasm`) and validated Component Model components (`dexcord_gateway_test.component.wasm`, `dexcord_logger.component.wasm`, header `00 61 73 6d 0d 00 01 00`). Install a locally built component as `plugin.wasm` beside `dexcord-plugin.toml` under `<Data>\plugins\<name>\`; see [docs/phoenix-validation.md](phoenix-validation.md) for the real-client validation setup.

CI builds and validates both plugin components. The `dexcli plugin install` command copies the manifest and component `.wasm`, with the README, license and icon if there are, to the data directory for local use.

## Distribution

The intended flow is:

1. Build a Component Model `.wasm` file
2. Publish a release containing `dexcord-plugin.toml` and the `.wasm`
3. Install through the CLI using `dexcli plugin install <plugin-dir or .zip>` (implemented; see [Sharing](#sharing)); copies the plugin's files to the plugins data directory, and records in `plugin-records/` where it came from, when, what it asked for and a hash of the manifest and code, which `dexcli plugin info` shows. The component must be in that directory as `plugin.wasm`, `<name>.wasm`, `<name_with_underscores>.wasm` or the manifest's `wasm_file`; copy the build output there first
4. Dexcord validates manifest, capabilities, and compatibility

`dexcli plugin updates` asks GitHub for newer releases of installed plugins; it only reports them. To take one, give `dexcli plugin update` the address and hash of its `.zip` (see [Updating](#updating)).

## Testing

Run the committed test suite from the repository root:

```bash
cargo test --manifest-path dev/Cargo.toml
```

Runtime tests build in-memory WAT components and exercise the WIT contract, capability gating, fuel limits, settings/storage, and trap isolation. Proxy interceptor tests cover Gateway frame modification, suppression, and binary frame-kind preservation; real-client validation of the fixture plugin is documented in [docs/phoenix-validation.md](phoenix-validation.md). There is no stand-in fake Discord gateway; proxy tests use local mock upstream servers.

## Plugin UI

A plugin with the `ui` capability decides what it shows; Dexcord draws it inside Discord. The plugin never gets an element, an address or memory.

Call `ui.set-scene` with JSON, in `init` and whenever something changes. Each call replaces everything the plugin showed. An empty result means it was accepted; otherwise it says why not and the previous scene stays.

```json
{"panels": [{
  "id": "window", "anchor": "bottom-right", "x": 24, "y": 96,
  "width": 280, "height": 120, "color": "#1b1d2bf2", "radius": 16,
  "items": [
    {"type": "text", "x": 16, "y": 12, "size": 18, "color": "#ffffff", "text": "Hello"},
    {"type": "rect", "x": 16, "y": 44, "width": 248, "height": 1, "color": "#ffffff33"},
    {"type": "button", "id": "ok", "x": 16, "y": 64, "width": 90, "height": 32,
     "label": "OK", "color": "#5865f2", "radius": 10}
  ]
}]}
```

- **Placing**: `anchor` is `top-left` (default), `top-right`, `bottom-left`, `bottom-right` or `center`; `x`/`y` measure inwards from it (from the middle for `center`). Items are placed from the panel's top-left and clipped to it. Lengths are logical pixels and follow display scaling.
- **Presses**: export `on-ui-event: func(event-json: string)`; it receives `{"panel": "window", "button": "ok"}`. Buttons light up under the pointer.
- **Own settings window**: a plugin can show a small button and open its own menu when it is pressed, as `dexcord-panel` does. A [settings schema](#settings) still gives it a page in Dexcord's menu as well.
- **Limits**: 8 panels, 256 items, 200 characters per string, 64 KiB per scene. There is no text input, scrolling or images.
- **What Dexcord enforces**: panels stay below the title bar and under Dexcord's own menu; a panel spans at most three quarters of the window each way; one larger in area than 200×100 is headed with the plugin's name and is at least 90% opaque, and a smaller one, or one narrower than 200, says the name when pointed at; drawing past about 20,000 quads per plugin (long or large text) is dropped; a plugin that is stopped or disabled loses its panels.
- **When it shows**: only with `dexcli launch` (native layer and proxy together) on a verified build. A press reaches the plugin and its new scene appears within about a tenth of a second. A scene changed by traffic shows at the same pace.

### Style rules

The same scene can change how parts of Discord's own interface look:

```json
{"styles": [
  {"target": {"message": "1234567890123456789"}, "background": "#da373c4d"},
  {"target": {"element": "nav-back"}, "hidden": true}
]}
```

- **Targets**: `message` is one message by its id (as a string); `element` is every element of Discord's that has that name of its own. Names are Discord's, such as `msg`, `chat-item` or `nav-back`; there is no published list and an update may rename them. A name Discord puts together while running is matched only up to 23 bytes.
- **What can change**: `hidden` takes the element out of the layout; `background` paints it in one colour (`#rrggbb` or `#rrggbbaa`). Where two plugins colour the same target, the one whose name sorts later wins, and a target any rule hides stays hidden; a `message` rule wins over an `element` rule.
- **Limits**: 256 rules per scene.
- **Turning them off**: `Ctrl+Alt+Shift+P` turns every plugin's style rules off, and on again, until Discord is closed. Use it if a rule took away something you need, including Dexcord's own button; then disable the plugin in the menu, or with `dexcli plugin disable <name>`.
- **Care with `hidden`**: it has been tried on a few elements only; hiding one that Discord draws in an unusual way may crash Discord.
- **When it shows**: as for panels, only with the native layer. Rules apply from the next frame after the scene arrives, and go when the plugin is stopped or disabled.

Plugins cannot yet place a panel next to one of Discord's own elements, resize or move one, or change its text; this is why `dexcord-ui-hider` is still a stub. What has been tried is in [Reaching Discord's Interface](architecture.md#reaching-discords-interface).
