import { describe, expect, it } from "vitest";
import en from "./en.json";
import zh from "./zh.json";

// User rule: no "..." and no "…" in any user-visible copy.
function collect(node: unknown, path: string, out: Array<[string, string]>): void {
  if (typeof node === "string") {
    out.push([path, node]);
  } else if (node !== null && typeof node === "object") {
    for (const [k, v] of Object.entries(node)) collect(v, `${path}.${k}`, out);
  }
}

describe("locale copy has no ellipsis", () => {
  for (const [name, data] of [["zh", zh], ["en", en]] as const) {
    it(`${name}.json contains no "..." or "…"`, () => {
      const all: Array<[string, string]> = [];
      collect(data, name, all);
      const bad = all.filter(([, v]) => /\.\.\.|…/.test(v)).map(([k]) => k);
      expect(bad).toEqual([]);
    });
  }
});
