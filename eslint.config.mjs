import { defineConfig } from "eslint/config";
import tseslint from "typescript-eslint";

export default defineConfig(
  {
    // The fixture intentionally breaks no-explicit-any; ui/src/lint/lint.test.ts
    // lints it with ignores disabled to prove the rule is active.
    ignores: ["dist", "node_modules", "target", "src-tauri", ".claude", "ui/src/lint/no-any.fixture.ts"],
  },
  ...tseslint.configs.recommended,
);
