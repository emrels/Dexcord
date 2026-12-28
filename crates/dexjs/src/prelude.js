// Builds the `dx` object a plugin is given (see dexcord.d.ts) on top of the one
// way out of the sandbox, `host`. Dexcord checks every request again, so
// nothing here has to be trusted.
(host) => {
  "use strict";

  const ask = (name, args) => {
    const answer = JSON.parse(host(JSON.stringify({ name, ...args })));
    if (answer.error !== undefined) throw new Error(answer.error);
    return answer.value;
  };

  const handlers = new Map();
  let lastRule = 0;
  // The buttons of each slot, by the number each button was given.
  const slots = new Map();
  let lastSlot = 0;
  let lastButton = 0;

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

  // A slot is one line: rows fold into it.
  const flatten = (node, items, handlers) => {
    if (node === null || node === undefined) return;
    const fields = FIELDS[node.type];
    if (fields === undefined) throw new Error(`the node "${node.type}" is not available yet`);
    for (const [name, value] of Object.entries(node)) {
      if (value !== undefined && !fields.includes(name)) {
        throw new Error(`"${name}" of a ${node.type} is not available yet`);
      }
    }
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
    if (name === "composer" || name === "userPanel") {
      throw new Error(`the slot "${name}" is not available yet`);
    }
    if (name !== "titleBar") throw new Error(`there is no slot "${name}"`);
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
      ask("ui.slot", { id, items });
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

  const press = (button) => {
    for (const buttons of slots.values()) {
      const handler = buttons.get(button);
      if (handler === undefined) continue;
      try {
        handler(Object.freeze({ source: `button:${button}` }));
      } catch (error) {
        log(ERROR)(`onPress threw: ${error}`);
      }
      return;
    }
  };

  const dx = Object.freeze({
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
    log: Object.freeze({ info: log(INFO), warn: log(WARN), error: log(ERROR) }),
    icons: Object.freeze({ replace: missing("icons.replace") }),
    ui: Object.freeze({ slot, menu: missing("ui.menu") }),
    settings: Object.freeze({ get: missing("settings.get") }),
    storage: Object.freeze({
      get: missing("storage.get"),
      set: missing("storage.set"),
      delete: missing("storage.delete"),
    }),
    fetch: missing("fetch"),
  });

  const dispatch = (event, data) => {
    const fields = JSON.parse(data);
    if (event === "press") {
      press(fields.button);
      return "{}";
    }
    let keep = false;
    for (const handler of [...(handlers.get(event) ?? [])]) {
      // What a handler asked for counts only if it returns, and only what it
      // asked for before returning.
      let asked = false;
      let open = true;
      const given = { ...fields };
      if (event === "messageDelete") {
        given.keep = () => {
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
    return JSON.stringify({ keep });
  };

  return { dx, dispatch };
};
