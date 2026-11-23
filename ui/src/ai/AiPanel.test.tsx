import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";

const { answerConsent } = vi.hoisted(() => ({ answerConsent: vi.fn() }));
vi.mock("../device/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../device/api")>()),
  answerConsent,
}));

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
  answerConsent.mockReset();
  answerConsent.mockResolvedValue("send");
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
});

describe("AiPanel: conversation", () => {
  it("shows the read-only mark and the endpoint name", async () => {
    await mount();

    expect(screen.getByText("Read-only")).toBeTruthy();
    // The header names the endpoint; the picker above the box names the model with it.
    expect(document.querySelector(".srx-ai__endpoint")?.textContent).toBe("Lab vLLM");
  });

  it("shows messages as text, never as markup (RL-15)", async () => {
    const { view } = await mount({
      snapshot: blankSnapshot({
        items: [user(1, "<img src=x onerror=alert(1)>"), assistant(2, "**not bold** <b>tag</b>")],
      }),
    });

    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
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

  it("keeps the box open while a turn runs (it takes `/` commands) and shows Stop", async () => {
    const { api } = await mount();
    await begin(api);

    expect((screen.getByRole("textbox") as HTMLTextAreaElement).disabled).toBe(false);
    expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await waitFor(() => expect(api.calls).toEqual(["stop"]));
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

  it("shows the first-send consent dialog and closes it once answered", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({
        type: "need_consent",
        requestId: "consent-1",
        deviceId: "thor",
        endpointId: "cloud-1",
        endpointName: "Cloud One",
        preview: { text: "x", bytes: 1, truncated: false },
      });
    });

    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.textContent).toContain("Cloud One");
    fireEvent.click(screen.getByRole("button", { name: "The customer agrees, send" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  });

  it("answers with the request id and the decision only, even after the tab changed (F-DEV-07)", async () => {
    const { api, view } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({
        type: "need_consent",
        requestId: "consent-7",
        deviceId: "thor",
        endpointId: "cloud-1",
        endpointName: "Cloud One",
        preview: { text: "x", bytes: 1, truncated: false },
      });
    });
    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.textContent).toContain("Thor A");

    // The person selects another tab while the dialog is open.
    view.rerender(
      <AiPanel
        api={api}
        device="other-device"
        deviceName={(id) => (id === "thor" ? "Thor A" : "Other")}
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "The customer agrees, send" }));

    await waitFor(() => expect(answerConsent).toHaveBeenCalledTimes(1));
    expect(answerConsent.mock.calls[0]).toEqual(["consent-7", true]);
  });

  it("starts a new chat from the header button", async () => {
    const { api } = await mount();

    fireEvent.click(screen.getByRole("button", { name: "New chat" }));

    await waitFor(() => expect(api.calls).toEqual(["new"]));
  });

  it("clears the list when the backend resets", async () => {
    const { api } = await mount({ snapshot: blankSnapshot({ items: [user(1, "old")] }) });
    expect(screen.getByText("old")).toBeTruthy();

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

describe("AiPanel: no connection open (AC-89)", () => {
  const info = /No device connection available/;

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

  it("lets the person dismiss the line, and keeps it away for the rest of the window session", async () => {
    const { view } = await mount({ open: false });
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText(info)).toBeNull();

    view.rerender(
      <AiPanel api={createFakeAi()} device="thor" connectionOpen endpointsVersion={0} collapsed={false}
        onToggle={() => {}} onOpenSettings={() => {}} />,
    );
    view.rerender(
      <AiPanel api={createFakeAi()} device="thor" connectionOpen={false} endpointsVersion={0} collapsed={false}
        onToggle={() => {}} onOpenSettings={() => {}} />,
    );
    expect(screen.queryByText(info)).toBeNull();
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
    await screen.findByText("kept");
    type("half a question");

    view.rerender(<AiPanel {...props} device="other" />);

    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("half a question");
    expect(screen.getByText("kept")).toBeTruthy();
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
    expect(screen.getByText("after new")).toBeTruthy();
  });

  it("detaches when the panel unmounts", async () => {
    const { api, view } = await mount();

    view.unmount();

    expect(api.detaches).toBe(1);
  });
});
