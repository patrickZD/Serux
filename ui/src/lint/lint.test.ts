// @vitest-environment node
import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

// CLAUDE.md: TypeScript runs in strict mode and `any` is forbidden. This test
// proves the lint configuration actually rejects `any`, so the rule cannot rot.
describe("lint gate", () => {
  // Loading ESLint plus its parser is slow; the default 5 s is not enough on a
  // machine under load, so the test gets 30 s. It still takes about 7 s on idle.
  it("reports no-explicit-any for a file that uses any", { timeout: 30000 }, async () => {
    const eslint = new ESLint({ cwd: process.cwd(), ignore: false });

    const results = await eslint.lintFiles(["ui/src/lint/no-any.fixture.ts"]);

    const ruleIds = results.flatMap((r) => r.messages.map((m) => m.ruleId));
    expect(ruleIds).toContain("@typescript-eslint/no-explicit-any");
  });
});
