import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory } from "./fakeHistory";
import type { SkillView } from "./skills";

// The Skills below the local commands of the `/` menu (T163, DESIGN.md 4.9.16, AC-211).

const SKILLS: SkillView[] = [
  { name: "ethernet-link", source: "personal", version: "1.2", description: "Ethernet link check", problem: null },
  { name: "thermal-check", source: "builtin", version: null, description: "Temperature and fan check", problem: null },
  { name: "help", source: "personal", version: null, description: "Same name as a local command", problem: null },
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
  // The list is read when the panel opens.
  await act(async () => {});
  return api;
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(box(), { target: { value: text, selectionStart: text.length } });
const key = (k: string) => fireEvent.keyDown(box(), { key: k });
const options = () => screen.getAllByRole("option").map((o) => o.textContent ?? "");

describe("the Skills in the slash menu", () => {
  it("lists the loadable Skills below the seven commands, under a Skill label", async () => {
    await mount();
    type("/");
    const list = within(screen.getByRole("listbox"));
    const names = screen.getAllByRole("option").map((o) => o.querySelector("b")?.textContent);
    expect(names).toEqual([
      "/resume", "/new", "/model", "/stop", "/aside", "/skills", "/help", "/ethernet-link", "/thermal-check",
    ]);
    expect(list.getByText("Skill")).toBeTruthy();
  });

  it("shows each Skill's description, version and source", async () => {
    await mount();
    type("/eth");
    const [ethernet] = screen.getAllByRole("option");
    expect(ethernet?.textContent).toContain("Ethernet link check");
    expect(ethernet?.textContent).toContain("v1.2");
    expect(ethernet?.textContent).toContain("personal");
    type("/therm");
    expect(screen.getAllByRole("option")[0]?.textContent).toContain("built-in");
  });

  // Maintainer 2026-12-02: Tab chooses a Skill like Enter does; neither sends it.
  it("chooses a Skill with Tab as well: its name goes into the box and nothing is sent", async () => {
    const api = await mount();
    type("/eth");

    key("Tab");

    expect(box().value).toBe("/ethernet-link ");
    expect(api.sentDevices).toHaveLength(0);
  });

  it("leaves out a Skill with the name of a local command and one that did not load", async () => {
    await mount();
    type("/");
    expect(options().join(" ")).not.toContain("broken-one");
    expect(options().filter((o) => o.startsWith("/help"))).toHaveLength(1);
    expect(options().find((o) => o.startsWith("/help"))).not.toContain("Same name");
  });

  it("opens for a word that only a Skill matches", async () => {
    await mount();
    type("/ether");
    expect(options()).toHaveLength(1);
    expect(options()[0]).toContain("/ethernet-link");
  });

  it("Enter on a Skill puts its name in the box and sends nothing", async () => {
    const api = await mount();
    type("/eth");
    key("Enter");
    expect(box().value).toBe("/ethernet-link ");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(api.calls).toEqual([]);
  });

  it("a click on a Skill puts its name in the box too", async () => {
    const api = await mount();
    type("/therm");
    fireEvent.click(screen.getAllByRole("option")[0] as HTMLElement);
    expect(box().value).toBe("/thermal-check ");
    expect(api.calls).toEqual([]);
  });
});

describe("a message sent with a Skill", () => {
  it("carries the Skill name and the words after it", async () => {
    const api = await mount();
    type("/ethernet-link ping loses 100%");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["send:ping loses 100%"]));
    expect(api.sentSkills).toEqual(["ethernet-link"]);
  });

  it("can be the Skill alone", async () => {
    const api = await mount();
    type("/thermal-check");
    key("Enter");
    // The highlighted menu entry takes the Enter first, as for a command name.
    expect(api.calls).toEqual([]);
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["send:"]));
    expect(api.sentSkills).toEqual(["thermal-check"]);
  });

  it("a name that is also a local command runs the command", async () => {
    const api = await mount();
    type("/help");
    key("Enter");
    await waitFor(() => expect(screen.getByText(/\/resume:/)).toBeTruthy());
    expect(api.sentSkills).toEqual([]);
  });

  it("a Skill name that does not exist is not sent", async () => {
    const api = await mount();
    type("/no-such-skill");
    key("Enter");
    expect(api.sentSkills).toEqual([]);
    expect(api.calls).toEqual([]);
  });

  it("an ordinary message carries no Skill", async () => {
    const api = await mount();
    type("why is it slow");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["send:why is it slow"]));
    expect(api.sentSkills).toEqual([null]);
  });
});
