// What the handlers of `presenceSend` are given, and what they changed of the
// user's status and activities, as Dexcord reads it.
(fields, handlers, report) => {
  "use strict";

  const STATUSES = ["online", "idle", "dnd", "invisible"];
  const TYPES = ["playing", "listening", "watching", "competing"];

  const text = (value, name) => {
    const whole = String(value).replace(/\p{Surrogate}/gu, "\uFFFD");
    if (whole.trim() === "" || [...whole].length > 128 || /\p{Cc}/u.test(whole)) {
      throw new Error(`${name} must be one line of 1 to 128 characters`);
    }
    return whole;
  };
  const described = ({ type = "playing", name, details, state, startedAt }) => {
    if (!TYPES.includes(type)) throw new Error(`type must be one of ${TYPES.join(", ")}`);
    const activity = { type, name: text(name, "name") };
    if (details !== undefined) activity.details = text(details, "details");
    if (state !== undefined) activity.state = text(state, "state");
    if (startedAt !== undefined) {
      if (!Number.isSafeInteger(startedAt) || startedAt < 0) {
        throw new Error("startedAt must be milliseconds since 1970");
      }
      activity.startedAt = startedAt;
    }
    return activity;
  };

  let status = fields.status;
  // `at` is the place of one that was there before this plugin.
  let activities = fields.activities.map((activity, at) => ({ activity, at }));
  // Each handler sees what the ones before it made of it.
  for (const handler of [...handlers]) {
    let nextStatus = status;
    let next = [...activities];
    let open = true;
    const draft = Object.freeze({
      get status() {
        return nextStatus;
      },
      set status(value) {
        if (!STATUSES.includes(value)) throw new Error(`status must be one of ${STATUSES.join(", ")}`);
        if (open) nextStatus = value;
      },
      activities: Object.freeze(
        activities.map((entry) =>
          Object.freeze({
            details: null,
            state: null,
            startedAt: null,
            ...entry.activity,
            remove() {
              if (open) next = next.filter((other) => other !== entry);
            },
          }),
        ),
      ),
      add(activity) {
        const added = described(activity);
        if (next.filter((entry) => entry.at === undefined).length >= 4) {
          throw new Error("a plugin adds at most 4 activities");
        }
        if (open) next.push({ activity: added });
      },
    });
    try {
      handler(draft);
      status = nextStatus;
      activities = next;
    } catch (error) {
      report(`presenceSend handler threw: ${error}`);
    } finally {
      open = false;
    }
  }

  const left = new Set(activities.map((entry) => entry.at));
  const changed = {
    removed: fields.activities.map((_, at) => at).filter((at) => !left.has(at)),
    added: activities.filter((entry) => entry.at === undefined).map((entry) => entry.activity),
  };
  if (status !== fields.status) changed.status = status;
  return JSON.stringify(changed);
};
