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
    ui: Object.freeze({ slot: missing("ui.slot"), menu: missing("ui.menu") }),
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
