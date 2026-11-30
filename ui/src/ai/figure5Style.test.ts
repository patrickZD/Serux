// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "ai.css"), "utf8");

/** The last rule with exactly this selector: later rules win, as in the page. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.[\]+*>:()]/g, (c) => "\\" + c);
  const all = [...css.matchAll(new RegExp(String.raw`(^|\n)${escaped}\s*\{([^}]*)\}`, "g"))];
  const last = all[all.length - 1];
  if (last === undefined) {
    throw new Error(`rule not found: ${selector}`);
  }
  return last[2] ?? "";
}

// Mockup figure 5 measured in a browser (2026-11-30): the page is `13px/1.5` in
// "Segoe UI", "Microsoft YaHei"; a message has a 14px left padding and a 3px bar; the
// line above the sender is 11px/1.5 muted; the conversation has 10px 12px padding and
// 14px between turns (`.conv`, `.msg`). The panel takes these values from the figure,
// not from the other panels, which keep their own size.
describe("the AI sidebar follows figure 5", () => {
  it("sets the text in the face and size of the figure", () => {
    const panel = rule(".srx-ai");
    expect(panel).toMatch(/font-size:\s*13px/);
    expect(panel).toMatch(/font-family:[^;]*"Segoe UI"[^;]*"Microsoft YaHei"/);
    expect(panel).toMatch(/line-height:\s*1\.5/);
  });

  it("does not set its own, larger line height on a message", () => {
    expect(rule(".srx-ai__msg")).not.toMatch(/line-height:\s*1\.6/);
  });

  it("puts the sender above the text in 11px muted, 2px apart", () => {
    const who = rule(".srx-ai__who");
    expect(who).toMatch(/font-size:\s*11px/);
    expect(who).toMatch(/margin-bottom:\s*2px/);
    expect(who).toMatch(/color:\s*var\(--srx-fg-muted\)/);
  });

  it("pads the conversation 10px 12px", () => {
    expect(rule(".srx-ai__list")).toMatch(/padding:\s*10px 12px/);
  });

  it("keeps the 3px bar, 4px in from top and bottom, on a question", () => {
    const bar = rule(".srx-ai__msg--user::before");
    expect(bar).toMatch(/width:\s*3px/);
    expect(bar).toMatch(/top:\s*4px/);
    expect(bar).toMatch(/bottom:\s*4px/);
    expect(bar).toMatch(/opacity:\s*0\.8/);
  });
});
