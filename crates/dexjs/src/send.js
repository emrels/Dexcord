// What the handlers of `messageSend` are given, and what they changed of the
// message, as Dexcord reads it.
(fields, handlers, report) => {
  "use strict";

  // Half of a split character cannot be sent; unreplaced it would make the
  // whole answer unreadable and the change be lost.
  const text = (value) => String(value).replace(/\p{Surrogate}/gu, "\uFFFD");

  const given = {
    content: fields.content,
    silent: fields.silent,
    mentionReply: fields.mentionReply,
    names: fields.attachments.map((attachment) => attachment.name),
  };
  let message = given;
  // Each handler sees what the ones before it made of the message.
  for (const handler of [...handlers]) {
    const next = { ...message, names: [...message.names] };
    let cancelled = false;
    let open = true;
    const attachments = next.names.map((_, index) =>
      Object.freeze({
        get name() {
          return next.names[index];
        },
        set name(value) {
          if (open) next.names[index] = text(value);
        },
      }),
    );
    const draft = Object.freeze({
      channelId: fields.channelId,
      editing: fields.editing,
      attachments: Object.freeze(attachments),
      get content() {
        return next.content;
      },
      set content(value) {
        if (open) next.content = text(value);
      },
      get silent() {
        return next.silent;
      },
      set silent(value) {
        if (open && !fields.editing) next.silent = Boolean(value);
      },
      get mentionReply() {
        return next.mentionReply;
      },
      set mentionReply(value) {
        if (open && next.mentionReply !== null) next.mentionReply = Boolean(value);
      },
      cancel() {
        if (open) cancelled = true;
      },
    });
    try {
      handler(draft);
      if (cancelled) return JSON.stringify({ cancel: true });
      message = next;
    } catch (error) {
      report(`messageSend handler threw: ${error}`);
    } finally {
      open = false;
    }
  }

  const changed = {};
  for (const key of ["content", "silent", "mentionReply"]) {
    if (message[key] !== given[key]) changed[key] = message[key];
  }
  if (message.names.some((name, index) => name !== given.names[index])) changed.names = message.names;
  return JSON.stringify(changed);
};
