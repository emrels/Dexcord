// Dexcord plugin API, version 2.
//
// DRAFT: nothing in this file is implemented yet. Plugins written today use the
// WIT contract described in docs/plugin-api.md.
//
// A plugin is a folder with `dexcord-plugin.toml` and readable TypeScript or
// JavaScript source. It runs in a sandbox outside Discord. It reacts to events
// and describes what it wants shown; Dexcord does the drawing. A plugin never
// sees credentials, and nothing here lets it act as the user: it cannot send,
// react, join or click for them.
//
// Every member says which permission it needs. The manifest lists them, the
// user is shown them, and calling something without its permission throws.
//
// | Permission   | What the user is told                                       |
// |--------------|-------------------------------------------------------------|
// | (none)       | log, settings                                               |
// | `appearance` | Change how Discord looks                                    |
// | `interface`  | Add its own buttons and menus                               |
// | `messages`   | Read your messages, and keep deleted ones on screen         |
// | `outgoing`   | Change or stop messages before you send them                |
// | `storage`    | Keep data on this computer                                  |
// | `network`    | Talk to the servers listed in the manifest                  |

/** The entry point: the default export of the plugin's main file. */
export type Plugin = (dx: Dexcord) => void;

export interface Dexcord {
  /**
   * Register a handler. Handlers run one at a time and must be quick: Discord
   * waits for `messageDelete` and `messageSend` before it goes on.
   */
  on<Name extends keyof Events>(event: Name, handler: (event: Events[Name]) => void): Subscription;

  /**
   * Change the look of something of Discord's. Rules stay until removed or the
   * plugin stops, and apply to elements that appear later too.
   * Permission: `appearance`.
   */
  style(target: Target, style: Style): Subscription;

  readonly icons: Icons;
  readonly ui: Interface;
  readonly settings: Settings;
  readonly storage: Storage;
  readonly log: Log;

  /**
   * An HTTPS request to a host listed in the manifest's `hosts`.
   * Permission: `network`.
   */
  fetch(url: string, init?: RequestInit): Promise<Response>;
}

/** Undoes what created it. Stopping the plugin removes everything anyway. */
export interface Subscription {
  remove(): void;
}

// ---------------------------------------------------------------- events

export interface Events {
  /** A message arrived. Permission: `messages`. */
  messageCreate: Message;
  /** A message was edited. Permission: `messages`. */
  messageUpdate: MessageUpdate;
  /** A message is about to disappear. Permission: `messages`. */
  messageDelete: MessageDelete;
  /** The user is sending or editing a message. Permission: `outgoing`. */
  messageSend: MessageDraft;
  /** One of this plugin's settings changed. */
  settingsChange: { key: string };
}

/**
 * Message content is private. Hold it in memory only as long as the feature
 * needs it; never log it, store it or send it anywhere the user did not ask.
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
   * returns.
   */
  keep(): void;
}

export interface MessageDraft {
  readonly channelId: string;
  /** True when an existing message is being edited. */
  readonly editing: boolean;
  /** Set it to change what is sent. */
  content: string;
  /** Stop the message from being sent. Call it before the handler returns. */
  cancel(): void;
}

// ------------------------------------------------------------ appearance

/**
 * What a style rule applies to. Element names are Discord's own, shown by
 * Dexcord's inspector; they can change when Discord updates, and a rule whose
 * name no longer exists does nothing.
 */
export type Target =
  /** Every element with this name, such as `"nav-back"`. */
  | { element: string }
  /** One message on screen. */
  | { message: string };

export interface Style {
  /** Take it out of the window and give its space to the rest. */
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
   * Show something of the plugin's own in a fixed place inside Discord.
   * `render` is called when the slot is first shown and after `update()`, never
   * once per frame. Permission: `interface`.
   */
  slot(slot: Slot, render: () => Node | null): SlotHandle;

  /** Open a menu next to the button that was pressed. Permission: `interface`. */
  menu(anchor: PressEvent, render: () => Node): MenuHandle;
}

/** Where Dexcord can make room. */
export type Slot =
  /** At the right of the title bar. */
  | "titleBar"
  /** Beside the message box. */
  | "composer"
  /** In the panel with the user's name, at the bottom left. */
  | "userPanel";

export interface SlotHandle extends Subscription {
  /** Call `render` again. */
  update(): void;
}

export interface MenuHandle {
  update(): void;
  close(): void;
}

export interface PressEvent {
  /** Which button, for `menu`. Opaque. */
  readonly source: string;
}

/** What a slot or menu shows. Plain objects; there are no other kinds. */
export type Node =
  | { type: "row" | "column"; gap?: number; padding?: number; background?: Color; children: Node[] }
  | { type: "text"; text: string; size?: number; color?: Color }
  | { type: "button"; label?: string; icon?: string; tooltip?: string; onPress: (event: PressEvent) => void }
  | { type: "toggle"; label: string; on: boolean; onChange: (on: boolean) => void }
  | { type: "divider" };

// ------------------------------------------------------------------ data

export interface Settings {
  /** The value of a setting declared in the manifest. */
  get<T extends string | number | boolean>(key: string): T;
}

export interface Storage {
  /** Permission: `storage`. Do not store message content. */
  get<T>(key: string): T | undefined;
  /** `value` must survive `JSON.stringify`. Permission: `storage`. */
  set(key: string, value: unknown): void;
  delete(key: string): void;
}

export interface Log {
  /** Never pass message content or anything personal. */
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
