import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { fakeAttachApi, type AttachedFile } from "./attachApi";
import { createConversationStore, type ConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { ReferenceCard } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const file = (name: string, size = 100): AttachedFile => ({
  id: `tok-${name}`,
  kind: "file",
  name,
  size,
  lines: 3,
  head: ["first line", "second line", "third line"],
});

function Host({
  api,
  attach,
  convKey,
  store,
}: {
  api: ReturnType<typeof createFakeAi>;
  attach: ReturnType<typeof fakeAttachApi>;
  convKey?: string | null;
  store?: ConversationStore;
}) {
  const [refs, setRefs] = useState<ReferenceCard[]>([]);
  return (
    <AiPanel
      api={api}
      device="thor"
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => undefined}
      onOpenSettings={() => undefined}
      references={refs}
      onReferencesChange={setRefs}
      attachApi={attach.api}
      convKey={convKey}
      store={store}
    />
  );
}

async function mount() {
  const api = createFakeAi(blankSnapshot());
  const attach = fakeAttachApi();
  const view = render(<Host api={api} attach={attach} />);
  await screen.findByRole("textbox");
  // The drop counts where the panel is: jsdom has no layout, so the panel is given a box.
  const panel = view.container.querySelector(".srx-ai") as HTMLElement;
  panel.getBoundingClientRect = () => ({ left: 100, top: 0, right: 400, bottom: 600, width: 300, height: 600, x: 100, y: 0, toJSON: () => "" });
  await act(async () => undefined);
  return { api, attach, panel };
}

describe("the tab a file belongs to", () => {
  it("picks for the tab shown and tells Rust that tab as the drop target, and again when the tab changes", async () => {
    const api = createFakeAi(blankSnapshot());
    const attach = fakeAttachApi();
    attach.next = { files: [file("boot.log")], refused: [] };
    const store = createConversationStore(api);
    const view = render(<Host api={api} attach={attach} convKey="ssh:lab" store={store} />);
    await screen.findByRole("textbox");

    await waitFor(() => expect(attach.targets).toEqual(["ssh:lab"]));
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await screen.findByText("boot.log · 3 lines");
    expect(attach.pickedFor).toEqual(["ssh:lab"]);

    view.rerender(<Host api={api} attach={attach} convKey="com:n60" store={store} />);
    await waitFor(() => expect(attach.targets).toEqual(["ssh:lab", "com:n60"]));
  });

  it("sends none for the general conversation", async () => {
    const api = createFakeAi(blankSnapshot());
    const attach = fakeAttachApi();
    render(<Host api={api} attach={attach} />);
    await screen.findByRole("textbox");

    await waitFor(() => expect(attach.targets).toEqual([null]));
  });
});

describe("the attach button", () => {
  it("opens the pick and shows a card for each file, with its name and lines, never a path", async () => {
    const { attach } = await mount();
    attach.next = { files: [file("boot.log"), file("dts.txt")], refused: [] };

    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));

    await screen.findByText("boot.log · 3 lines");
    expect(screen.getByText("dts.txt · 3 lines")).toBeTruthy();
    expect(attach.picks).toBe(1);
    expect(document.body.textContent).not.toMatch(/[A-Za-z]:\\|\/home\//);
  });

  it("previews only the first lines", async () => {
    const { attach } = await mount();
    attach.next = { files: [{ ...file("big.log"), head: Array.from({ length: 40 }, (_, i) => `row ${i + 1}`) }], refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await screen.findByText("big.log · 3 lines");

    fireEvent.click(screen.getByRole("button", { name: "Show text" }));
    const shown = screen.getByLabelText("Quoted text").textContent ?? "";
    expect(shown).toContain("row 20");
    expect(shown).not.toContain("row 21");
  });

  it("sends the token of each file and nothing else about it", async () => {
    const { api, attach } = await mount();
    attach.next = { files: [file("boot.log")], refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await screen.findByText("boot.log · 3 lines");

    fireEvent.change(screen.getByRole("textbox"), { target: { value: "why" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(api.sentRefs).toEqual([[{ kind: "file", id: "tok-boot.log" }]]));
  });

  it("removes a file card and does not add the same name and size twice", async () => {
    const { attach } = await mount();
    attach.next = { files: [file("boot.log", 7)], refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await screen.findByText("boot.log · 3 lines");
    attach.next = { files: [{ ...file("boot.log", 7), id: "tok-again" }], refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await waitFor(() => expect(attach.picks).toBe(2));
    expect(screen.getAllByText("boot.log · 3 lines")).toHaveLength(1);

    fireEvent.click(screen.getByRole("button", { name: "Remove reference" }));
    expect(screen.queryByText("boot.log · 3 lines")).toBeNull();
  });

  it("says why a file was refused in one sentence, with no card", async () => {
    const { attach } = await mount();
    attach.next = {
      files: [],
      refused: [
        { name: "pic.png", reason: "image_too_large" },
        { name: "dir", reason: "directory" },
      ],
    };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));

    expect(await screen.findByText("pic.png is over 5 MiB.")).toBeTruthy();
    expect(screen.queryByRole("listitem")).toBeNull();
  });

  it("refuses a fifth file", async () => {
    const { attach } = await mount();
    attach.next = { files: ["a", "b", "c", "d", "e"].map((n) => file(`${n}.log`)), refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));

    expect(await screen.findByText("At most 4 files in one message.")).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(4);
  });
});

describe("dropping files on the panel", () => {
  it("shows the drop state while files are over the panel, and not elsewhere", async () => {
    const { attach } = await mount();

    act(() => attach.drag({ phase: "over", x: 50, y: 50 }));
    expect(screen.queryByText("Drop files to attach")).toBeNull();

    act(() => attach.drag({ phase: "over", x: 200, y: 50 }));
    expect(screen.getByText("Drop files to attach")).toBeTruthy();

    act(() => attach.drag({ phase: "leave", x: 0, y: 0 }));
    expect(screen.queryByText("Drop files to attach")).toBeNull();
  });

  // DESIGN.md 4.17.5 (2026-12-08, after AgentMix): the whole panel is covered, not only the input box.
  it("covers the whole panel with the drop mask while files are over it", async () => {
    const { attach } = await mount();
    const mask = () => document.querySelector(".srx-ai__dropmask");

    act(() => attach.drag({ phase: "over", x: 200, y: 50 }));
    expect(mask()).not.toBeNull();
    // A child of the panel itself, so it spans the header, the messages and the input.
    expect(mask()?.parentElement?.classList.contains("srx-ai")).toBe(true);
    expect(mask()?.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
    expect(within(mask() as HTMLElement).getByRole("status").textContent).toBe("Drop files to attach");
    expect(document.querySelector("[data-dropping]")).toBeNull();

    act(() => attach.drag({ phase: "leave", x: 0, y: 0 }));
    expect(mask()).toBeNull();
  });

  it("adds a card for a drop over the panel and ignores a drop elsewhere", async () => {
    const { attach } = await mount();

    act(() => attach.drop({ files: [file("outside.log")], refused: [], x: 20, y: 20 }));
    expect(screen.queryByText("outside.log · 3 lines")).toBeNull();

    act(() => attach.drop({ files: [file("inside.log")], refused: [], x: 250, y: 100 }));
    expect(await screen.findByText("inside.log · 3 lines")).toBeTruthy();
    expect(screen.queryByText("Drop files to attach")).toBeNull();
  });

  it("scales the pointer by the display scale", async () => {
    const { attach } = await mount();
    Object.defineProperty(window, "devicePixelRatio", { value: 2, configurable: true });
    try {
      // 300 physical pixels are 150 in the page: left of the panel at 100? no, inside it.
      act(() => attach.drop({ files: [file("hidpi.log")], refused: [], x: 300, y: 100 }));
      expect(await screen.findByText("hidpi.log · 3 lines")).toBeTruthy();
    } finally {
      Object.defineProperty(window, "devicePixelRatio", { value: 1, configurable: true });
    }
  });

  it("a card of a dropped file lists in the same area as the others", async () => {
    const { attach } = await mount();
    act(() => attach.drop({ files: [file("inside.log")], refused: [], x: 250, y: 100 }));
    const list = await screen.findByRole("list", { name: "Quoted terminal text" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  });
});
