// What the handlers of `userView` and `memberView` are given, once for each
// name, and what they made of it, as Dexcord reads it.
(event, names, handlers, report) => {
  "use strict";

  // Half of a split character cannot be shown; unreplaced it would make the
  // whole answer unreadable.
  const text = (value) => String(value).replace(/\p{Surrogate}/gu, "\uFFFD");

  // What a handler may set of each: its name, and its pictures.
  const member = event === "memberView";
  const fields = [member ? "nick" : "name", "avatar", "banner"];
  // `undefined` is what a lookup that found nothing gives: it sets nothing, as
  // does anything else that is no text. `null` shows no nickname or picture.
  const read = (field, value, before) => {
    if (typeof value === "string") return field === "nick" && value === "" ? null : text(value);
    return field !== "name" && value === null ? null : before;
  };

  // One report for a call: a handler that fails would fail on every name.
  let failed = false;

  const one = (given) => {
    let values = {};
    for (const field of fields) values[field] = given[field] ?? null;
    // Each handler sees what the ones before it made of them.
    for (const handler of [...handlers]) {
      const next = { ...values };
      let open = true;
      const view = { ...given };
      for (const field of fields) {
        Object.defineProperty(view, field, {
          enumerable: true,
          get: () => next[field],
          set(wanted) {
            if (open) next[field] = read(field, wanted, next[field]);
          },
        });
      }
      try {
        handler(Object.freeze(view));
        values = next;
      } catch (error) {
        if (!failed) report(`${event} handler threw: ${error}`);
        failed = true;
      } finally {
        open = false;
      }
    }
    const changed = {};
    for (const field of fields) {
      if (values[field] === (given[field] ?? null)) continue;
      changed[field] = field === "nick" ? (values[field] ?? "") : values[field];
    }
    return Object.keys(changed).length > 0 ? changed : null;
  };

  return JSON.stringify(names.map(one));
};
