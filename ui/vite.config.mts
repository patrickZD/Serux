import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The config lives in ui/, so pin the root here and let every npm script
// pass `--config ui/vite.config.ts` from the repository root.
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    // Keep /*! ... */ licence comments, such as the Lucide icons one (ISC needs
    // the notice in every copy, DESIGN.md 3.1.14).
    rolldownOptions: { output: { comments: { legal: true } } },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["src/test/setup.ts"],
  },
});
