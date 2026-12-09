import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory } from "./fakeHistory";
import type { SkillView } from "./skills";

// The model picker and its Skills (T163, spec 3.1.5, mockup figure 5 "qwen2.5-32b · 24 Skills").

const SKILLS: SkillView[] = [
  { name: "ethernet-link", source: "personal", version: "1.2", description: "Ethernet link check", problem: null },
  { name: "thermal-check", source: "builtin", version: null, description: "Temperature", problem: null },
  { name: "broken-one", source: "personal", version: null, description: null, problem: "frontmatter_invalid" },
  { name: "flash", source: "builtin", version: null, description: "x", problem: "overridden" },
];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount(skills: SkillView[] = SKILLS): Promise<FakeAi> {
  const api = createFakeAi(blankSnapshot());
  api.setOptions([{ id: "lab", name: "Lab vLLM", model: "qwen2.5-32b", protocol: "openai", analysisOnly: false }]);
  api.setSkills(skills);
  render(
    <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
      collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  await act(async () => {});
  return api;
}

const picker = () => screen.getByRole("button", { name: /qwen2\.5-32b/ });

describe("the model picker's Skills", () => {
  // Maintainer 2026-12-02: the button is the model and nothing else, with Skills or without.
  it("names only the model on the button", async () => {
    await mount();
    expect(screen.getByRole("button", { name: "qwen2.5-32b" })).toBeTruthy();
  });

  it("names only the model when there are no Skills either", async () => {
    await mount([]);
    expect(screen.getByRole("button", { name: "qwen2.5-32b" })).toBeTruthy();
  });

  it("lists every Skill below the models: name, source, version", async () => {
    await mount();
    fireEvent.click(picker());
    const group = await screen.findByRole("group", { name: "Skill" });
    const rows = within(group).getAllByRole("button");
    expect(rows.map((r) => r.textContent)).toEqual([
      expect.stringContaining("ethernet-link"),
      expect.stringContaining("thermal-check"),
      expect.stringContaining("broken-one"),
      expect.stringContaining("flash"),
    ]);
    expect(rows[0]?.textContent).toContain("v1.2");
    expect(rows[0]?.textContent).toContain("personal");
    expect(rows[1]?.textContent).toContain("built-in");
  });

  it("shows each description on one line as plain text, with the full text in a title", async () => {
    await mount([
      { name: "html-one", source: "personal", version: null, description: "<i>Link</i> check", problem: null },
      { name: "no-desc", source: "builtin", version: null, description: null, problem: null },
    ]);
    fireEvent.click(picker());
    const group = await screen.findByRole("group", { name: "Skill" });
    const [first, second] = within(group).getAllByRole("button");
    const desc = first?.querySelector(".srx-ai__pickdesc");
    expect(desc?.textContent).toBe("<i>Link</i> check");
    expect(desc?.getAttribute("title")).toBe("<i>Link</i> check");
    expect(first?.querySelector("i")).toBeNull();
    expect(second?.querySelector(".srx-ai__pickdesc")).toBeNull();
  });

  it("keeps the models in their own listbox, apart from the Skills", async () => {
    await mount();
    fireEvent.click(picker());
    const models = await screen.findByRole("listbox", { name: "Model" });
    expect(within(models).getAllByRole("option")).toHaveLength(1);
  });

  it("greys a Skill that did not load and writes the reason", async () => {
    await mount();
    fireEvent.click(picker());
    const group = await screen.findByRole("group", { name: "Skill" });
    const broken = within(group).getByRole("button", { name: /broken-one/ }) as HTMLButtonElement;
    expect(broken.disabled).toBe(true);
    expect(broken.textContent).toContain("The frontmatter cannot be read");
    const hidden = within(group).getByRole("button", { name: /flash/ }) as HTMLButtonElement;
    expect(hidden.disabled).toBe(true);
    expect(hidden.textContent).toContain("Hidden by a personal Skill of the same name");
  });

  it("puts /<name> in the box when a Skill is picked, and closes the list", async () => {
    const api = await mount();
    fireEvent.click(picker());
    const group = await screen.findByRole("group", { name: "Skill" });
    fireEvent.click(within(group).getByRole("button", { name: /thermal-check/ }));
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("/thermal-check ");
    expect(screen.queryByRole("group", { name: "Skill" })).toBeNull();
    expect(api.calls).toEqual([]);
  });

  it("does nothing when a Skill that did not load is clicked", async () => {
    await mount();
    fireEvent.click(picker());
    const group = await screen.findByRole("group", { name: "Skill" });
    fireEvent.click(within(group).getByRole("button", { name: /broken-one/ }));
    // The open picker has its own search box, so read the composer by its tag.
    expect(document.querySelector<HTMLTextAreaElement>("textarea.srx-ai__input")?.value).toBe("");
  });
});
