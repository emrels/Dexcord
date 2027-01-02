// Dexcord plugin API, version 2.
//
// Everything declared here works. What is planned and not there yet is listed
// in docs/plugin-api.md in Dexcord's repository, which also says how to write
// and run a plugin. A `.ts` file runs with its types blanked out, unchecked;
// syntax that is more than a type, such as `enum`, is refused.
//
// A plugin is a folder holding `dexcord-plugin.toml` and readable TypeScript or
// JavaScript source. It runs in a sandbox outside Discord. It reacts to events
// and describes what it wants shown; Dexcord does the drawing. A plugin never
// sees credentials, and it cannot send, react, join or click on its own. With
// `outgoing` it can change what goes out when the user sends something.
//
// Manifest, `dexcord-plugin.toml`:
//
//     name = "keep-deleted"          # kebab-case, unique
//     version = "1.0.0"              # semantic version
//     description = "Deleted messages stay on screen"
//     author = "Someone"             # optional
//     license = "GPL-3.0-only"       # optional, as are title, authors,
//                                    # homepage, tags and [metadata]
//     main = "main.js"               # the file with the default export
//     api = 2                        # the version of this file
//     permissions = ["messages", "appearance"]
//     optional_permissions = ["storage"]  # it can do without these
//
//     [reasons]                      # one line for every permission above
//     messages = "To hear of deletions"
//     appearance = "To mark kept messages"
//     storage = "To remember them"
//
//     [settings.from]                # one table per setting, any number
//     type = "string"                # "string", "number" or "boolean"
//     title = "Text to replace"
//     default = ""
//
// Every member says which permission it needs. The manifest lists them, the
// user is shown them, and calling something without its permission throws.
//
// | Permission      | What it allows                                           |
// |-----------------|----------------------------------------------------------|
// | (none)          | log, settings, timers, its own manifest                  |
// | `activity.read` | See others' status and activities, and when they type    |
// | `directory`     | See servers, channels, roles, members, friends and voice |
// | `appearance`    | Change how Discord looks                                 |
// | `interface`     | Add its own buttons and menus                            |
// | `messages`      | Both of the next two                                     |
// | `messages.read` | Read all your messages, direct ones too                  |
// | `messages.keep` | Keep deleted messages on screen; with `messages.read`    |
// | `view.messages` | Read your messages and change how they look to you. They    |
// |                 | can seem to say what was never said                      |
// | `view.users`    | See the names Discord shows you and change them for you. |
// |                 | Anyone can seem to be someone else                       |
// | `device.clipboard` | Replace what is on your clipboard, on a press         |
// | `device.open`   | Open links in your browser or their app, on a press      |
// | `device.save`   | Ask where to save a text file, on a press                |
// | `block`         | Stop Discord from showing others that you are typing,    |
// |                 | and from uploading usage statistics                      |
// | `outgoing`      | Read, change or stop messages before you send them. It   |
// |                 | can put what it has seen into them, so others could      |
// |                 | receive it                                               |
// | `presence`      | Read and change the status and activities others see. It |
// |                 | can put what it has seen into them                       |
// | `storage`       | Keep data on this computer                               |
//
// A plugin has no network. An `outgoing` plugin can still write what it has
// seen into the messages you send, and a `device.open` one into a link you
// open with its button: install either only if you trust it as you
// trust what you type. With `messages.read` or `outgoing` and `storage`, the
// user is also warned that the plugin could keep copies of messages; with
// `presence` instead, that it could show them to others; with
// `appearance` and `interface`, that it could imitate Discord's warnings.
//
// Without Dexcord's native layer (proxy only), `style` and `ui` do nothing; events still arrive and `keep()` still keeps a message, unmarked.
//
// Plugins go in the user's order: the first is called first, gets room in a
// row first and wins where two colour the same thing; a plugin takes the last
// place when first accepted. One plugin's calls count in the order it made them.

/** The entry point: the default export of the plugin's main file. */
export type Plugin = (dx: Dexcord) => void;

export interface Dexcord {
  /**
   * Register a handler. Handlers are synchronous and run one at a time: Discord
   * waits for `messageDelete`, `messageSend` and `presenceSend` before it goes on.
   * A handler that throws changes nothing about its event (`keep`, `cancel`, `content`),
   * and one that runs out of its instruction budget restarts the plugin. An
   * `async` handler counts as returned at its first `await`, after which
   * `keep()`, `cancel()` and setting `content` do nothing. Throwing in one only
   * rejects its promise, so what it asked before that still stands.
   */
  on<Name extends keyof Events>(event: Name, handler: (event: Events[Name]) => void): Subscription;

  /**
   * Change the look of something of Discord's. Rules stay until removed or the
   * plugin stops, and apply to elements that appear later too. Of backgrounds
   * for the same element the later one wins; an element stays hidden until
   * every rule hiding it is removed.
   * Permission: `appearance`.
   */
  style(target: Target, style: Style): Subscription;

  /**
   * Keep Discord from sending something it sends on its own, until removed or
   * the plugin stops. Nothing of it leaves the computer, and Discord is told
   * that it arrived. It stays blocked while any plugin blocks it. A plugin has
   * at most 16 blocks at once, and is not told what was stopped.
   * Permission: `block`.
   */
  block(what: Blockable): Subscription;

  /**
   * Run `run` once, `ms` milliseconds from now: from 1000 (a second) to
   * 86400000 (a day), anything else throws. A plugin has at most 16 timers at
   * once. Timers that fall due together run in one call, which shares one
   * instruction budget, and a plugin is called for them at most once a second,
   * so one can run late. After a call of the plugin failed, its timers wait a
   * minute. Timers end when the plugin stops.
   */
  setTimeout(run: () => void, ms: number): Subscription;

  /**
   * The same, again every `ms` milliseconds until removed. Runs missed while
   * the plugin was busy are not made up. It does not open menus: that takes a
   * press.
   */
  setInterval(run: () => void, ms: number): Subscription;

  /**
   * What the plugin's manifest says of it and what it holds. It does not change
   * while the plugin runs: a change starts it again.
   */
  readonly plugin: PluginInfo;

  /** What Discord has told of people and places. Permission: `directory`. */
  readonly users: Users;
  readonly guilds: Guilds;
  readonly channels: Channels;
  readonly members: Members;
  readonly voice: Voice;

  readonly presence: PresenceControl;
  readonly device: Device;
  readonly ui: Interface;
  readonly permissions: Permissions;
  readonly settings: Settings;
  readonly storage: Storage;
  readonly log: Log;
}

/**
 * What `dx.block` stops. `typing`: that the user is typing, which others see.
 * `analytics`: the usage statistics Discord uploads. What it reports over its
 * Gateway connection, such as session time, is not among them, nor are its
 * crash reports: `dexcli launch` turns those off itself.
 */
export type Blockable = "typing" | "analytics";

/** Undoes what created it. Stopping the plugin removes everything anyway. */
export interface Subscription {
  remove(): void;
}

// ---------------------------------------------------------------- notices

export interface Emoji {
  /** Of a custom emoji; a Unicode one is its `name`. */
  readonly id?: string;
  readonly name?: string;
}

export interface ReactionRemoved {
  readonly messageId: string;
  readonly channelId: string;
  readonly guildId?: string;
  readonly userId?: string;
  readonly emoji?: Emoji;
}

export interface Reaction extends ReactionRemoved {
  readonly userId: string;
  readonly emoji: Emoji;
}

export interface Typing {
  readonly channelId: string;
  readonly guildId?: string;
  readonly userId: string;
}

export interface PresenceUpdate {
  readonly userId: string;
  readonly guildId?: string;
  /** `online`, `idle`, `dnd` or `offline`. */
  readonly status: string;
  /** The status on each kind of client the person is on. */
  readonly platforms: {
    readonly desktop?: string;
    readonly mobile?: string;
    readonly web?: string;
  };
  readonly activities: readonly OtherActivity[];
}

export interface OtherActivity {
  /** Discord's number for the kind: 0 playing, 2 listening, and so on. */
  readonly type: number;
  readonly name: string;
  readonly details?: string;
  readonly state?: string;
  readonly applicationId?: string;
}

export interface VoiceStateUpdate {
  readonly userId: string;
  /** Absent for someone who left. */
  readonly channelId?: string;
  readonly guildId?: string;
  readonly mute: boolean;
  readonly deaf: boolean;
  readonly selfMute: boolean;
  readonly selfDeaf: boolean;
  readonly video: boolean;
  readonly streaming: boolean;
}

export interface Relationship {
  readonly userId: string;
  readonly relationship?: User["relationship"];
}

export interface GuildNotice {
  readonly id: string;
  readonly name?: string;
}

export interface ChannelNotice {
  readonly id: string;
  readonly type: number;
  readonly guildId?: string;
  readonly name?: string;
  readonly parentId?: string;
}

export interface MemberNotice {
  readonly guildId: string;
  readonly userId: string;
  /** `null` without one. Not told when a member leaves. */
  readonly nick?: string | null;
  readonly roles?: readonly string[];
}

// ---------------------------------------------------------------- directory

// What Discord's server has told since the client signed in, with ids as text.
// `undefined` is what is not known: Discord tells of many members only once
// the client shows them, and nothing at all before a sign-in.

export interface User {
  readonly id: string;
  /** The name Discord shows: the display name, else the username. */
  readonly name: string;
  readonly username: string;
  readonly bot: boolean;
  /** The avatar's hash, as Discord's image addresses hold it. */
  readonly avatar?: string;
  readonly relationship?: "friend" | "blocked" | "incomingRequest" | "outgoingRequest";
}

export interface Guild {
  readonly id: string;
  readonly name: string;
  readonly ownerId: string;
  readonly icon?: string;
  readonly memberCount?: number;
  /** The highest first. */
  readonly roles: readonly Role[];
  readonly channelIds: readonly string[];
}

export interface Role {
  readonly id: string;
  readonly name: string;
  /** As a number, `0xRRGGBB`; 0 for none. */
  readonly color: number;
  readonly position: number;
  /** Discord's permission bits in decimal: read them with `BigInt`. */
  readonly permissions: string;
}

export interface Channel {
  readonly id: string;
  /** Discord's number for the kind of channel. */
  readonly type: number;
  readonly guildId?: string;
  readonly name?: string;
  readonly topic?: string;
  /** The category, or for a thread the channel it is in. */
  readonly parentId?: string;
  readonly position?: number;
  readonly ownerId?: string;
  /** The others in a direct or group conversation. */
  readonly recipientIds?: readonly string[];
}

export interface Member {
  readonly guildId: string;
  readonly userId: string;
  readonly nick?: string;
  /** Ids of the guild's roles. */
  readonly roles: readonly string[];
  /** ISO 8601. */
  readonly joinedAt?: string;
}

export interface VoiceState {
  readonly userId: string;
  readonly channelId: string;
  readonly guildId?: string;
  /** Muted or deafened by the server. */
  readonly mute: boolean;
  readonly deaf: boolean;
  /** Muted or deafened by themselves. */
  readonly selfMute: boolean;
  readonly selfDeaf: boolean;
  readonly video: boolean;
  readonly streaming: boolean;
}

export interface Users {
  /** Permission: `directory`. */
  get(id: string): User | undefined;
  /** The one signed in. Permission: `directory`. */
  me(): User | undefined;
}

export interface Guilds {
  /** A server. Permission: `directory`. */
  get(id: string): Guild | undefined;
}

export interface Channels {
  /** Permission: `directory`. */
  get(id: string): Channel | undefined;
}

export interface Members {
  /** A user as a member of a server. Permission: `directory`. */
  get(guildId: string, userId: string): Member | undefined;
}

export interface Voice {
  /** Where a user is in voice. Permission: `directory`. */
  get(userId: string): VoiceState | undefined;
}

// ---------------------------------------------------------------- events

export interface Events {
  /**
   * A message arrived while Discord was connected, the user's own included.
   * Older messages loaded when a channel is opened are not events.
   * Permission: `messages.read`.
   */
  messageCreate: Message;
  /**
   * Someone changed a message's text. A preview added to a message or a pin is
   * not an edit, but either may come for a message that was edited before.
   * Permission: `messages.read`.
   */
  messageUpdate: MessageUpdate;
  /**
   * A message is about to disappear. Deleting many at once gives one event for
   * each. Permission: `messages.read`.
   */
  messageDelete: MessageDelete;
  /**
   * Someone reacted to a message; one event for each person and emoji, also
   * where Discord tells of many at once. Permission: `messages.read`.
   */
  messageReactionAdd: Reaction;
  /**
   * A reaction went: one person's (with `userId`), everyone's of an emoji
   * (without), or all of a message's (without either).
   * Permission: `messages.read`.
   */
  messageReactionRemove: ReactionRemoved;
  /**
   * Someone is typing where the user can see it. Discord says so again while
   * they go on. Permission: `activity.read`.
   */
  typingStart: Typing;
  /**
   * Discord told of someone's status and activities. The same change comes once
   * for each server it is told through. Permission: `activity.read`.
   */
  presenceUpdate: PresenceUpdate;
  /**
   * Someone joined, left or moved in voice, or was muted and the like. In its
   * handler `dx.voice.get` still gives how it was. Permission: `directory`.
   */
  voiceStateUpdate: VoiceStateUpdate;
  /** A friend, a block or a friend request came. Permission: `directory`. */
  relationshipAdd: Relationship;
  /**
   * A friend, a block or a friend request went, by either side.
   * Permission: `directory`.
   */
  relationshipRemove: Relationship;
  /**
   * The user joined a server, or one Discord could not reach is back.
   * Permission: `directory`.
   */
  guildCreate: GuildNotice;
  /** A server changed. Permission: `directory`. */
  guildUpdate: GuildNotice;
  /**
   * The user left a server, was removed from it or it was deleted. In its
   * handler `dx.guilds.get` still gives it. Permission: `directory`.
   */
  guildDelete: GuildNotice;
  /** A channel or a thread was made. Permission: `directory`. */
  channelCreate: ChannelNotice;
  /** A channel or a thread changed. Permission: `directory`. */
  channelUpdate: ChannelNotice;
  /**
   * A channel or a thread was deleted; `dx.channels.get` still gives it in the
   * handler. Permission: `directory`.
   */
  channelDelete: ChannelNotice;
  /**
   * Someone joined a server. Discord tells the user's client of it in servers
   * it watches closely only. Permission: `directory`.
   */
  guildMemberAdd: MemberNotice;
  /** A member's nickname or roles changed. Permission: `directory`. */
  guildMemberUpdate: MemberNotice;
  /** Someone left or was removed. Permission: `directory`. */
  guildMemberRemove: MemberNotice;
  /**
   * Discord is about to be given a message, the user's own included: one that
   * arrives or changes, or one a channel's history is loaded with (also where
   * another message quotes it). Change how it looks here; only what this
   * Discord shows changes.
   * Permission: `view.messages`.
   */
  messageView: MessageView;
  /**
   * Discord is about to be given someone's name, your own included. Change the
   * name it shows them by; only what this Discord shows changes.
   * Permission: `view.users`.
   */
  userView: UserView;
  /**
   * The same for how someone is named in one server: their nickname there.
   * Permission: `view.users`.
   */
  memberView: MemberView;
  /**
   * The user is sending or editing a message, also one with only attachments or
   * a sticker (`content` is then empty). Slash commands are not messages here.
   * Permission: `outgoing`.
   */
  messageSend: MessageDraft;
  /**
   * Discord is telling others the user's status and activities: after signing
   * in, when the user changes the status, and when a game starts or ends. Also
   * after `dx.presence.refresh()`. Permission: `presence`.
   */
  presenceSend: PresenceDraft;
  /**
   * The plugin is about to stop: the user switched it off, or it is to start
   * again with new settings or new files. Save what should outlive it; what it
   * shows goes anyway. Not told when something it could do was taken from it,
   * when it is uninstalled or has failed, or when Discord or Dexcord closes,
   * so do not leave all saving to this. Every plugin may hear it.
   */
  stop: Record<string, never>;
}

/**
 * Message content is private. Hold it in memory only as long as the feature
 * needs it; never log it or store it.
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
  /** The message as it was before the edit; see `MessageDelete.message`. */
  readonly before?: Message;
}

export interface MessageDelete {
  readonly id: string;
  readonly channelId: string;
  readonly guildId?: string;
  /**
   * The message that was deleted, if Dexcord saw it: one that arrived, or was
   * in a channel history Discord loaded, while a running plugin listened for
   * deletions or edits. Only the latest few thousand are remembered, in memory alone.
   */
  readonly message?: Message;
  /**
   * Keep the message on screen: Discord is not told that it was deleted. It
   * stays until Discord loads the channel again. Call it before the handler
   * returns. Other script plugins are told of the deletion all the same. A
   * message the user deletes in this Discord still disappears: Discord takes
   * it off the screen itself. Permission: `messages.keep`.
   */
  keep(): void;
}

/**
 * What others are to see of the user. Each handler, and each plugin after this
 * one, sees what the ones before made of it. Changes count until the handler
 * returns; one that throws changes nothing, and others then see what it would
 * have hidden, as while the plugin is over its share of time. Once the plugin stops,
 * Dexcord sends what it would have been without it.
 */
export interface PresenceDraft {
  /**
   * The status others see. Setting it changes neither what this Discord shows
   * the user nor whether it notifies them.
   */
  get status(): Status | "unknown";
  set status(status: Status);
  /**
   * The activities so far, such as a game Discord noticed. The custom status
   * is not among them: Discord keeps it in the account's settings.
   */
  readonly activities: readonly ShownActivity[];
  /** Add one, at most 4 per plugin. What it is given is checked, or it throws. */
  add(activity: Activity): void;
}

export type Status = "online" | "idle" | "dnd" | "invisible";

export type ActivityType = "playing" | "listening" | "watching" | "competing";

/** Each text is one line of 1 to 128 characters. */
export interface Activity {
  /** `playing` unless given. */
  readonly type?: ActivityType;
  readonly name: string;
  readonly details?: string | null;
  readonly state?: string | null;
  /** Milliseconds since 1970: others see the time since. */
  readonly startedAt?: number | null;
}

export interface ShownActivity {
  /** `other` for a stream and what a later Discord may add. */
  readonly type: ActivityType | "other";
  readonly name: string;
  readonly details: string | null;
  readonly state: string | null;
  readonly startedAt: number | null;
  /** Others do not see it. Call it before the handler returns. */
  remove(): void;
}

export interface PresenceControl {
  /**
   * Have `presenceSend` asked again, and others told if the answer is another.
   * It happens within seconds, at most once in 5; from a `presenceSend` handler
   * it does nothing. Permission: `presence`.
   */
  refresh(): void;
}

/**
 * One message before Discord shows it. Changes count until the handler returns;
 * one that throws changes nothing. Each handler, and each plugin after this one,
 * sees what the ones before made of it.
 *
 * The user can edit their own changed message: the edit box shows the changed
 * text, and on saving the original is put back wherever they left it as it
 * was.
 *
 * What Discord already shows stays as it is until it loads the message again,
 * also after the plugin is switched off and, as it keeps messages on disk,
 * after a restart; until then an edit of such a message cannot be saved. While a plugin is over its share of
 * time it is not asked, and messages are shown as they are. Search results,
 * pins and forwarded text are not asked about.
 */
export interface MessageView {
  readonly id: string;
  readonly channelId: string;
  /** Absent in direct messages and in a loaded history. */
  readonly guildId?: string;
  readonly author: { readonly id: string; readonly name: string };
  /** Milliseconds since 1970. */
  readonly sentAt: number;
  /** Set it to change what is shown, to at most 16,384 bytes. */
  content: string;
  /** The files that came with it, in order. */
  readonly attachments: readonly ViewAttachment[];
  /**
   * Do not show the message. Later handlers are not called for it. In a loaded
   * history, and where Discord may already have it, a line saying it was hidden
   * stays in its place.
   */
  hide(): void;
  /** Do not show its link previews and other embeds. */
  hideEmbeds(): void;
}

/**
 * Someone's name, before Discord is given it. Each handler, and each plugin
 * after this one, sees what the ones before made of it. A handler that throws
 * changes nothing.
 *
 * Ask for nothing twice: Dexcord remembers the answer for a name and asks again
 * only when the name changes, or when the plugin starts again, as after one of
 * its settings changes. Names Discord already shows change when it is given
 * them again; switching such a plugin on or off makes Discord sign in anew.
 */
export interface UserView {
  readonly id: string;
  readonly username: string;
  /** The display name, or the username where there is none. */
  name: string;
  /**
   * The profile picture: Discord's id of it, or `null` where there is none.
   * Set the path of a picture listed in the manifest's `images` to show that
   * one, or `null` to show none.
   */
  avatar: string | null;
  /**
   * The banner of the profile, in the same way. `null` too where Discord has
   * not yet said what it is.
   */
  banner: string | null;
  readonly bot: boolean;
}

/** How someone is named in one server, before Discord is given it. */
export interface MemberView {
  readonly userId: string;
  readonly guildId: string;
  readonly username: string;
  /** The account's display name, as it is, whatever `userView` made of it. */
  readonly name: string;
  /**
   * The nickname in this server, or `null` where `name` is shown. Set `null` or
   * `""` to show none.
   */
  nick: string | null;
  /**
   * The picture this member has in this server only, or `null` where the
   * account's is shown. Set as on `UserView`; `null` shows the account's.
   */
  avatar: string | null;
  /** The banner this member has in this server only, in the same way. */
  banner: string | null;
  readonly bot: boolean;
}

export interface ViewAttachment {
  readonly name: string;
  /** Whether it is covered until clicked. */
  spoiler: boolean;
  /** Do not show this file. */
  hide(): void;
}

export interface MessageDraft {
  readonly channelId: string;
  /** True when an existing message is being edited. */
  readonly editing: boolean;
  /** Set it to change what is sent. */
  content: string;
  /** Whether it is sent without notifying anyone. An edit stays as it was. */
  silent: boolean;
  /**
   * For a reply, whether the author replied to is notified; `null` for a
   * message that replies to none, and for an edit.
   */
  mentionReply: boolean | null;
  /**
   * The files going with a new message, in order. A name can be changed; no
   * file can be added or removed. A name that is a path, empty or over 255
   * characters is not used, and a spoiler stays one (`SPOILER_` is put back).
   * Discord may have learnt the first name while the file was uploaded.
   */
  readonly attachments: readonly { name: string }[];
  /**
   * Stop the message from being sent: Discord shows it as failed, and a
   * cancelled edit is not saved. Later plugins are not called. Call it before
   * the handler returns.
   */
  cancel(): void;
}

// ------------------------------------------------------------ appearance

/**
 * What a style rule applies to. Element names are Discord's own; there is no
 * list of them yet, they can change when Discord updates, and a rule whose
 * name no longer exists does nothing.
 */
export type Target =
  /** Every element with this name, the last part of its id path, such as `"nav-back"`. */
  | { element: string }
  /** One message on screen, by its id. */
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

// --------------------------------------------------------------- computer

/**
 * What a press can do outside Discord. Each call needs a press of one of the
 * plugin's own buttons or toggles: call it from that handler, and one press
 * allows one call. Called otherwise, such as from a timer, or a second time,
 * it throws; so does a link or a name that is not allowed.
 */
export interface Device {
  /**
   * Put `text` on the clipboard, in place of what is there.
   * Permission: `device.clipboard`.
   */
  copy(text: string): void;

  /**
   * Open a link in the browser, or in its app. Only `https://`, `http://`,
   * `spotify:<track|album|artist|playlist|episode|show|user>:<id>` and
   * `steam://openurl/https://…`, at most 2048 characters, percent-encoded.
   * Permission: `device.open`.
   */
  openLink(url: string): void;

  /**
   * Ask the user where to save `text`, in Windows' "Save As" window with
   * `name` filled in. The name is plain letters, digits, spaces and
   * `- _ ( ) .`, ending in `.txt`, `.md`, `.json` or `.log`. Returns at once:
   * the plugin is not told whether the file was saved, or where. While a save
   * window is open, another call throws.
   * Permission: `device.save`.
   */
  saveFile(name: string, text: string): void;
}

// ------------------------------------------------------------- interface

export interface Interface {
  /**
   * Show something of the plugin's own in a fixed place inside Discord. Each
   * call adds its own. `render` is called when the slot is first shown and after
   * `update()`, never once per frame; `null` or `undefined` shows nothing.
   * Permission: `interface`.
   */
  slot(slot: Slot, render: () => SlotNode | null | undefined): SlotHandle;

  /**
   * Open a menu next to the slot button that was pressed. Call it from that
   * press: a menu that no press of its button just asked for is not shown, and
   * one press opens at most one. One menu is open at a time, across all plugins:
   * opening one closes the other, as does pressing outside it or Escape.
   * Permission: `interface`.
   */
  menu(anchor: PressEvent, render: () => MenuNode): MenuHandle;
}

/**
 * Where Dexcord can make room. A plugin has at most 4 slots of 8 items, with
 * labels and texts of 32 characters.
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
  | "composer";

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
 * What a slot shows: one line, so the children of a row, and of rows in it,
 * stand side by side. Plain objects; there are no other kinds and no other
 * fields. Those typed `never` are planned, and refused until then.
 */
export type SlotNode =
  | { type: "row"; children: (SlotNode | null | undefined)[]; gap?: never; padding?: never; background?: never }
  | { type: "text"; text: string; size?: never; color?: never }
  | { type: "button"; label: string; onPress: (event: PressEvent) => void; icon?: never; tooltip?: never };

/**
 * What a menu shows. Plain objects; there are no other kinds and no other
 * fields. A menu holds at most 64 nodes, 4 deep, with lines of 100 characters.
 * `gap` and `padding` are logical pixels, 0 to 32, and 0 unless set. Fields
 * typed `never` are planned, and refused until then.
 */
export type MenuNode =
  | {
      type: "row" | "column";
      gap?: number;
      padding?: number;
      children: (MenuNode | null | undefined)[];
      background?: never;
    }
  | { type: "text"; text: string; size?: never; color?: never }
  | { type: "button"; label: string; onPress: (event: PressEvent) => void; icon?: never; tooltip?: never }
  | { type: "toggle"; label: string; on: boolean; onChange: (on: boolean) => void }
  | { type: "divider" };

// ------------------------------------------------------------------ data

export interface PluginInfo {
  readonly name: string;
  readonly version: string;
  readonly description: string;
  readonly title?: string;
  readonly longDescription?: string;
  /** `author` and `authors` of the manifest, in that order. */
  readonly authors: readonly { readonly name: string; readonly url?: string }[];
  readonly license?: string;
  readonly homepage?: string;
  readonly repository?: string;
  readonly tags: readonly string[];
  readonly changelog?: string;
  /**
   * The manifest's `[metadata]`, the plugin's own values. A whole number past
   * 2^53 loses precision. Check what you read: it has no declared types.
   */
  readonly metadata: { readonly [key: string]: unknown };
  /**
   * The permissions it holds, as its manifest names them: without the optional
   * ones the user refused. `permissions.has` answers for a single action.
   */
  readonly permissions: readonly PermissionName[];
}

export interface Permissions {
  /**
   * Whether the plugin holds this permission: the user may refuse an optional
   * one when accepting the plugin. A name that is no permission throws.
   */
  has(permission: PermissionName): boolean;
}

export type PermissionName =
  | "activity.read"
  | "directory"
  | "appearance"
  | "interface"
  | "messages"
  | "messages.read"
  | "messages.keep"
  | "view.messages"
  | "view.users"
  | "outgoing"
  | "block"
  | "presence"
  | "device.clipboard"
  | "device.open"
  | "device.save"
  | "storage";

/** What a setting holds: a text, a number, a switch or a list of entries. */
export type SettingValue =
  | string
  | number
  | boolean
  | Array<object>;

export interface Settings {
  /**
   * The value of a setting declared in the manifest, of its declared type.
   * Asking for one that is not declared throws. The user changes settings, a
   * plugin cannot; a change restarts the plugin.
   */
  get<T extends SettingValue>(key: string): T;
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
 * `messages.read`, `view.messages`, `view.users`, `outgoing`, `activity.read` or
 * `directory` logs is thrown away for now.
 */
export interface Log {
  info(text: string): void;
  warn(text: string): void;
  error(text: string): void;
}
