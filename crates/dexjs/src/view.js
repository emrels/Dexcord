// What the handlers of `messageView` are given, once for each message, and what
// they changed of it, as Dexcord reads it.
(messages, handlers, report) => {
  "use strict";

  // Half of a split character cannot be shown; unreplaced it would make the
  // whole answer unreadable.
  const text = (value) => String(value).replace(/\p{Surrogate}/gu, "\uFFFD");

  const copy = (shown) => ({ ...shown, attachments: shown.attachments.map((a) => ({ ...a })) });

  // One report for a call: a handler that fails would fail on every message.
  let failed = false;

  const one = (fields) => {
    const given = {
      content: fields.content,
      hide: false,
      hideEmbeds: false,
      attachments: fields.attachments.map(({ spoiler }) => ({ spoiler, hidden: false })),
    };
    let message = given;
    // Each handler sees what the ones before it made of the message.
    for (const handler of [...handlers]) {
      const next = copy(message);
      let open = true;
      const attachments = fields.attachments.map(({ name }, index) =>
        Object.freeze({
          name,
          get spoiler() {
            return next.attachments[index].spoiler;
          },
          set spoiler(value) {
            if (open) next.attachments[index].spoiler = Boolean(value);
          },
          hide() {
            if (open) next.attachments[index].hidden = true;
          },
        }),
      );
      const view = Object.freeze({
        id: fields.id,
        channelId: fields.channelId,
        guildId: fields.guildId,
        author: Object.freeze({ ...fields.author }),
        sentAt: fields.sentAt,
        attachments: Object.freeze(attachments),
        get content() {
          return next.content;
        },
        set content(value) {
          if (open) next.content = text(value);
        },
        hide() {
          if (open) next.hide = true;
        },
        hideEmbeds() {
          if (open) next.hideEmbeds = true;
        },
      });
      try {
        handler(view);
        message = next;
      } catch (error) {
        if (!failed) report(`messageView handler threw: ${error}`);
        failed = true;
      } finally {
        open = false;
      }
      if (message.hide) return { hide: true };
    }

    const changed = {};
    if (message.content !== given.content) changed.content = message.content;
    if (message.hideEmbeds) changed.hideEmbeds = true;
    const files = message.attachments.map((file, index) => {
      const before = given.attachments[index];
      if (file.hidden) return { hidden: true };
      return file.spoiler === before.spoiler ? null : { spoiler: file.spoiler };
    });
    if (files.some((file) => file !== null)) changed.attachments = files;
    return Object.keys(changed).length === 0 ? null : changed;
  };

  return JSON.stringify(messages.map(one));
};
