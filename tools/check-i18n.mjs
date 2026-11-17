// AC-24 / RL-19 gate: en/zh key sets equal, no hardcoded text or colors in ui/src.
import { spawnSync } from "node:child_process";

const result = spawnSync("node", ["tools/run-vitest-file.mjs", "ui/src/i18n/gate.test.ts"], {
  stdio: "inherit",
});
process.exit(result.status ?? 1);
