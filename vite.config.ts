import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**"] },
  },
  build: {
    // File icons stay separate assets, loaded only when shown; everything else keeps Vite's default.
    assetsInlineLimit: (file: string) => (file.includes("material-icon-theme") ? false : undefined),
    rollupOptions: {
      // Two pages: the main window and the Settings window (paths relative to the root).
      input: { main: "index.html", settings: "settings.html" },
    },
  },
  resolve: mode === "test" ? { conditions: ["browser"] } : undefined,
  test: {
    passWithNoTests: true,
    include: ["src/**/*.test.ts"],
    setupFiles: ["src/test/dialogStub.ts"],
    // Keep theme.css text for buttonStyles.test.ts (`?raw`); other CSS stays stubbed.
    css: { include: [/theme\.css/] },
  },
}));
