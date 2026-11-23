import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { ReferenceCard } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const card = (n: number): ReferenceCard => ({
  id: `k${n}`,
  deviceName: "Thor",
  connection: "serial:COM5",
  fromLine: 10 * n,
  count: 2,
  fromTime: "2026-11-23T10:00:01.000+08:00",
  toTime: "2026-11-23T10:00:02.000+08:00",
  bytes: 20,
  lines: [`first ${n}`, "second"],
  firstRow: `first ${n}`,
});

/** Owns the cards and the focus request like the app does. */
function Host({ api, onJump, start }: { api: ReturnType<typeof createFakeAi>; onJump: (c: ReferenceCard) => boolean; start: ReferenceCard[] }) {
  const [refs, setRefs] = useState<ReferenceCard[]>(start);
  const [focus, setFocus] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setFocus(true)}>
        ask
      </button>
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
        onJumpReference={onJump}
        focusInput={focus}
        onFocusDone={() => setFocus(false)}
      />
    </>
  );
}

async function mount(start: ReferenceCard[] = [card(1)], onJump: (c: ReferenceCard) => boolean = () => true) {
  const api = createFakeAi(blankSnapshot());
  render(<Host api={api} onJump={onJump} start={start} />);
  await screen.findByRole("textbox");
  return { api };
}

const type = (text: string) => fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
const send = () => fireEvent.click(screen.getByRole("button", { name: "Send" }));

describe("reference cards in the chat box (T60)", () => {
  it("draws the cards above the box and leaves the draft alone", async () => {
    await mount();
    type("my draft");

    expect(screen.getByRole("list", { name: "Quoted terminal text" })).toBeTruthy();
    const box = screen.getByRole("textbox");
    expect((box as HTMLTextAreaElement).value).toBe("my draft");
  });

  it("puts the cursor in the box when asked, once, without touching the draft", async () => {
    await mount();
    type("keep me");
    fireEvent.click(screen.getByRole("button", { name: "ask" }));

    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("textbox")));
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("keep me");
    // `onFocusDone` ran: the request is spent.
    (document.activeElement as HTMLElement).blur();
    await act(async () => undefined);
    expect(document.activeElement).not.toBe(screen.getByRole("textbox"));
  });

  it("sends the numbers of the cards with the text, then empties the cards", async () => {
    const { api } = await mount([card(1), card(2)]);
    type("why");
    send();

    await waitFor(() => expect(api.sentRefs).toEqual([[
      { connection: "serial:COM5", fromLine: 10, count: 2 },
      { connection: "serial:COM5", fromLine: 20, count: 2 },
    ]]));
    await waitFor(() => expect(screen.queryByRole("list", { name: "Quoted terminal text" })).toBeNull());
  });

  it("keeps the cards and the draft when the send is refused", async () => {
    const { api } = await mount();
    api.failNext("busy");
    type("why");
    send();

    await waitFor(() => expect(api.calls).toEqual(["send:why"]));
    expect(screen.getByRole("list", { name: "Quoted terminal text" })).toBeTruthy();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("why");
  });

  it("removes one card", async () => {
    await mount([card(1), card(2)]);
    fireEvent.click(screen.getAllByRole("button", { name: "Remove reference" })[0] as HTMLElement);

    expect(screen.getAllByRole("listitem")).toHaveLength(1);
    expect(screen.getByRole("listitem").textContent).toContain("Lines 2");
  });

  it("hands the card to the jump handler, and says so when there is no terminal", async () => {
    const onJump = vi.fn(() => false);
    await mount([card(1)], onJump);
    fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));

    expect(onJump).toHaveBeenCalledWith(card(1));
    expect((await screen.findByRole("status")).textContent).toContain("closed");
  });

  it("empties the cards when the conversation is replaced", async () => {
    const { api } = await mount([card(1)]);
    await waitFor(() => expect(api.attaches).toBe(1));

    act(() => api.emit({ type: "conversation_changed", id: "c2" } as never));

    await waitFor(() => expect(screen.queryByRole("list", { name: "Quoted terminal text" })).toBeNull());
  });
});
