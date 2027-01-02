// Builds the `dx` object a plugin is given (see dexcord.d.ts) on top of the one
// way out of the sandbox, `host`. Dexcord checks every request again, so
// nothing here has to be trusted.
(host, sendMessage, sendPresence, viewMessages, viewNames) => {
  "use strict";

  // JSON.stringify writes half of a split character, as of a cut emoji, as an
  // escape Dexcord cannot read.
  const whole = (json) =>
    json.includes("\\ud")
      ? json.replace(/\\\\|\\ud[89a-f][0-9a-f]{2}/g, (found) => (found.length === 2 ? found : "\\ufffd"))
      : json;

  const send = (request) => {
    const answer = JSON.parse(host(whole(request)));
    if (answer.error !== undefined) throw new Error(answer.error);
    return answer.value;
  };
  const ask = (name, args) => send(JSON.stringify({ name, ...args }));

  const handlers = new Map();
  let lastRule = 0;
  let lastBlock = 0;
  // The buttons of each slot, by the number each button was given.
  const slots = new Map();
  let lastSlot = 0;
  let lastButton = 0;
  // The menu this plugin has open, if any.
  let menu = null;
  let lastMenu = 0;

  // What each timer is to run, by its number.
  const timers = new Map();
  let lastTimer = 0;

  // The levels of Dexcord's log.
  const INFO = 2;
  const WARN = 3;
  const ERROR = 4;
  const log = (level) => (text) => {
    ask("log", { level, text: String(text) });
  };
  const missing = (what) => () => {
    throw new Error(`${what} is not available yet`);
  };

  // What each kind of node may carry for now.
  const FIELDS = {
    row: ["type", "children"],
    text: ["type", "text"],
    button: ["type", "label", "onPress"],
  };

  const MENU_FIELDS = {
    column: ["type", "children", "gap", "padding"],
    row: ["type", "children", "gap", "padding"],
    text: ["type", "text"],
    button: ["type", "label", "onPress"],
    toggle: ["type", "label", "on", "onChange"],
    divider: ["type"],
  };

  const check = (node, table) => {
    const fields = table[node?.type];
    if (fields === undefined) throw new Error(`the node "${node?.type}" is not available yet`);
    for (const [name, value] of Object.entries(node)) {
      if (value !== undefined && !fields.includes(name)) {
        throw new Error(`"${name}" of a ${node.type} is not available yet`);
      }
    }
  };

  // What Dexcord is told of a menu's node; the handlers stay here.
  const build = (node, handlers) => {
    check(node, MENU_FIELDS);
    const type = node.type;
    if (type === "row" || type === "column") {
      const children = node.children
        .filter((child) => child !== null && child !== undefined)
        .map((child) => build(child, handlers));
      return { type, gap: node.gap, padding: node.padding, children };
    }
    if (type === "text") return { type, text: String(node.text) };
    if (type === "divider") return { type };
    const handler = type === "button" ? node.onPress : node.onChange;
    if (typeof handler !== "function") {
      throw new TypeError(`a ${type} needs ${type === "button" ? "onPress" : "onChange"}`);
    }
    const told = { type, label: String(node.label ?? "") };
    if (type === "toggle") {
      const on = Boolean(node.on);
      told.on = on;
      handlers.push({ told, onPress: () => handler(!on) });
    } else {
      handlers.push({ told, onPress: handler });
    }
    return told;
  };

  const openMenu = (press, render) => {
    const anchor = /^button:(\d+)$/.exec(press?.source);
    if (anchor === null) throw new TypeError("a menu opens from a slot button's press");
    if (typeof render !== "function") throw new TypeError("menu() needs a function");
    const opened = ++lastMenu;
    const numbers = [];
    const mine = { opened, buttons: new Map() };
    const update = () => {
      if (menu !== mine) return;
      const handlers = [];
      const content = build(render(), handlers);
      // `render` may have closed this menu or opened another.
      if (menu !== mine) return;
      const buttons = new Map();
      handlers.forEach(({ told, onPress }, place) => {
        numbers[place] ??= ++lastButton;
        told.id = numbers[place];
        buttons.set(told.id, onPress);
      });
      ask("ui.menu", { opened, anchor: Number(anchor[1]), content });
      mine.buttons = buttons;
    };
    const before = menu;
    menu = mine;
    try {
      update();
    } catch (error) {
      menu = before;
      throw error;
    }
    return {
      update,
      close() {
        if (menu !== mine) return;
        menu = null;
        ask("ui.menu.close", {});
      },
    };
  };

  // A slot is one line: rows fold into it.
  const flatten = (node, items, handlers) => {
    if (node === null || node === undefined) return;
    check(node, FIELDS);
    if (node.type === "row") {
      for (const child of node.children) flatten(child, items, handlers);
    } else if (node.type === "text") {
      items.push({ type: "text", text: String(node.text) });
    } else {
      if (typeof node.onPress !== "function") throw new TypeError("a button needs onPress");
      handlers.push({ at: items.length, onPress: node.onPress });
      items.push({ type: "button", label: String(node.label ?? "") });
    }
  };

  const slot = (name, render) => {
    if (name === "userPanel") {
      throw new Error(`the slot "${name}" is not available yet`);
    }
    if (name !== "titleBar" && name !== "composer") {
      throw new Error(`there is no slot "${name}"`);
    }
    if (typeof render !== "function") throw new TypeError("slot() needs a function");
    const id = ++lastSlot;
    let removed = false;
    // A button keeps the number of its place in the slot, so a press made
    // while the screen still shows the last drawing is not lost.
    const numbers = [];
    const update = () => {
      if (removed) return;
      const items = [];
      const drawn = [];
      flatten(render(), items, drawn);
      const buttons = new Map();
      drawn.forEach(({ at, onPress }, place) => {
        numbers[place] ??= ++lastButton;
        items[at].id = numbers[place];
        buttons.set(numbers[place], onPress);
      });
      ask("ui.slot", { id, place: name, items });
      slots.set(id, buttons);
    };
    update();
    return {
      update,
      remove() {
        removed = true;
        slots.delete(id);
        ask("ui.remove", { id });
      },
    };
  };

  const call = (handler, source) => {
    try {
      handler(Object.freeze({ source }));
    } catch (error) {
      log(ERROR)(`a button's handler threw: ${error}`);
    }
  };

  const press = (button) => {
    const inMenu = menu?.buttons.get(button);
    if (inMenu !== undefined) {
      call(inMenu, `menu:${button}`);
      return;
    }
    for (const buttons of slots.values()) {
      const handler = buttons.get(button);
      if (handler === undefined) continue;
      call(handler, `button:${button}`);
      return;
    }
  };

  const timer = (member, repeat) => (run, ms) => {
    if (typeof run !== "function") throw new TypeError(`${member}() needs a function`);
    const id = ++lastTimer;
    ask("timer.set", { id, ms: typeof ms === "number" ? ms : null, repeat });
    timers.set(id, { run, repeat });
    return {
      remove() {
        if (timers.delete(id)) ask("timer.clear", { id });
      },
    };
  };

  const tick = (ids) => {
    for (const id of ids) {
      // One run before it may have removed it.
      const due = timers.get(id);
      if (due === undefined) continue;
      if (!due.repeat) timers.delete(id);
      try {
        due.run();
      } catch (error) {
        log(ERROR)(`a timer's handler threw: ${error}`);
      }
    }
  };

  // What the manifest says of the plugin, asked for when first read.
  let own;
  const frozen = (value) => {
    if (typeof value === "object" && value !== null) {
      Object.values(value).forEach(frozen);
      Object.freeze(value);
    }
    return value;
  };

  const dx = Object.freeze({
    get plugin() {
      return (own ??= frozen(ask("plugin.info", {})));
    },
    on(event, handler) {
      if (typeof handler !== "function") throw new TypeError("on() needs a function");
      ask("subscribe", { event: String(event) });
      const list = handlers.get(event) ?? [];
      handlers.set(event, list);
      list.push(handler);
      return {
        remove() {
          const at = list.indexOf(handler);
          if (at >= 0) list.splice(at, 1);
        },
      };
    },
    style(target, style) {
      const id = ++lastRule;
      ask("style.add", { id, target, style });
      return {
        remove() {
          ask("style.remove", { id });
        },
      };
    },
    block(what) {
      const id = ++lastBlock;
      ask("block.add", { id, what: String(what) });
      return {
        remove() {
          ask("block.remove", { id });
        },
      };
    },
    device: Object.freeze({
      copy(text) {
        ask("device.copy", { text: String(text) });
      },
      openLink(url) {
        ask("device.open", { url: String(url) });
      },
      saveFile(name, text) {
        ask("device.save", { file: String(name), text: String(text) });
      },
    }),
    presence: Object.freeze({
      refresh() {
        ask("presence.refresh", {});
      },
    }),
    log: Object.freeze({ info: log(INFO), warn: log(WARN), error: log(ERROR) }),
    icons: Object.freeze({ replace: missing("icons.replace") }),
    ui: Object.freeze({ slot, menu: openMenu }),
    users: Object.freeze({
      get: (id) => ask("users.get", { id: String(id) }),
      me: () => ask("users.me", {}),
    }),
    guilds: Object.freeze({ get: (id) => ask("guilds.get", { id: String(id) }) }),
    channels: Object.freeze({ get: (id) => ask("channels.get", { id: String(id) }) }),
    members: Object.freeze({
      get: (guildId, userId) => ask("members.get", { guild: String(guildId), user: String(userId) }),
    }),
    voice: Object.freeze({ get: (userId) => ask("voice.get", { user: String(userId) }) }),
    permissions: Object.freeze({ has: (permission) => ask("permissions.has", { permission: String(permission) }) }),
    settings: Object.freeze({ get: (key) => ask("settings.get", { key: String(key) }) }),
    setTimeout: timer("setTimeout", false),
    setInterval: timer("setInterval", true),
    storage: Object.freeze({
      get: (key) => ask("storage.get", { key: String(key) }),
      set(key, value) {
        // Turned into JSON once: a large value costs much of the budget.
        const json = JSON.stringify(value);
        if (json === undefined) throw new TypeError("storage.set() needs a value JSON can hold");
        send(`{"name":"storage.set","key":${JSON.stringify(String(key))},"value":${json}}`);
      },
      delete(key) {
        ask("storage.delete", { key: String(key) });
      },
    }),
    fetch: missing("fetch"),
  });

  const dispatch = (event, data) => {
    const fields = JSON.parse(data);
    if (event === "press") {
      press(fields.button);
      return "{}";
    }
    if (event === "menuClosed") {
      if (menu?.opened === fields.opened) {
        menu = null;
        ask("ui.menu.close", {});
      }
      return "{}";
    }
    if (event === "timer") {
      tick(fields.ids);
      return "{}";
    }
    if (event === "messageSend") {
      return sendMessage(fields, handlers.get(event) ?? [], log(ERROR));
    }
    if (event === "presenceSend") {
      return sendPresence(fields, handlers.get(event) ?? [], log(ERROR));
    }
    if (event === "messageView") {
      return viewMessages(fields, handlers.get(event) ?? [], log(ERROR));
    }
    if (event === "userView" || event === "memberView") {
      return viewNames(event, fields, handlers.get(event) ?? [], log(ERROR));
    }
    let keep = false;
    // Told to Dexcord, which logs it: what a reader of messages logs is lost.
    let refused = false;
    for (const handler of [...(handlers.get(event) ?? [])]) {
      // What a handler asked for counts only if it returns, and only what it
      // asked for before returning.
      let asked = false;
      let open = true;
      const { mayKeep, ...given } = fields;
      if (event === "messageDelete") {
        given.keep = () => {
          if (!mayKeep) {
            refused = true;
            throw new Error('this needs the permission "messages.keep" in dexcord-plugin.toml');
          }
          if (open) asked = true;
        };
      }
      try {
        handler(Object.freeze(given));
        keep ||= asked;
      } catch (error) {
        log(ERROR)(`${event} handler threw: ${error}`);
      } finally {
        open = false;
      }
    }
    return JSON.stringify({ keep, refused });
  };

  return { dx, dispatch };
};
