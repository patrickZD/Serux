// @vitest-environment node
import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

// CLAUDE.md: TypeScript runs in strict mode and `any` is forbidden. This test
// proves the lint configuration actually rejects `any`, so the rule cannot rot.
describe("lint gate", () => {
  it("reports no-explicit-any for a file that uses any", async () => {
    const eslint = new ESLint({ cwd: process.cwd(), ignore: false });

    const results = await eslint.lintFiles(["ui/src/lint/no-any.fixture.ts"]);

    const ruleIds = results.flatMap((r) => r.messages.map((m) => m.ruleId));
    expect(ruleIds).toContain("@typescript-eslint/no-explicit-any");
  });
});
