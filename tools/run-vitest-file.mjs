// Run one vitest file through the project config and forward its exit code.
// Usage: node tools/run-vitest-file.mjs <test-file>
import { spawnSync } from "node:child_process";

const file = process.argv[2];
if (!file) {
  console.error("usage: node tools/run-vitest-file.mjs <test-file>");
  process.exit(2);
}
const result = spawnSync("npx", ["vitest", "run", "--config", "ui/vite.config.mts", file], {
  stdio: "inherit",
  shell: true,
});
process.exit(result.status ?? 1);
