import "../lib/theme.css";
import { mount } from "svelte";
import { on } from "../lib/ipc";
import { initGitHub } from "../lib/stores/github.svelte";
import { initSettings } from "../lib/stores/settings.svelte";
import { applyTheme, applyZoom } from "../lib/theme";
import { installSelectAll } from "../lib/selectAll";
import SettingsApp from "./SettingsApp.svelte";

const app = mount(SettingsApp, { target: document.getElementById("app")! });
installSelectAll();

// Theme and zoom follow the settings: initial value, then every change. A failed init
// (fatal startup) leaves the OS theme in place.
void (async () => {
  try {
    await on("settings-changed", (s) => {
      applyTheme(s.theme);
      void applyZoom(s.uiZoom);
    });
    const s = await initSettings();
    applyTheme(s.theme);
    void applyZoom(s.uiZoom);
    await initGitHub();
  } catch (e) {
    console.error("theme init failed", e);
  }
})();

export default app;
