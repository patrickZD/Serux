// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (file: string) => readFileSync(resolve(root, file), "utf-8");

const rule = (css: string, selector: string): string => {
  const start = css.indexOf(`${selector} {`);
  return start < 0 ? "" : css.slice(start, css.indexOf("}", start));
};

// Every dialog title bar has the height of the settings window's one (user feedback 2026-11-22).
describe("dialog title bars", () => {
  const headers: Array<[string, string, string]> = [
    ["theme/dialog.css", ".srx-nf__hd", "dialog card"],
    ["export/export.css", ".srx-exp__hd", "export and record viewer"],
    ["settings/settings.css", ".srx-set__hd", "settings"],
  ];
  const closers: Array<[string, string]> = [
    ["theme/dialog.css", ".srx-nf__x"],
    ["export/export.css", ".srx-exp__x"],
    ["settings/settings.css", ".srx-set__x"],
  ];

  it.each(headers)("%s %s (%s) has 6px of padding above and below", (file, selector) => {
    expect(rule(read(file), selector)).toMatch(/padding:\s*6px 14px/);
  });

  it.each(headers)("%s %s (%s) is at least 36px high, with or without a close button", (file, selector) => {
    expect(rule(read(file), selector)).toMatch(/min-height:\s*36px/);
  });

  it.each(closers)("%s %s is a 24px button", (file, selector) => {
    const block = rule(read(file), selector);

    expect(block).toMatch(/width:\s*24px/);
    expect(block).toMatch(/height:\s*24px/);
  });
});
