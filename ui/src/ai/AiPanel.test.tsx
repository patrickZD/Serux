import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string, interrupted = false): Item => ({
  kind: "assistant",
  itemId,
  text,
  interrupted,
});

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount(
  over: { open?: boolean; snapshot?: ReturnType<typeof blankSnapshot>; collapsed?: boolean } = {},
) {
  const stops: Array<(() => boolean) | null> = [];
  const api = createFakeAi(over.snapshot);
  const onOpenSettings = vi.fn();
  const onToggle = vi.fn();
  const view = render(
    <AiPanel
      api={api}
      device="thor"
      deviceName={(id) => (id === "thor" ? "Thor A" : null)}
      connectionOpen={over.open ?? true}
      endpointsVersion={0}
      collapsed={over.collapsed ?? false}
      onToggle={onToggle}
      onOpenSettings={onOpenSettings}
      registerStop={(stop) => stops.push(stop)}
    />,
  );
  if (over.collapsed !== true) {
    await screen.findByRole("textbox");
  }
  return { api, onOpenSettings, onToggle, view, stops };
}

const type = (text: string) => fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });

/**
 * Text in the message list only. The header tag repeats the first message as a
 * title, so a plain `getByText` would find it twice.
 */
const inList = (text: string | RegExp) =>
  within(screen.getByRole("region", { name: "Conversation" })).getByText(text);

async function begin(api: FakeAi) {
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
  });
}

describe("AiPanel: empty state (F-AI-01)", () => {
  it("says no endpoint is set up and opens the settings", async () => {
    const api = createFakeAi();
    api.setEndpoint(null);
    const onOpenSettings = vi.fn();
    render(
      <AiPanel api={api} device="thor" connectionOpen endpointsVersion={0} collapsed={false}
        onToggle={() => {}} onOpenSettings={onOpenSettings} />,
    );

    expect(await screen.findByText(/No model endpoint is set up/)).toBeTruthy();
    expect(screen.queryByRole("textbox")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open settings" }));
    expect(onOpenSettings).toHaveBeenCalledTimes(1);
  });

  it("points to a model service when there is no endpoint, and not once there is one", async () => {
    const none = createFakeAi();
    none.setEndpoint(null);
    const first = render(
      <AiPanel api={none} device="thor" connectionOpen endpointsVersion={0} collapsed={false}
        onToggle={() => {}} onOpenSettings={() => {}} />,
    );
    expect(await screen.findByRole("link", { name: /AICodeWith/ })).toBeTruthy();
    first.unmount();

    const { api } = await mount();
    void api;
    expect(screen.queryByRole("link", { name: /AICodeWith/ })).toBeNull();
  });
});

describe("AiPanel: conversation", () => {
  it("has the title, the read-only mark and the icon buttons in the header, and no endpoint name (figure 5)", async () => {
    await mount();
    const head = document.querySelector(".srx-ai__head") as HTMLElement;

    expect(within(head).getByText("AI")).toBeTruthy();
    expect(within(head).getByText("Read-only")).toBeTruthy();
    // The model picker above the box names the model; the header does not repeat it.
    expect(within(head).queryByText("Lab vLLM")).toBeNull();
    expect(head.querySelector(".srx-ai__endpoint")).toBeNull();
    const buttons = [...(head.querySelector(".srx-ai__acts")?.children ?? [])].map((b) => b.getAttribute("aria-label"));
    expect(buttons).toEqual(["Conversation history", "New chat", "Fold AI sidebar"]);
  });

  it("shows messages as text, never as markup (RL-15)", async () => {
    const { view } = await mount({
      snapshot: blankSnapshot({
        items: [user(1, "<img src=x onerror=alert(1)>"), assistant(2, "**not bold** <b>tag</b>")],
      }),
    });

    expect(inList("<img src=x onerror=alert(1)>")).toBeTruthy();
    // Assistant text goes through the safe Markdown view: emphasis is drawn, tags stay text.
    expect(screen.getByText("not bold")).toBeTruthy();
    expect(screen.getByText(/<b>tag<\/b>/)).toBeTruthy();
    expect(view.container.querySelector("img, b")).toBeNull();
  });

  it("sends on Enter, keeps Shift+Enter for a new line, and clears the box once taken", async () => {
    const { api } = await mount();
    const box = screen.getByRole("textbox");
    type("show version");

    fireEvent.keyDown(box, { key: "Enter", shiftKey: true });
    expect(api.calls).toEqual([]);
    fireEvent.keyDown(box, { key: "Enter" });

    await waitFor(() => expect(api.calls).toEqual(["send:show version"]));
    await waitFor(() => expect((box as HTMLTextAreaElement).value).toBe(""));
  });

  it("does not send while an input method is composing", async () => {
    const { api } = await mount();
    type("ni hao");

    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter", isComposing: true });

    expect(api.calls).toEqual([]);
  });

  it("keeps the text and says why when the backend refuses", async () => {
    const { api } = await mount();
    api.failNext("busy");
    type("again");

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(await screen.findByText("The previous turn is still running.")).toBeTruthy();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("again");
  });

  it("keeps the box open while a turn runs and shows Stop and Send, which queues (DESIGN.md 4.9.17 (d))", async () => {
    const { api } = await mount();
    await begin(api);

    expect((screen.getByRole("textbox") as HTMLTextAreaElement).disabled).toBe(false);
    expect(screen.getByRole("button", { name: "Send" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await waitFor(() => expect(api.calls).toEqual(["stop"]));
  });

  it("lets the input box be made taller from a splitter on its top edge (DESIGN.md 3.6)", async () => {
    await mount();

    const sep = screen.getByRole("separator", { name: "Resize input box" });
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    expect(sep.getAttribute("aria-orientation")).toBe("horizontal");
    expect(box.style.height).toBe("88px");

    fireEvent.keyDown(sep, { key: "ArrowUp" });

    expect(box.style.height).toBe("104px");
    expect(localStorage.getItem("serux.layout.composerHeight")).toBe("104");
  });

  it("marks the panel and its input box as places for the keys (RL-27)", async () => {
    await mount();

    const panel = screen.getByRole("complementary");
    expect(panel.getAttribute("data-focus-scope")).toBe("ai");
    expect(screen.getByRole("textbox").closest('[data-focus-scope="composer"]')).not.toBeNull();
    expect(screen.getByRole("textbox").closest('[data-focus-scope]')?.getAttribute("data-focus-scope")).toBe("composer");
  });

  it("hands the window a stop that ends a running turn, for Esc and the palette", async () => {
    const { api, stops } = await mount();
    await begin(api);

    let took = false;
    await act(async () => {
      took = stops[stops.length - 1]?.() ?? false;
    });

    expect(took).toBe(true);
    await waitFor(() => expect(api.calls).toEqual(["stop"]));
  });

  it("hands a stop that does nothing, and says so, when no turn runs", async () => {
    const { api, stops } = await mount();

    let took = true;
    await act(async () => {
      took = stops[stops.length - 1]?.() ?? true;
    });

    expect(took).toBe(false);
    expect(api.calls).toEqual([]);
  });

  it("takes the stop back when the panel goes away", async () => {
    const { view, stops } = await mount();

    view.unmount();

    expect(stops[stops.length - 1]).toBeNull();
  });

  it("says in the user's language why a turn failed, and offers retry when it can", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({
        type: "turn_failed",
        turn: 1,
        error: { kind: "unauthorized", retryable: true, message: "RAW BACKEND TEXT", category: null },
      });
    });

    expect(screen.getByText("The endpoint did not accept the key, or no key is saved.")).toBeTruthy();
    expect(screen.queryByText(/RAW BACKEND TEXT/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(api.calls).toEqual(["retry"]));
  });

  it("shows a stopped turn and an interrupted answer", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_completed", item: assistant(2, "half an ans", true) });
      api.emit({ type: "turn_stopped", turn: 1 });
    });

    expect(screen.getByText("half an ans")).toBeTruthy();
    expect(screen.getAllByText("Interrupted").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Stopped").length).toBeGreaterThan(0);
  });

  it("offers Continue when the step limit pauses the turn", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => api.emit({ type: "step_limit", turn: 1, steps: 8 }));

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    await waitFor(() => expect(api.calls).toEqual(["continue"]));
  });

  it("shows no confirmation for a cloud endpoint: the answer streams in at once (ADR-0048)", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: assistant(2, "") });
      api.emit({ type: "item_delta", itemId: 2, delta: "Hello" });
    });

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.getByText("Hello")).toBeTruthy();
  });

  it("starts a new chat from the header button", async () => {
    const { api } = await mount();

    fireEvent.click(screen.getByRole("button", { name: "New chat" }));

    await waitFor(() => expect(api.calls).toEqual(["new"]));
  });

  describe("closing the conversation from its tag in the header", () => {
    const close = () => screen.queryByRole("button", { name: "Close conversation" }) as HTMLButtonElement | null;

    it("shows no tag while the conversation is empty", async () => {
      await mount();

      expect(close()).toBeNull();
      expect(document.querySelector(".srx-ai__chat")).toBeNull();
    });

    it("puts the tag in a row of its own under the header, as figure 2 draws it", async () => {
      await mount({ snapshot: blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }) });

      const tag = document.querySelector(".srx-ai__chat") as HTMLElement;
      const head = document.querySelector(".srx-ai__head") as HTMLElement;
      const row = document.querySelector(".srx-ai__tabs") as HTMLElement;
      expect(head.contains(tag)).toBe(false);
      expect(row.contains(tag)).toBe(true);
      expect(head.nextElementSibling).toBe(row);
    });

    it("shows a status dot that follows the turn", async () => {
      const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }) });
      const dot = () => document.querySelector(".srx-ai__chat .srx-ai__chatdot") as HTMLElement;
      expect(dot().dataset.state).toBe("idle");

      await begin(api);

      expect(dot().dataset.state).toBe("running");
    });

    it("names the tag after the first message and keeps it to one line", async () => {
      await mount({ snapshot: blankSnapshot({ items: [user(1, "why does eth0 keep dropping?"), assistant(2, "ok")] }) });

      const tag = document.querySelector(".srx-ai__chat") as HTMLElement;
      expect(tag.textContent).toContain("why does eth0 keep dropping?");
      // The panel without a store draws the general conversation (ADR-0062).
      expect(tag.getAttribute("title")).toBe("General · why does eth0 keep dropping?");
    });

    it("closes through the same call as New chat, so the conversation stays in the history", async () => {
      const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }) });

      fireEvent.click(close() as HTMLButtonElement);

      await waitFor(() => expect(api.calls).toEqual(["new"]));
    });

    it("cannot be closed while a turn is running: the person stops it first", async () => {
      const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "ping")] }) });
      await begin(api);

      expect(close()?.disabled).toBe(true);
    });

    it("leaves the first message out of the tag when it is only reference cards", async () => {
      await mount({ snapshot: blankSnapshot({ items: [user(1, ""), assistant(2, "ok")] }) });

      expect(close()).not.toBeNull();
      expect((document.querySelector(".srx-ai__chat") as HTMLElement).textContent).toContain("New chat");
    });
  });

  it("clears the list when the backend resets", async () => {
    const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "old")] }) });
    expect(inList("old")).toBeTruthy();

    await act(async () => api.emit({ type: "reset" }));

    expect(screen.queryByText("old")).toBeNull();
  });
});

describe("AiPanel: an endpoint that cannot be used", () => {
  it("says it cannot be used, keeps the box and the draft, and does not claim there is no endpoint", async () => {
    const { api } = await mount();
    api.failNext("endpoint_unusable");
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "hello" } });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });

    expect(await screen.findByText(/cannot be used right now/)).toBeTruthy();
    expect(screen.queryByText(/No model endpoint is set up/)).toBeNull();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("hello");
  });
});

// DESIGN.md 4.17.4: the backend's own limits on a quoted selection get a sentence, not a raw code.
describe("AiPanel: a quoted selection the backend rejects (v0.2.5)", () => {
  it.each([
    ["quote_too_large", /over 200 lines or 64 KB/],
    ["quote_empty", /no text left to send/],
  ] as const)("explains %s", async (code, text) => {
    const { api } = await mount();
    api.failNext(code);
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "hello" } });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });

    expect(await screen.findByText(text)).toBeTruthy();
    expect(screen.queryByText(`ai.op.${code}`)).toBeNull();
  });
});

describe("AiPanel: no connection open (AC-89)", () => {
  const info = /No device connected/;

  it("never greys the chat out: box, Send and New chat work, and an info line explains", async () => {
    const { api } = await mount({ open: false, snapshot: blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }) });

    expect(screen.getByText(info)).toBeTruthy();
    expect(screen.getByText("pong")).toBeTruthy();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).disabled).toBe(false);
    expect((screen.getByRole("button", { name: "New chat" }) as HTMLButtonElement).disabled).toBe(false);
    type("what is a pull-up resistor");
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    await waitFor(() => expect(api.calls).toEqual(["send:what is a pull-up resistor"]));
    fireEvent.click(screen.getByRole("button", { name: "New chat" }));
    await waitFor(() => expect(api.calls).toContain("new"));
  });

  it("does not show the info line while a connection is open", async () => {
    await mount({ open: true });

    expect(screen.queryByText(info)).toBeNull();
  });

  // Maintainer 2026-11-25: the full-width bar above the box looked like an alert.
  // It is a small state chip beside the model now, with nothing to close.
  it("is a small chip beside the model picker above the box, not a bar, with no close button", async () => {
    await mount({ open: false });

    const chip = screen.getByText(info).closest(".srx-ai__nodev") as HTMLElement;
    expect(chip).not.toBeNull();
    expect(chip.closest(".srx-ai__above")).not.toBeNull();
    expect(chip.querySelector("svg[data-icon='unplug']")).not.toBeNull();
    expect(chip.getAttribute("role")).toBe("status");
    expect(document.querySelector(".srx-ai__info")).toBeNull();
    expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();
  });

  it("goes away when a connection opens", async () => {
    const { view } = await mount({ open: false });
    expect(screen.getByText(info)).toBeTruthy();

    view.rerender(
      <AiPanel api={createFakeAi()} device="thor" connectionOpen endpointsVersion={0} collapsed={false}
        onToggle={() => {}} onOpenSettings={() => {}} />,
    );

    expect(screen.queryByText(info)).toBeNull();
  });

  it("says when the backend refuses to send without a session, and keeps the text", async () => {
    const { api } = await mount({ open: false });
    api.failNext("no_session");
    type("hello");

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(await screen.findByText(/no open connection/)).toBeTruthy();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("hello");
  });
});

describe("AiPanel: tabs", () => {
  it("keeps the draft and the conversation when the selected tab changes", async () => {
    const api = createFakeAi(blankSnapshot({ items: [user(1, "kept")] }));
    const props = { api, connectionOpen: true, endpointsVersion: 0, collapsed: false, onToggle: () => {}, onOpenSettings: () => {} };
    const view = render(<AiPanel {...props} device="thor" />);
    await waitFor(() => expect(inList("kept")).toBeTruthy());
    type("half a question");

    view.rerender(<AiPanel {...props} device="other" />);

    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("half a question");
    expect(inList("kept")).toBeTruthy();
    expect(api.attaches).toBe(1);
  });

  it("sends with the device of the selected tab, and without one when no tab is open", async () => {
    const api = createFakeAi();
    const props = { api, connectionOpen: true, endpointsVersion: 0, collapsed: false, onToggle: () => {}, onOpenSettings: () => {} };
    const view = render(<AiPanel {...props} device="thor" />);
    await screen.findByRole("textbox");
    type("one");
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(api.sentDevices).toEqual(["thor"]));

    view.rerender(<AiPanel {...props} device={null} connectionOpen={false} />);
    type("two");
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(api.sentDevices).toEqual(["thor", null]));
  });

  it("shows the new conversation after New, though the id changed", async () => {
    const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "old")] }) });

    await act(async () => {
      api.emit({ type: "reset" });
      api.emit({ type: "conversation_changed", id: "c2" });
      api.emit({ type: "item_completed", item: user(1, "after new") });
    });

    expect(screen.queryByText("old")).toBeNull();
    expect(inList("after new")).toBeTruthy();
  });

  it("detaches when the panel unmounts", async () => {
    const { api, view } = await mount();

    view.unmount();

    expect(api.detaches).toBe(1);
  });
});
