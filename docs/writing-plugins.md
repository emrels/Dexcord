# Writing a Plugin

From an empty folder to a `.zip` others can install, with a small plugin that
swaps one word for another in the messages you send. Everything a plugin can do
is in the [Plugin API](plugin-api.md#script-plugins) and, type by type, in
[`dexcord.d.ts`](../crates/dexplugin/api/dexcord.d.ts).

## Before you start

Do steps 1 to 3 of [Install](../README.md#install): build Dexcord, build the
engine that scripts run in, and trust the certificate. `dexcli` below is
`.\target\release\dexcli.exe`, run from the root of the repository.

## 1. Start

```powershell
dexcli plugin new word-swap
```

The folder holds `dexcord-plugin.toml`, which says what the plugin is and what
it asks for; `main.js`, which runs; and two files for your editor, which checks
the code against the API as you type. The name of the folder is the name of the
plugin: letters, digits, `-` and `_`. For TypeScript add `--typescript`.

## 2. Say what it is and what it needs

Replace `word-swap/dexcord-plugin.toml`:

```toml
name = "word-swap"
version = "0.1.0"
description = "Swaps one word for another in the messages you send"
author = "Your Name"
license = "GPL-3.0-only"
main = "main.js"
api = 2
permissions = ["outgoing"]

[reasons]
outgoing = "To swap the word before a message is sent"

[settings.from]
type = "string"
title = "Word to replace"
default = "brb"

[settings.to]
type = "string"
title = "Replace it with"
default = "be right back"
```

Ask for as little as the plugin can work with. The user sees each permission
with your reason beside it, and nothing runs until they accept.

## 3. Write it

Replace `word-swap/main.js`:

```js
/** @type {import("dexcord").Plugin} */
const plugin = (dx) => {
  /** @type {string} */
  const from = dx.settings.get("from");
  /** @type {string} */
  const to = dx.settings.get("to");

  dx.on("messageSend", (draft) => {
    if (from) draft.content = draft.content.replaceAll(from, to);
  });
};

export default plugin;
```

A setting can also be a choice, a bounded number or a list of entries, such as
many words to swap; see [Settings](plugin-api.md#settings).

The default export is called once, when the plugin starts. It registers what to
react to; handlers then run one at a time. A changed setting starts the plugin
again, so reading settings once is enough.

A plugin has no network, sees no token or password and cannot send, react or
click by itself. When you press one of its buttons it can copy text, open a link
or save a file, if it asks for that
([On your computer](plugin-api.md#on-your-computer)).

## 4. Check it

```powershell
dexcli plugin check word-swap
```

```text
Checking word-swap v0.1.0
Files that install and pack take (2, 0.7 KiB):
  dexcord-plugin.toml
  main.js
Starts: yes
Warning: no README.md: say what the plugin does
Problems: 0, warnings: 1
```

A **problem** keeps the plugin from being installed or from starting, and makes
the command fail. A **warning** is advice:

- the code seems to use a permission the manifest does not ask for, or the
  manifest asks for one the code does not seem to use. This is read from the
  text of the code, so it can be wrong about code that names things indirectly;
- what the user is warned of when accepting;
- a missing `README.md` or licence.

`check` starts the script in the sandbox with everything it asks for allowed and
empty storage, and prints what the script logs on the way. It calls no handler,
so try what the plugin reacts to in Discord.

## 5. Install it and try it

```powershell
dexcli plugin install word-swap
```

It asks two questions: whether to allow `outgoing`, then whether to switch the
plugin on. Anything but `y` is a no. Then quit Discord completely, from the tray
too, and start it with Dexcord:

```powershell
dexcli launch
```

Send `brb` in a channel of your own: it arrives as `be right back`. Change what
is swapped with `dexcli plugin set word-swap from gtg`, or look at what Dexcord
knows of the plugin with `dexcli plugin info word-swap`. A word such as `:tm:`
would not work: Discord turns an emoji's name into the emoji before the plugin
sees it.

While you work on a plugin, `plugin dev` saves you the round:

```powershell
dexcli plugin dev word-swap
```

It installs the plugin if it is not there (asking the same questions), then
watches the folder. Each save is checked as `plugin check` does it: a script
that starts replaces the installed copy, which a running Dexcord loads within
seconds, and one that does not is told apart and changes nothing. A save that
asks for more permissions asks you first; a new optional one stays off until
`plugin accept`. `Ctrl+C` stops watching; the plugin
stays installed. It follows only the folder the plugin was installed from.

To hand a new version to a copy installed the ordinary way, raise `version`
and update it:

```powershell
dexcli plugin update word-swap
```

## When something is wrong

- `plugin check` names the file and line of what does not parse or throws at
  the start.
- A running Dexcord writes why a plugin failed to start to the window
  `dexcli launch` runs in.
- What a plugin that holds `outgoing`, `messages.read`, `view.messages`, `view.users`, `activity.read` or `directory` logs is thrown away,
  errors thrown in its handlers included, as it could hold someone's message.
  So a mistake in the handler of `word-swap` shows only as a message that goes
  out unchanged. Try such logic in a plugin without the permission, or show it
  in a title bar button (`interface`).
- `dx.log.info` and thrown errors of other plugins appear in the same window.
- A plugin that does not react may be off: `dexcli plugin list` says which are.

## 6. Share it

Write a `README.md` that says what the plugin does and why it needs what it asks
for, add a `LICENSE`, and pack:

```powershell
dexcli plugin pack word-swap
```

This writes `word-swap-0.1.0.zip` and prints its SHA-256. Publish both, for
instance on a release page.

You can also sign it. An update signed with the same key keeps what the plugin
stored, its settings and its permissions without a question, wherever it comes
from, and one somebody else made under your plugin's name is pointed out. An
unsigned one is taken for the same plugin only from the same file, address or
GitHub repository; otherwise the user is asked. Make a key once, keep it to
yourself, and pack with it:

```powershell
dexcli plugin keygen my-plugins.key
dexcli plugin pack word-swap --key my-plugins.key
```

Others install it with:

```powershell
dexcli plugin install https://example.com/word-swap-0.1.0.zip --sha256 <hash>
```

Read [Sharing](plugin-api.md#sharing) for what goes into the `.zip` and
[About a plugin](plugin-api.md#about-a-plugin) for the fields that describe it.
[Signing](plugin-api.md#signing) says what a signature does and does not show.
