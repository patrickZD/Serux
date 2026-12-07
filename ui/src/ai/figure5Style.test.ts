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
    // DESIGN.md 3.6 (maintainer 2026-11-30): 1.65, the answer text of figure 15; figure 5's 1.5 read too tight.
    expect(panel).toMatch(/line-height:\s*1\.65/);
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

  // A later question has a line above it. The list already puts 10px between
  // items, so the rule adds no margin of its own (it used to add 10px more: 20px
  // above the line against the figure's 10px). Under the line the question is
  // padded 12px; the dot and the bar sit beside the sender line, as in figure 5,
  // so they move down by that padding instead of sticking to the line.
  it("leaves the list's own gap as the only space above the line of a later question", () => {
    const later = rule(".srx-ai__list > * + .srx-ai__msg--user");
    expect(later).toMatch(/margin-top:\s*0/);
    expect(later).toMatch(/padding-top:\s*12px/);
    expect(later).toMatch(/border-top:\s*1px solid var\(--srx-line\)/);
    expect(rule(".srx-ai__list")).toMatch(/gap:\s*10px/);
  });

  it("puts the dot and the bar of a later question beside its sender line, not on the line", () => {
    expect(rule(".srx-ai__list > * + .srx-ai__msg--user > .srx-ai__cp")).toMatch(/top:\s*10px/);
    expect(rule(".srx-ai__list > * + .srx-ai__msg--user::before")).toMatch(/top:\s*16px/);
  });

  it("keeps the 3px bar, 4px in from top and bottom, on a question", () => {
    const bar = rule(".srx-ai__msg--user::before");
    expect(bar).toMatch(/width:\s*3px/);
    expect(bar).toMatch(/top:\s*4px/);
    expect(bar).toMatch(/bottom:\s*4px/);
    expect(bar).toMatch(/opacity:\s*0\.8/);
  });

  // The conversation tab stands on the line under the row like a terminal tab (maintainer
  // 2026-12-02: a closed chip floating in the row looked odd).
  it("sets the conversation tab on the row's bottom line", () => {
    const tab = rule(".srx-ai__chat");
    expect(tab).toMatch(/border-bottom:\s*0/);
    expect(tab).toMatch(/border-radius:\s*5px 5px 0 0/);
    expect(tab).toMatch(/margin-bottom:\s*-1px/);
    expect(rule(".srx-ai__tabs")).toMatch(/padding:\s*4px 6px 0/);
  });

  // The `/` and `@` menus: a row answers the pointer like the highlighted one (maintainer
  // 2026-12-07: nothing happened when the pointer rested on an `@` option).
  it("lights a menu row under the pointer like the highlighted one", () => {
    expect(rule(".srx-ai__slashitem:hover")).toMatch(/background:\s*color-mix\(in srgb, var\(--srx-accent-primary\) 14%/);
  });

  // The time form of the `@` menu: the hint and the button sit inside the card's padding, and
  // the two fields line up (maintainer 2026-12-07: the layout was untidy).
  it("sets the time form's hint and button inside the card's padding", () => {
    expect(rule(".srx-ai__mention .srx-ai__hint")).toMatch(/padding:\s*2px 10px/);
    expect(rule(".srx-ai__mention .srx-ai__hint")).toMatch(/color:\s*var\(--srx-fg-muted\)/);
    expect(rule(".srx-ai__mention > .srx-ai__act")).toMatch(/margin:\s*4px 10px 8px/);
    expect(rule(".srx-ai__mentionfield input")).toMatch(/box-sizing:\s*border-box/);
  });
});
