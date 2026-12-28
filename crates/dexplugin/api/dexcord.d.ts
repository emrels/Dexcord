// Dexcord plugin API, version 2.
//
// Implemented so far: `on` for messageCreate, messageUpdate, messageDelete
// (with `keep`; `message` and `previousContent` are not filled) and
// messageSend, `style`,
// `log`, `settings`, `ui.slot` in the title bar and composer with `button` (label and onPress
// only), `text` and `row`, `ui.menu` with all nodes but `input` (no colours
// or sizes), and `storage`.
// Everything else throws "not available yet". A `.ts` file runs with its types
// blanked out, unchecked; syntax that is more than a type, such as `enum`, is
// refused.
// docs/plugin-api.md in Dexcord's repository says how to write and run a plugin.
// A plugin is a folder holding `dexcord-plugin.toml` and readable TypeScript or
// JavaScript source. It runs in a sandbox outside Discord. It reacts to events
// and describes what it wants shown; Dexcord does the drawing. A plugin never
// sees credentials, and it cannot send, react, join or click on its own. With
// `outgoing` it can change what goes out when the user sends something.
//
// Manifest, with every field:
//
//     name = "keep-deleted"          # kebab-case, unique
//     version = "1.0.0"              # semantic version
//     description = "Deleted messages stay on screen"
//     author = "Someone"             # optional
//     main = "main.js"               # the file with the default export
//     permissions = ["messages", "appearance"]
//     hosts = []                     # exact host names, only with `network`
//
//     [settings.from]                # one table per setting, any number
//     type = "string"                # "string", "number" or "boolean"
//     title = "Text to replace"
//     default = ""
//
// Every member says which permission it needs. The manifest lists them, the
// user is shown them, and calling something without its permission throws.
//
// | Permission   | What the user is told                                       |
// |--------------|-------------------------------------------------------------|
// | (none)       | log, settings                                               |
// | `appearance` | Change how Discord looks                                    |
// | `interface`  | Add its own buttons and menus                               |
// | `messages`   | Read all your messages, direct ones too, and keep deleted   |
// |              | ones on screen                                              |
// | `outgoing`   | Read, change or stop messages before you send them. It can  |
// |              | put what it has seen into them, so others could receive it  |
// | `storage`    | Keep data on this computer                                  |
// | `network`    | Send data to: the hosts in the manifest                     |
//
// `network` cannot be combined with `messages` or `outgoing`: the manifest is
// refused, so that no plugin can send messages to a server of its own. That
// does not cover what an `outgoing` plugin writes into the messages you send:
// install one only if you trust it as you trust what you type. With `messages`
// or `outgoing` and `storage`, the user is also warned that the plugin could
// keep copies of messages.
//
// Without Dexcord's native layer (proxy only), `style`, `icons` and `ui` do
// nothing; events still arrive and `keep()` still keeps a message, unmarked.
//
// When plugins are called and things overlap, plugins go in the order of their
// names, and one plugin's calls in the order it made them.

/** The entry point: the default export of the plugin's main file. */
export type Plugin = (dx: Dexcord) => void;

export interface Dexcord {
  /**
   * Register a handler. Handlers are synchronous and run one at a time: Discord
   * waits for `messageDelete` and `messageSend` before it goes on. A handler
   * that throws changes nothing about its event (`keep`, `cancel`, `content`),
   * and one that runs out of its instruction budget restarts the plugin. An
   * `async` handler counts as returned at its first `await`.
   * In an `async` handler, `keep()`, `cancel()` and setting `content` do
   * nothing after the first `await`, so `fetch` cannot affect the event.
   */
  on<Name extends keyof Events>(event: Name, handler: (event: Events[Name]) => void): Subscription;

  /**
   * Change the look of something of Discord's. Rules stay until removed or the
   * plugin stops, and apply to elements that appear later too. Where rules set
   * the same property of the same element, the later one wins.
   * Permission: `appearance`.
   */
  style(target: Target, style: Style): Subscription;

  readonly icons: Icons;
  readonly ui: Interface;
  readonly settings: Settings;
  readonly storage: Storage;
  readonly log: Log;

  /**
   * An HTTPS request to a host listed in the manifest's `hosts`. It carries no
   * Discord credentials or cookies. Discord's own hosts, webhooks included, are
   * refused, and a redirect may not leave `hosts`. The promise rejects when the
   * host cannot be reached or takes over 10 seconds, or the answer is over
   * 1 MiB; a status such as 404 does not reject. Permission: `network`.
   */
  fetch(url: string, init?: RequestInit): Promise<Response>;
}

/** Undoes what created it. Stopping the plugin removes everything anyway. */
export interface Subscription {
  remove(): void;
}

// ---------------------------------------------------------------- events

export interface Events {
  /**
   * A message arrived while Discord was connected, the user's own included.
   * Older messages loaded when a channel is opened are not events.
   * Permission: `messages`.
   */
  messageCreate: Message;
  /**
   * Someone changed a message's text. Added previews and pins are not edits.
   * Permission: `messages`.
   */
  messageUpdate: MessageUpdate;
  /**
   * A message is about to disappear. Deleting many at once gives one event for
   * each. Permission: `messages`.
   */
  messageDelete: MessageDelete;
  /**
   * The user is sending or editing a message, also one with only attachments or
   * a sticker (`content` is then empty). Slash commands are not messages here.
   * Permission: `outgoing`.
   */
  messageSend: MessageDraft;
}

/**
 * Message content is private. Hold it in memory only as long as the feature
 * needs it; never log it or store it.
 *
 * To fill `message` and `previousContent`, Dexcord remembers the latest
 * messages that arrived: in memory only, a bounded number, and only while a
 * plugin with `messages` is running.
 */
export interface Message {
  readonly id: string;
  readonly channelId: string;
  /** Absent in direct messages. */
  readonly guildId?: string;
  readonly author: { readonly id: string; readonly name: string };
  readonly content: string;
  /** Milliseconds since 1970. */
  readonly sentAt: number;
}

export interface MessageUpdate {
  readonly message: Message;
  /** The text before the edit, when Dexcord saw the message while running. */
  readonly previousContent?: string;
}

export interface MessageDelete {
  readonly id: string;
  readonly channelId: string;
  readonly guildId?: string;
  /** The message, when Dexcord saw it while running. */
  readonly message?: Message;
  /**
   * Keep the message on screen: Discord is not told that it was deleted. It
   * stays until Discord loads the channel again. Call it before the handler
   * returns. Plugins called after this one are not told of the deletion. A
   * message the user deletes in this Discord still disappears: Discord takes
   * it off the screen itself.
   */
  keep(): void;
}

export interface MessageDraft {
  readonly channelId: string;
  /** True when an existing message is being edited. */
  readonly editing: boolean;
  /** Set it to change what is sent. */
  content: string;
  /**
   * Stop the message from being sent: Discord shows it as failed, and a
   * cancelled edit is not saved. Later plugins are not called. Call it before
   * the handler returns.
   */
  cancel(): void;
}

// ------------------------------------------------------------ appearance

/**
 * What a style rule applies to. Element names are Discord's own, shown by
 * Dexcord's inspector; they can change when Discord updates, and a rule whose
 * name no longer exists does nothing.
 */
export type Target =
  /** Every element with this name, the last part of its id path, such as `"nav-back"`. */
  | { element: string }
  /** One message on screen. */
  | { message: string };

export interface Style {
  /**
   * Take it out of the window. The rest moves into its space where Dexcord can
   * arrange that; a few parts of Discord's keep their space reserved.
   */
  hidden?: boolean;
  background?: Color;
}

/** `#rrggbb` or `#rrggbbaa`. */
export type Color = `#${string}`;

export interface Icons {
  /**
   * Draw one of Discord's icons in place of another, by name, such as
   * `replace("VoiceNormal", "Lock")`. Permission: `appearance`.
   */
  replace(name: string, withName: string): Subscription;
}

// ------------------------------------------------------------- interface

export interface Interface {
  /**
   * Show something of the plugin's own in a fixed place inside Discord. Each
   * call adds its own. `render` is called when the slot is first shown and after
   * `update()`, never once per frame; `null` shows nothing.
   * Permission: `interface`.
   */
  slot(slot: Slot, render: () => Node | null): SlotHandle;

  /**
   * Open a menu next to the button that was pressed. Call it from that press:
   * a menu that no press of its button just asked for is not shown, and one
   * press opens at most one. One menu is open at a time, across all plugins:
   * opening one closes the other, as does pressing outside it or Escape.
   * Permission: `interface`.
   */
  menu(anchor: PressEvent, render: () => Node): MenuHandle;
}

/**
 * Where Dexcord can make room. `titleBar` and `composer` work; `userPanel` is
 * planned and may change. A plugin has at most 4 slots of 8 items with labels
 * of 32 characters.
 */
export type Slot =
  /**
   * In the title bar, after the back and forward arrows: one line 24 high. All
   * plugins share 320 of width.
   */
  | "titleBar"
  /**
   * In the message box, after its own buttons: one line 32 high. All plugins
   * share 160 of width, which the box gives up.
   */
  | "composer"
  /** In the panel with the user's name, at the bottom left. */
  | "userPanel";

export interface SlotHandle extends Subscription {
  /** Call `render` again. */
  update(): void;
}

export interface MenuHandle {
  /** Call `render` again. Does nothing once the menu is closed. */
  update(): void;
  close(): void;
}

export interface PressEvent {
  /** Which button, for `menu`. Opaque. */
  readonly source: string;
}

/**
 * What a slot or menu shows. Plain objects; there are no other kinds. Lengths
 * are logical pixels: `gap` and `padding` are 0 unless set. `icon` is one of
 * Discord's icon names, as in `Icons.replace`.
 */
export type Node =
  | { type: "row" | "column"; gap?: number; padding?: number; background?: Color; children: Node[] }
  | { type: "text"; text: string; size?: number; color?: Color }
  | { type: "button"; label?: string; icon?: string; tooltip?: string; onPress: (event: PressEvent) => void }
  | { type: "toggle"; label: string; on: boolean; onChange: (on: boolean) => void }
  /** A line of text the user types in. `onSubmit` is Enter. */
  | { type: "input"; value: string; placeholder?: string; onChange: (value: string) => void; onSubmit?: (value: string) => void }
  | { type: "divider" };

// ------------------------------------------------------------------ data

export interface Settings {
  /**
   * The value of a setting declared in the manifest, of its declared type.
   * Asking for one that is not declared throws. The user changes settings, a
   * plugin cannot; a change restarts the plugin.
   */
  get<T extends string | number | boolean>(key: string): T;
}

/**
 * Values the plugin keeps between runs, on this computer only, as JSON. A name
 * is at most 128 bytes and everything together at most 256 KiB; `set` throws
 * past either, and a single value must fit in a request of 64 KiB.
 * Uninstalling the plugin deletes them.
 */
export interface Storage {
  /** Permission: `storage`. Do not store message content. */
  get<T>(key: string): T | undefined;
  /** `value` must survive `JSON.stringify`. Permission: `storage`. */
  set(key: string, value: unknown): void;
  /** Permission: `storage`. */
  delete(key: string): void;
}

/**
 * Never pass message content or anything personal. What a plugin with
 * `messages` or `outgoing` logs is thrown away for now.
 */
export interface Log {
  info(text: string): void;
  warn(text: string): void;
  error(text: string): void;
}

export interface RequestInit {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  headers?: Record<string, string>;
  body?: string;
}

export interface Response {
  readonly status: number;
  readonly headers: Readonly<Record<string, string>>;
  text(): string;
  json(): unknown;
}
