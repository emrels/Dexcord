// Replaces shortcuts in the messages the user sends.
// Permissions: outgoing. Setting: `from` and `to`, two strings.
import type { Plugin } from "dexcord";

const plugin: Plugin = (dx) => {
  dx.on("messageSend", (draft) => {
    const from = dx.settings.get<string>("from");
    if (from === "") return;
    draft.content = draft.content.split(from).join(dx.settings.get<string>("to"));
  });
};

export default plugin;
