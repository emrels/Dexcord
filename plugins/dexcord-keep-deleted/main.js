// Deleted messages stay on screen, marked red.
//
// Only message ids are used, never what a message said. The newest 256 stay
// marked. Without Dexcord's native layer a message is kept but looks like any
// other.

/** @type {import("dexcord").Plugin} */
const plugin = (dx) => {
  dx.on("messageDelete", (event) => {
    event.keep();
    dx.style({ message: event.id }, { background: "#da373c4d" });
  });
};

export default plugin;
