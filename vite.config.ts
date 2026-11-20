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
  resolve: mode === "test" ? { conditions: ["browser"] } : undefined,
  test: {
    passWithNoTests: true,
    include: ["src/**/*.test.ts"],
  },
}));
