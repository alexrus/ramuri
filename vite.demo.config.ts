// Browser build of the app for the landing page's live demo (site/demo/).
// The Tauri APIs are replaced by fakes that answer from recorded fixtures (web-demo/).
// Output is a single classic script so the page also works when opened from disk.
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const fake = (name: string) => fileURLToPath(new URL(`./web-demo/fake/${name}.ts`, import.meta.url));

/** Module scripts do not run from file://; the IIFE bundle runs as a deferred classic script. */
function classicScripts(): Plugin {
  return {
    name: "ramuri-demo-classic-scripts",
    enforce: "post",
    transformIndexHtml(html) {
      return html
        .replace(/<script type="module" crossorigin src=/g, "<script defer src=")
        .replace(/ crossorigin/g, "");
    },
  };
}

export default defineConfig({
  root: "web-demo",
  base: "./",
  plugins: [svelte(), classicScripts()],
  define: { "import.meta.env.VITE_RAMURI_DEMO": JSON.stringify("0") },
  resolve: {
    alias: {
      "@tauri-apps/api/core": fake("core"),
      "@tauri-apps/api/event": fake("event"),
      "@tauri-apps/api/path": fake("path"),
      "@tauri-apps/api/window": fake("window"),
      "@tauri-apps/api/webview": fake("webview"),
      "@tauri-apps/plugin-dialog": fake("dialog"),
    },
  },
  build: {
    outDir: "../site/demo",
    emptyOutDir: true,
    modulePreload: false,
    rollupOptions: {
      output: { format: "iife", inlineDynamicImports: true },
    },
  },
});
