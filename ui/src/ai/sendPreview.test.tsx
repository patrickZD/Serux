import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { PreviewFailure } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { CONTEXT_CONFIRM_BYTES } from "./mention";
import type { ReferenceCard } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const card = (bytes: number): ReferenceCard => ({
  id: "k1",
  deviceId: "thor",
  deviceName: "Thor",
  connection: "ssh:lab",
  fromLine: 10,
  count: 2,
  fromTime: "2026-11-23T10:00:01.000+08:00",
  toTime: "2026-11-23T10:00:02.000+08:00",
  bytes,
  lines: ["first", "second"],
  firstRow: "first",
});

function Host({ api, start }: { api: FakeAi; start: ReferenceCard[] }) {
  const [refs, setRefs] = useState<ReferenceCard[]>(start);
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
    />
  );
}

async function mount(start: ReferenceCard[] = []) {
  const api = createFakeAi(blankSnapshot());
  render(<Host api={api} start={start} />);
  await screen.findByRole("textbox");
  return api;
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(box(), { target: { value: text, selectionStart: text.length } });
const previewButton = () => screen.getByRole("button", { name: "Preview" });
const sendButton = () => screen.getByRole("button", { name: "Send" });
const region = () => screen.getByRole("region", { name: "What will be sent" });

describe("the preview of what will be sent (F-CTX-04)", () => {
  it("has nothing to preview in an empty box without cards", async () => {
    await mount();

    expect((previewButton() as HTMLButtonElement).disabled).toBe(true);
  });

  it("asks the backend with the draft and the cards and shows its answer with the size", async () => {
    const api = await mount([card(100)]);
    api.setPreview({ text: "why <REDACTED:KEY>\n\n12: row", bytes: 26 });
    type("why");

    fireEvent.click(previewButton());

    await waitFor(() => expect(region().textContent).toContain("26 bytes"));
    expect(api.previewCalls).toEqual([
      { text: "why", refs: [{ device: "thor", connection: "ssh:lab", fromLine: 10, count: 2 }] },
    ]);
    expect(region().querySelector("pre")?.textContent).toBe("why <REDACTED:KEY>\n\n12: row");
    expect(api.calls).toEqual([]);
  });

  it("shows the text as text: markup in it does not become elements (RL-15)", async () => {
    const api = await mount();
    api.setPreview({ text: '<img src=x onerror="alert(1)"><b>bold</b>', bytes: 41 });
    type("x");

    fireEvent.click(previewButton());

    await waitFor(() => expect(region().querySelector("pre")).not.toBeNull());
    const pre = region().querySelector("pre") as HTMLElement;
    expect(pre.children).toHaveLength(0);
    expect(pre.textContent).toBe('<img src=x onerror="alert(1)"><b>bold</b>');
  });

  it("shows head and tail of a long text and says it is cut, with the size of the whole", async () => {
    const api = await mount();
    api.setPreview({ text: `HEAD${"m".repeat(30000)}TAIL`, bytes: 30008 });
    type("x");

    fireEvent.click(previewButton());

    await waitFor(() => expect(region().textContent).toContain("30008 bytes"));
    const shown = region().querySelector("pre")?.textContent ?? "";
    expect(shown.startsWith("HEAD")).toBe(true);
    expect(shown.endsWith("TAIL")).toBe(true);
    expect(shown.length).toBeLessThan(10000);
    expect(region().textContent).toContain("Showing the first and last part.");
  });

  it("says redaction failed and shows no text when the backend cannot redact", async () => {
    const api = await mount();
    api.setPreview(new PreviewFailure("redaction"));
    type("my key is sk-live-123456");

    fireEvent.click(previewButton());

    const alert = await within(region()).findByRole("alert");
    expect(alert.textContent).toBe("Redaction failed, so nothing can be shown. This message would not be sent.");
    expect(region().textContent).not.toContain("sk-live-123456");
    expect(region().querySelector("pre")).toBeNull();
  });

  it("says a quoted record cannot be read when the backend cannot find it", async () => {
    const api = await mount([card(10)]);
    api.setPreview(new PreviewFailure("unavailable"));
    type("x");

    fireEvent.click(previewButton());

    expect((await within(region()).findByRole("alert")).textContent).toBe(
      "The quoted terminal text could not be read, so there is nothing to show.",
    );
  });

  it("closes and leaves the draft and the cards alone", async () => {
    const api = await mount([card(10)]);
    type("keep me");
    fireEvent.click(previewButton());
    await waitFor(() => expect(region().querySelector("pre")).not.toBeNull());

    fireEvent.click(screen.getByRole("button", { name: "Close preview" }));

    expect(screen.queryByRole("region", { name: "What will be sent" })).toBeNull();
    expect(box().value).toBe("keep me");
    expect(screen.getByRole("list", { name: "Quoted terminal text" })).toBeTruthy();
    expect(api.calls).toEqual([]);
  });
});

describe("a large message needs a second yes", () => {
  it("sends a small message at once, without the question", async () => {
    const api = await mount([card(100)]);
    type("hello");

    fireEvent.click(sendButton());

    await waitFor(() => expect(api.sentConfirm).toEqual([false]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.previewCalls).toEqual([]);
  });

  it("asks before sending more than the limit, with the size, and sends nothing yet", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 40000 });
    type("hello");

    fireEvent.click(sendButton());

    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.textContent).toContain("40000");
    expect(dialog.textContent).toContain(String(CONTEXT_CONFIRM_BYTES));
    expect(api.sentConfirm).toEqual([]);
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
  });

  it("Cancel sends nothing and keeps the draft and the cards", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 40000 });
    type("hello");
    fireEvent.click(sendButton());
    const dialog = await screen.findByRole("alertdialog");

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sentConfirm).toEqual([]);
    expect(api.calls).toEqual([]);
    expect(box().value).toBe("hello");
    expect(screen.getByRole("list", { name: "Quoted terminal text" })).toBeTruthy();
  });

  it("Escape is Cancel", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 40000 });
    type("hello");
    fireEvent.click(sendButton());
    const dialog = await screen.findByRole("alertdialog");

    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sentConfirm).toEqual([]);
  });

  it("Send anyway sends with confirmLarge and then clears the box and the cards", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 40000 });
    type("hello");
    fireEvent.click(sendButton());
    const dialog = await screen.findByRole("alertdialog");

    fireEvent.click(within(dialog).getByRole("button", { name: "Send anyway" }));

    await waitFor(() => expect(api.sentConfirm).toEqual([true]));
    await waitFor(() => expect(box().value).toBe(""));
    expect(screen.queryByRole("list", { name: "Quoted terminal text" })).toBeNull();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("does not ask when redaction brings the message under the limit", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 100 });
    type("hello");

    fireEvent.click(sendButton());

    await waitFor(() => expect(api.sentConfirm).toEqual([false]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("sends nothing and says why when the size cannot be worked out because redaction failed", async () => {
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview(new PreviewFailure("redaction"));
    type("hello");

    fireEvent.click(sendButton());

    expect((await screen.findByRole("alert")).textContent).toBe(
      "Redaction failed, so nothing can be shown. This message would not be sent.",
    );
    expect(api.sentConfirm).toEqual([]);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(box().value).toBe("hello");
  });

  it("makes no network request of its own", async () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal("fetch", fetchSpy);
    const api = await mount([card(CONTEXT_CONFIRM_BYTES + 1)]);
    api.setPreview({ text: "x", bytes: 40000 });
    type("hello");
    fireEvent.click(previewButton());
    await waitFor(() => expect(region().querySelector("pre")).not.toBeNull());
    fireEvent.click(sendButton());
    await screen.findByRole("alertdialog");

    expect(fetchSpy).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
