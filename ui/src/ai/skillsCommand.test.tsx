import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory } from "./fakeHistory";
import type { SkillView } from "./skills";

// The `/skills` command: a list of every Skill (DESIGN.md 4.9.5, maintainer 2026-12-09).

const SKILLS: SkillView[] = [
  { name: "ethernet-link", source: "personal", version: "1.2", description: "Ethernet link check", problem: null },
  { name: "thermal-check", source: "builtin", version: null, description: "<b>Temperature</b> check", problem: null },
  { name: "broken-one", source: "personal", version: null, description: null, problem: "frontmatter_invalid" },
];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount(skills: SkillView[] = SKILLS): Promise<FakeAi> {
  const api = createFakeAi(blankSnapshot());
  api.setSkills(skills);
  render(
    <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
      collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  await act(async () => {});
  return api;
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(box(), { target: { value: text, selectionStart: text.length } });
const key = (k: string) => fireEvent.keyDown(box(), { key: k });
const list = () => screen.getByRole("listbox", { name: "Skills" });
const rows = () => within(list()).getAllByRole("option");

async function openList() {
  type("/skills");
  key("Enter");
  await act(async () => {});
}

describe("/skills", () => {
  it("is a local command that opens the list and clears the box", async () => {
    const api = await mount();
    await openList();
    expect(box().value).toBe("");
    // The draft entry first, then one row per Skill (DESIGN.md 4.9.7).
    expect(rows()).toHaveLength(4);
    expect(rows()[0]?.textContent).toContain("Draft a Skill from this conversation");
    expect(api.calls).toEqual([]);
  });

  it("shows name, one-line description, version and source; a broken one is greyed with its reason", async () => {
    await mount();
    await openList();
    const [, eth, therm, broken] = rows();
    expect(eth?.textContent).toContain("ethernet-link");
    expect(eth?.textContent).toContain("Ethernet link check");
    expect(eth?.textContent).toContain("v1.2");
    expect(eth?.textContent).toContain("personal");
    expect(therm?.textContent).toContain("built-in");
    expect(therm?.querySelector("b")).not.toBeNull();
    // Description is plain text (RL-15) with the full text in the title.
    expect(therm?.querySelector(".srx-ai__slashdesc")?.getAttribute("title")).toBe("<b>Temperature</b> check");
    expect(therm?.querySelectorAll("b")).toHaveLength(1);
    expect(broken?.getAttribute("aria-disabled")).toBe("true");
    expect(broken?.textContent).toContain("The frontmatter cannot be read");
    expect(broken?.className).toContain("srx-ai__skillrow--off");
  });

  it("moves with the arrow keys, hover, and Enter puts /<name> in the box", async () => {
    const api = await mount();
    await openList();
    expect(rows()[0]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowDown");
    expect(rows()[1]?.getAttribute("aria-selected")).toBe("true");
    fireEvent.mouseEnter(rows()[0] as HTMLElement);
    expect(rows()[0]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowUp");
    expect(rows()[3]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowDown");
    key("ArrowDown");
    key("ArrowDown");
    key("Enter");
    expect(box().value).toBe("/thermal-check ");
    expect(screen.queryByRole("listbox", { name: "Skills" })).toBeNull();
    expect(api.calls).toEqual([]);
  });

  it("Enter on a Skill that cannot load does nothing; a click on a good one fills the box", async () => {
    await mount();
    await openList();
    key("ArrowUp");
    key("Enter");
    expect(box().value).toBe("");
    expect(list()).toBeTruthy();
    fireEvent.click(rows()[1] as HTMLElement);
    expect(box().value).toBe("/ethernet-link ");
  });

  it("Esc closes it", async () => {
    await mount();
    await openList();
    key("Escape");
    expect(screen.queryByRole("listbox", { name: "Skills" })).toBeNull();
  });

  it("shows only the draft entry and an empty-state label when there are no Skills", async () => {
    await mount([]);
    await openList();
    expect(within(list()).queryAllByRole("option")).toHaveLength(1);
    expect(within(list()).getByText("No Skills")).toBeTruthy();
  });
});
