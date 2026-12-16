// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const read = (rel: string): string =>
  readFileSync(resolve(here, rel), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

// Fields that draw their own eye button must hide the WebView2 native reveal control,
// otherwise two eyes show. SearchForm's key field has no own button, so it keeps the native one.
const WITH_OWN_EYE: Array<[string, string]> = [
  ["ssh.css", ".srx-ssh__secret input::-ms-reveal"],
  ["../settings/settings.css", ".srx-set__key-row input::-ms-reveal"],
];

const hides = (css: string, selector: string): boolean => {
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const hit = m[1]?.split(",").some((s) => s.trim() === selector) ?? false;
    if (hit && /display:\s*none/.test(m[2] ?? "")) return true;
  }
  return false;
};

describe("password fields with their own eye button", () => {
  it.each(WITH_OWN_EYE)("%s hides the native reveal control", (file, selector) => {
    expect(hides(read(file), selector)).toBe(true);
  });
});
