import "./lib/theme.css";
import { mount } from "svelte";
import { on } from "./lib/ipc";
import { initSettings } from "./lib/stores/settings.svelte";
import { applyTheme, applyFontSize } from "./lib/theme";
import { installSelectAll } from "./lib/selectAll";
import App from "./App.svelte";

const app = mount(App, { target: document.getElementById("app")! });
installSelectAll();

// Theme and text size follow the settings: initial value, then every change. A failed init
// (fatal startup) leaves the OS theme in place.
void (async () => {
  try {
    await on("settings-changed", (s) => {
      applyTheme(s.theme);
      void applyFontSize(s.fontSize);
    });
    const s = await initSettings();
    applyTheme(s.theme);
    void applyFontSize(s.fontSize);
  } catch (e) {
    console.error("theme init failed", e);
  }
})();

export default app;
