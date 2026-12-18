import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { SkillOpError } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory } from "./fakeHistory";
import { resetDraftMemos, splitFrontmatter } from "./skillDraft";
import type { SkillView } from "./skills";

// T195, DESIGN.md 4.9.7, ADR-0074: Skill draft entry, drawer, validation, save and export.

const DRAFT =
  "---\nname: uart-boot\ndescription: UART boot triage.\n---\n# UART boot triage\n\nRun `help`.";

const SKILLS: SkillView[] = [
  { name: "ethernet-link", source: "personal", version: "1.2", description: "Ethernet link check", problem: null },
  { name: "thermal-check", source: "builtin", version: null, description: "Temperature check", problem: null },
  { name: "broken-one", source: "personal", version: null, description: null, problem: "frontmatter_invalid" },
];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  resetDraftMemos();
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount(ready = true): Promise<FakeAi> {
  const api = createFakeAi(blankSnapshot());
  api.setSkills(SKILLS);
  api.setDraftReady(ready);
  api.setDraft({ text: DRAFT, name: "uart-boot", version: null, turns: 2 });
  render(
    <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
      collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  await act(async () => {});
  return api;
}

const box = () => screen.getByRole("textbox", { name: "Ask a question" }) as HTMLTextAreaElement;
const key = (k: string) => fireEvent.keyDown(box(), { key: k });
const list = () => screen.getByRole("listbox", { name: "Skills" });
const rows = () => within(list()).getAllByRole("option");

async function openList() {
  fireEvent.change(box(), { target: { value: "/skills", selectionStart: 7 } });
  key("Enter");
  await act(async () => {});
}

const drawer = () => screen.getByRole("region", { name: "Save as Skill" });
const editor = () => within(drawer()).getByRole("textbox", { name: "SKILL.md content" }) as HTMLTextAreaElement;
const button = (name: string, root: HTMLElement = document.body) =>
  within(root).getByRole("button", { name }) as HTMLButtonElement;

async function openDrawer(api: FakeAi) {
  await openList();
  key("Enter");
  await act(async () => {});
  await waitFor(() => expect(editor().value).toBe(DRAFT));
  return api;
}

async function waitForCheck(text: string) {
  await waitFor(() => expect(screen.getAllByText(text).length > 0).toBe(true), { timeout: 2000 });
}

describe("/skills draft entry", () => {
  it("is greyed with the reason when the conversation has no finished answer", async () => {
    const api = await mount(false);
    await openList();
    const gen = rows()[0] as HTMLElement;
    expect(gen.textContent).toContain("Draft a Skill from this conversation");
    expect(gen.getAttribute("aria-disabled")).toBe("true");
    expect(gen.className).toContain("srx-ai__skillrow--off");
    expect(within(list()).getByText("This conversation has no finished answer yet")).toBeTruthy();

    key("Enter");
    fireEvent.click(gen);
    await act(async () => {});

    expect(api.draftGenerates).toEqual([]);
    expect(screen.queryByRole("region", { name: "Save as Skill" })).toBeNull();
  });

  it("opens the drawer and generates a draft when Enter is pressed on it", async () => {
    const api = await mount(true);
    await openList();
    expect(rows()[0]?.getAttribute("aria-disabled")).toBe("false");

    key("Enter");
    await act(async () => {});

    await waitFor(() => expect(editor().value).toBe(DRAFT));
    expect(api.draftGenerates).toEqual([null]);
    expect(screen.queryByRole("listbox", { name: "Skills" })).toBeNull();
  });

  it("a click on the entry opens the drawer too", async () => {
    const api = await mount(true);
    await openList();
    fireEvent.click(rows()[0] as HTMLElement);
    await act(async () => {});
    await waitFor(() => expect(editor().value).toBe(DRAFT));
    expect(api.draftGenerates).toEqual([null]);
  });
});

describe("the draft drawer", () => {
  it("shows the model text as plain text in a textarea and never as markup (RL-15)", async () => {
    const api = await mount(true);
    const html = "---\nname: uart-boot\ndescription: <b>bold</b>\n---\n# <img src=x onerror=alert(1)>";
    api.setDraft({ text: html, name: "uart-boot", version: null, turns: 1 });
    await openDriver(api);
    expect(editor().tagName).toBe("TEXTAREA");
    expect(editor().value).toBe(html);
    expect(document.querySelector(".srx-ai__drawer img")).toBeNull();
    expect(document.querySelector(".srx-ai__drawer b")).toBeNull();
  });

  it("disabled Save lists the failed checks and turns it on when the text passes", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: ["credential"], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);

    await waitForCheck("The text contains a known credential");
    expect(button("Save", drawer()).disabled).toBe(true);

    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    fireEvent.change(editor(), { target: { value: `${DRAFT}\n` } });
    await waitFor(() => expect(button("Save", drawer()).disabled).toBe(false), { timeout: 2000 });
    expect(screen.queryByText("The text contains a known credential")).toBeNull();
  });

  it("Save writes the editor bytes, shows the saved name and makes Export available", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    api.setSkillSave({ name: "uart-boot", version: null, replaced: "none" });
    await openDrawer(api);
    await waitFor(() => expect(button("Save", drawer()).disabled).toBe(false), { timeout: 2000 });
    expect(button("Export", drawer()).disabled).toBe(true);

    fireEvent.click(button("Save", drawer()));

    await waitFor(() =>
      expect(api.draftSaves).toEqual([{ key: null, text: DRAFT, replace: false }]),
    );
    expect(within(drawer()).getByText("Saved as a personal Skill: uart-boot")).toBeTruthy();
    expect(button("Export", drawer()).disabled).toBe(false);
    // Editing after a save disables Export until the text is saved again (D21).
    fireEvent.change(editor(), { target: { value: `${DRAFT}\nmore` } });
    expect(button("Export", drawer()).disabled).toBe(true);
    // The drawer stays open (D19).
    expect(drawer()).toBeTruthy();
  });

  it("asks before overwriting a personal Skill and saves again with replace", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "personal" });
    api.setSkillSave((_text, replace) =>
      replace
        ? { name: "uart-boot", version: null, replaced: "personal" }
        : new SkillOpError("needs_confirm", "personal"),
    );
    await openDrawer(api);
    await waitFor(() => expect(button("Save", drawer()).disabled).toBe(false), { timeout: 2000 });

    fireEvent.click(button("Save", drawer()));
    await waitFor(() => expect(within(drawer()).getByText("This overwrites the existing Skill uart-boot.")).toBeTruthy());
    expect(api.draftSaves).toEqual([{ key: null, text: DRAFT, replace: false }]);

    fireEvent.click(button("Overwrite", drawer()));
    await waitFor(() => expect(api.draftSaves).toHaveLength(2));
    expect(api.draftSaves[1]).toEqual({ key: null, text: DRAFT, replace: true });
    expect(within(drawer()).getByText("Saved as a personal Skill: uart-boot")).toBeTruthy();
  });

  it("asks before hiding a built-in Skill of the same name", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "builtin" });
    api.setSkillSave(new SkillOpError("needs_confirm", "builtin"));
    await openDrawer(api);
    await waitFor(() => expect(button("Save", drawer()).disabled).toBe(false), { timeout: 2000 });

    fireEvent.click(button("Save", drawer()));

    await waitFor(() => expect(within(drawer()).getByText("This hides the built-in Skill with the same name.")).toBeTruthy());
  });

  it("asks before regenerating over unsaved edits and keeps the previous draft on Cancel", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);
    fireEvent.change(editor(), { target: { value: `${DRAFT}\nedited` } });

    fireEvent.click(button("Regenerate", drawer()));
    expect(
      within(drawer()).getByText("The editor has unsaved changes. Regenerating replaces them."),
    ).toBeTruthy();
    expect(api.draftGenerates).toHaveLength(1);

    fireEvent.click(button("Cancel", drawer()));
    expect(editor().value).toBe(`${DRAFT}\nedited`);

    const next = "---\nname: uart-boot\ndescription: Second draft.\n---\n# Second";
    api.setDraft({ text: next, name: "uart-boot", version: null, turns: 2 });
    fireEvent.click(button("Regenerate", drawer()));
    fireEvent.click(button("Continue", drawer()));
    await waitFor(() => expect(editor().value).toBe(next));
    expect(api.draftGenerates).toHaveLength(2);
  });

  it("shows Generating and Stop; Stop cancels and keeps the previous draft without an error", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);
    api.setDraft("hang");

    fireEvent.click(button("Regenerate", drawer()));

    expect(await within(drawer()).findByText("Generating")).toBeTruthy();
    const stop = button("Stop", drawer());
    expect(editor().readOnly).toBe(true);
    fireEvent.click(stop);
    await waitFor(() => expect(api.draftStops).toEqual(["c1"]));
    await waitFor(() => expect(screen.queryByText("Generating")).toBeNull());
    expect(editor().value).toBe(DRAFT);
    expect(editor().readOnly).toBe(false);
    expect(within(drawer()).queryByRole("alert")).toBeNull();
  });

  it("shows the preview through the safe Markdown view and keeps frontmatter as plain lines (RL-15)", async () => {
    const api = await mount(true);
    const html =
      "---\nname: uart-boot\ndescription: <b>bold</b>\n---\n# <img src=x onerror=alert(1)>\n\n- item one\n\n```sh\nhelp\n```";
    api.setDraft({ text: html, name: "uart-boot", version: null, turns: 1 });
    await openDriver(api);

    fireEvent.click(button("Preview", drawer()));

    const preview = within(drawer()).getByRole("region", { name: "Preview" });
    expect(preview.querySelector("img")).toBeNull();
    expect(preview.querySelector("b")).toBeNull();
    expect(preview.querySelector(".srx-ai__drawerfm")?.textContent).toContain("description: <b>bold</b>");
    expect(preview.querySelector(".srx-md__h1")?.textContent).toContain("<img src=x onerror=alert(1)>");
    expect(preview.querySelector(".srx-md__codeblock")).toBeTruthy();
    expect(within(preview).getByText("item one")).toBeTruthy();

    fireEvent.click(button("Edit", drawer()));
    expect(editor().value).toBe(html);
  });

  it("shows a loader and skeleton while generating and clears them on Stop", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);
    api.setDraft("hang");

    fireEvent.click(button("Regenerate", drawer()));

    expect(await within(drawer()).findByText("Generating")).toBeTruthy();
    expect(drawer().querySelector(".srx-ai__skel")).toBeTruthy();
    expect(drawer().querySelector(".srx-ai__blob")).toBeTruthy();
    fireEvent.click(button("Stop", drawer()));
    await waitFor(() => expect(drawer().querySelector(".srx-ai__skel")).toBeNull());
  });

  it("shows a generation failure and keeps the previous draft", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);
    api.setDraft(new SkillOpError("rate_limited"));

    fireEvent.click(button("Regenerate", drawer()));

    await waitFor(() =>
      expect(within(drawer()).getByText("The model endpoint is rate limited, try again later")).toBeTruthy(),
    );
    expect(editor().value).toBe(DRAFT);
  });

  it("keeps the draft per conversation across close and reopen without a new request", async () => {
    const api = await mount(true);
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    await openDrawer(api);
    fireEvent.change(editor(), { target: { value: `${DRAFT}\nkept` } });

    fireEvent.click(button("Close", drawer()));
    expect(screen.queryByRole("region", { name: "Save as Skill" })).toBeNull();

    await openList();
    key("Enter");
    await act(async () => {});
    expect(editor().value).toBe(`${DRAFT}\nkept`);
    expect(api.draftGenerates).toHaveLength(1);
  });

  it("closes on Esc without stopping the conversation", async () => {
    const api = await mount(true);
    await openDrawer(api);
    fireEvent.keyDown(editor(), { key: "Escape" });
    expect(screen.queryByRole("region", { name: "Save as Skill" })).toBeNull();
    expect(api.calls).toEqual([]);
  });
});

describe("export from the drawer", () => {
  async function saved(api: FakeAi) {
    api.setDraftCheck({ problems: [], name: "uart-boot", version: null, existing: "none" });
    api.setSkillSave({ name: "uart-boot", version: null, replaced: "none" });
    await openDrawer(api);
    await waitFor(() => expect(button("Save", drawer()).disabled).toBe(false), { timeout: 2000 });
    fireEvent.click(button("Save", drawer()));
    await waitFor(() => expect(button("Export", drawer()).disabled).toBe(false));
  }

  it("lists the four targets and copies to the chosen platform", async () => {
    const api = await mount(true);
    await saved(api);

    fireEvent.click(button("Export", drawer()));
    expect(within(drawer()).getByRole("button", { name: "Claude Code" })).toBeTruthy();
    expect(within(drawer()).getByRole("button", { name: "Codex" })).toBeTruthy();
    expect(within(drawer()).getByRole("button", { name: "Cursor" })).toBeTruthy();
    expect(within(drawer()).getByRole("button", { name: "Choose folder" })).toBeTruthy();

    fireEvent.click(button("Codex", drawer()));

    await waitFor(() => expect(api.skillExports).toHaveLength(1));
    expect(api.skillExports[0]).toEqual({
      key: null,
      name: "uart-boot",
      target: "codex",
      folderToken: null,
      replace: false,
    });
    await waitFor(() => expect(within(drawer()).getByText("Exported to Codex (1 files)")).toBeTruthy());
  });

  it("asks before replacing an existing file in the target and then exports with replace", async () => {
    const api = await mount(true);
    api.setSkillExport((name, target, replace) =>
      replace
        ? { name, target, files: 1, bytes: 10, replaced: true }
        : new SkillOpError("needs_confirm", "target"),
    );
    await saved(api);

    fireEvent.click(button("Export", drawer()));
    fireEvent.click(button("Claude Code", drawer()));

    await waitFor(() =>
      expect(
        within(drawer()).getByText("uart-boot/SKILL.md already exists there. Continuing overwrites that file."),
      ).toBeTruthy(),
    );
    expect(api.skillExports).toHaveLength(1);

    fireEvent.click(button("Overwrite", drawer()));
    await waitFor(() => expect(api.skillExports).toHaveLength(2));
    expect(api.skillExports[1]?.replace).toBe(true);
    expect(api.skillExports[1]?.target).toBe("claude-code");
    await waitFor(() => expect(within(drawer()).getByText("Exported to Claude Code (1 files)")).toBeTruthy());
  });

  it("uses the one-time folder token from the folder dialog, and does nothing when cancelled", async () => {
    const api = await mount(true);
    await saved(api);

    api.setPickFolder(null);
    fireEvent.click(button("Export", drawer()));
    fireEvent.click(button("Choose folder", drawer()));
    await waitFor(() => expect(api.pickFolders).toBe(1));
    expect(api.skillExports).toHaveLength(0);

    api.setPickFolder("f1");
    fireEvent.click(button("Export", drawer()));
    fireEvent.click(button("Choose folder", drawer()));
    await waitFor(() => expect(api.skillExports).toHaveLength(1));
    expect(api.skillExports[0]).toEqual({
      key: null,
      name: "uart-boot",
      target: "folder",
      folderToken: "f1",
      replace: false,
    });
  });

  it("shows an export failure", async () => {
    const api = await mount(true);
    api.setSkillExport(new SkillOpError("write_failed"));
    await saved(api);

    fireEvent.click(button("Export", drawer()));
    fireEvent.click(button("Cursor", drawer()));

    await waitFor(() => expect(within(drawer()).getByText("The file could not be written")).toBeTruthy());
  });
});

describe("export from the /skills list", () => {
  it("gives personal rows an Export action and the built-in and broken rows none", async () => {
    await mount(true);
    await openList();
    const [, eth, therm, broken] = rows();
    expect(within(eth as HTMLElement).getByRole("button", { name: "Export" })).toBeTruthy();
    expect(within(therm as HTMLElement).queryByRole("button", { name: "Export" })).toBeNull();
    expect(within(broken as HTMLElement).queryByRole("button", { name: "Export" })).toBeNull();
  });

  it("opens the export sheet and copies the saved Skill to the chosen platform", async () => {
    const api = await mount(true);
    await openList();
    fireEvent.click(within(rows()[1] as HTMLElement).getByRole("button", { name: "Export" }));
    const sheet = screen.getByRole("dialog", { name: "Export Skill ethernet-link" });

    fireEvent.click(within(sheet).getByRole("button", { name: "Cursor" }));

    await waitFor(() => expect(api.skillExports).toHaveLength(1));
    expect(api.skillExports[0]).toEqual({
      key: null,
      name: "ethernet-link",
      target: "cursor",
      folderToken: null,
      replace: false,
    });
    await waitFor(() => expect(within(sheet).getByText("Exported to Cursor (1 files)")).toBeTruthy());
  });

  it("asks before replacing from the sheet too and closes with Close", async () => {
    const api = await mount(true);
    api.setSkillExport(new SkillOpError("needs_confirm", "target"));
    await openList();
    fireEvent.click(within(rows()[1] as HTMLElement).getByRole("button", { name: "Export" }));
    const sheet = screen.getByRole("dialog", { name: "Export Skill ethernet-link" });

    fireEvent.click(within(sheet).getByRole("button", { name: "Codex" }));

    await waitFor(() =>
      expect(
        within(sheet).getByText("ethernet-link/SKILL.md already exists there. Continuing overwrites that file."),
      ).toBeTruthy(),
    );
    fireEvent.click(within(sheet).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog", { name: "Export Skill ethernet-link" })).toBeNull();
  });
});

describe("splitFrontmatter", () => {
  it("splits a closed frontmatter block and keeps the fences out of the body", () => {
    expect(splitFrontmatter("---\nname: a\n---\n# Title\nbody")).toEqual({
      front: "name: a",
      body: "# Title\nbody",
    });
  });

  it("leaves text without frontmatter or with an unclosed fence as the body", () => {
    expect(splitFrontmatter("# Title")).toEqual({ front: null, body: "# Title" });
    expect(splitFrontmatter("---\nname: a\n# Title")).toEqual({
      front: null,
      body: "---\nname: a\n# Title",
    });
  });
});

/** Opens the drawer from a fresh mount and waits for its draft. */
async function openDriver(api: FakeAi) {
  await openList();
  key("Enter");
  await act(async () => {});
  await waitFor(() => expect(editor().value).not.toBe(""));
  return api;
}
