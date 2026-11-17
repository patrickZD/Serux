import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The config lives in ui/, so pin the root here and let every npm script
// pass `--config ui/vite.config.ts` from the repository root.
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { outDir: "../dist", emptyOutDir: true },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
