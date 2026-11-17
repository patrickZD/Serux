// AC-24 contrast gate. The checks live in ui/src/theme/contrast.test.ts so
// they share one implementation with `npm test`.
import { spawnSync } from "node:child_process";

const result = spawnSync("node", ["tools/run-vitest-file.mjs", "ui/src/theme/contrast.test.ts"], {
  stdio: "inherit",
});
process.exit(result.status ?? 1);
