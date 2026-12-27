// A button in the title bar that opens a menu of its own.
// Permissions: interface, appearance.
import type { Plugin, Subscription } from "dexcord";

const plugin: Plugin = (dx) => {
  let hidden: Subscription[] = [];

  const focus = (on: boolean) => {
    hidden.forEach((rule) => rule.remove());
    hidden = on
      ? ["nav-back", "nav-forward"].map((element) => dx.style({ element }, { hidden: true }))
      : [];
  };

  dx.ui.slot("titleBar", () => ({
    type: "button",
    label: "Focus",
    onPress: (press) => {
      const menu = dx.ui.menu(press, () => ({
        type: "column",
        gap: 8,
        padding: 12,
        children: [
          {
            type: "toggle",
            label: "Hide the arrows",
            on: hidden.length > 0,
            onChange: (on) => {
              focus(on);
              menu.update();
            },
          },
        ],
      }));
    },
  }));
};

export default plugin;
