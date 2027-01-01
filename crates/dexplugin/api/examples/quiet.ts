// Others do not see the user typing, and Discord's usage statistics are not uploaded.
// Permissions: block. Setting: `typing`, a boolean.
import type { Plugin } from "dexcord";

const plugin: Plugin = (dx) => {
  dx.block("analytics");
  if (dx.settings.get<boolean>("typing")) dx.block("typing");
};

export default plugin;
