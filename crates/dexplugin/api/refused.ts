// Type-checked, never run: what Dexcord would refuse must not type-check, also
// where TypeScript does not look for unknown fields, as in what `render`
// returns. A line that stops being an error fails the check.
import type { Dexcord } from "dexcord";

export const refused = (dx: Dexcord) => {
  // @ts-expect-error no icons on buttons yet
  dx.ui.slot("titleBar", () => ({ type: "button", label: "a", icon: "Lock", onPress: () => {} }));
  // @ts-expect-error no colours on texts yet
  dx.ui.slot("composer", () => ({ type: "text", text: "a", color: "#ffffff" }));
  // @ts-expect-error a slot's row has no gap
  dx.ui.slot("titleBar", () => ({ type: "row", gap: 4, children: [] }));
  dx.ui.slot("titleBar", () => ({
    type: "button",
    label: "a",
    onPress: (press) => {
      // @ts-expect-error no backgrounds in menus yet
      dx.ui.menu(press, () => ({ type: "column", background: "#000000", children: [] }));
      // @ts-expect-error no text input yet
      dx.ui.menu(press, () => ({ type: "input", value: "", onChange: () => {} }));
    },
  }));
  // @ts-expect-error no panel of the user yet
  dx.ui.slot("userPanel", () => null);
  // @ts-expect-error not a thing that can be blocked
  dx.block("/api/v9/science");
  dx.on("presenceSend", (draft) => {
    // @ts-expect-error not a status
    draft.status = "busy";
    // @ts-expect-error a custom status is an account setting
    draft.add({ type: "custom", name: "a" });
  });
  // @ts-expect-error no network yet
  dx.fetch("https://example.com");
  // @ts-expect-error what the manifest says is read only
  dx.plugin.version = "2.0.0";
  // @ts-expect-error and so is what is in its lists
  dx.plugin.tags.push("new");
};
