// Deleted messages stay on screen, marked red.
// Permissions: messages, appearance.
import type { Plugin } from "dexcord";

const plugin: Plugin = (dx) => {
  dx.on("messageDelete", (event) => {
    event.keep();
    dx.style({ message: event.id }, { background: "#5c1a1a" });
  });
};

export default plugin;
