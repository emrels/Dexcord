// What the handlers of `userView` and `memberView` are given, once for each
// name, and what they made of it, as Dexcord reads it.
(event, names, handlers, report) => {
  "use strict";

  // Half of a split character cannot be shown; unreplaced it would make the
  // whole answer unreadable.
  const text = (value) => String(value).replace(/\p{Surrogate}/gu, "\uFFFD");

  // The one thing of each that a handler may set.
  const member = event === "memberView";
  const field = member ? "nick" : "name";
  // `undefined` is what a lookup that found nothing gives: it sets nothing, as
  // does anything else that is no name.
  const read = (value, before) => {
    if (typeof value === "string") return member && value === "" ? null : text(value);
    return member && value === null ? null : before;
  };

  // One report for a call: a handler that fails would fail on every name.
  let failed = false;

  const one = (fields) => {
    let value = fields[field] ?? null;
    // Each handler sees what the ones before it made of the name.
    for (const handler of [...handlers]) {
      let next = value;
      let open = true;
      const view = { ...fields };
      Object.defineProperty(view, field, {
        enumerable: true,
        get: () => next,
        set(wanted) {
          if (open) next = read(wanted, next);
        },
      });
      try {
        handler(Object.freeze(view));
        value = next;
      } catch (error) {
        if (!failed) report(`${event} handler threw: ${error}`);
        failed = true;
      } finally {
        open = false;
      }
    }
    if (value === (fields[field] ?? null)) return null;
    return { [field]: value ?? "" };
  };

  return JSON.stringify(names.map(one));
};
