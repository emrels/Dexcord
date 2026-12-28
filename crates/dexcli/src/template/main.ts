// A button in Discord's title bar that counts its presses.
//
// `dexcli plugin install <this folder>` installs it. dexcord.d.ts, next to this
// file, says what else a plugin can do and which permission each thing needs.

import type { Plugin } from "dexcord";

const plugin: Plugin = (dx) => {
  let presses = 0;
  const button = dx.ui.slot("titleBar", () => ({
    type: "button",
    label: `Pressed ${presses}`,
    onPress: () => {
      presses += 1;
      button.update();
    },
  }));
};

export default plugin;
