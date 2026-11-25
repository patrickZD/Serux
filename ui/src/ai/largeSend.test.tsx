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
const sendButton = () => screen.getByRole("button", { name: "Send" });

// Maintainer 2026-11-25: the Preview button is gone. What goes out is still
// redacted (RL-08) and is in the conversation record; the size check below uses
// the same backend sizing.
describe("the composer without a preview", () => {
  it("has no Preview button and no preview panel", async () => {
    await mount([card(10)]);
    type("hello");

    expect(screen.queryByRole("button", { name: "Preview" })).toBeNull();
    expect(screen.queryByRole("region", { name: "What will be sent" })).toBeNull();
    expect(sendButton()).toBeTruthy();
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
      "Redaction failed, so this message was not sent.",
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
    fireEvent.click(sendButton());
    await screen.findByRole("alertdialog");

    expect(fetchSpy).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
