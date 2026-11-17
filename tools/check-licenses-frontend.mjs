// AC-17 frontend half: production dependencies may only use the licenses that
// deny.toml allows for the Rust side (ADR-0003).
import { spawnSync } from "node:child_process";

const ALLOWED = [
  "MIT",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "Zlib",
  "0BSD",
  "CC0-1.0",
  "BSL-1.0",
  "Unicode-3.0",
  "Unicode-DFS-2016",
  "MPL-2.0",
].join(";");

const result = spawnSync(
  "npx",
  ["license-checker-rseidelsohn", "--production", "--summary", "--excludePrivatePackages", "--onlyAllow", ALLOWED],
  { stdio: "inherit", shell: true },
);
process.exit(result.status ?? 1);
