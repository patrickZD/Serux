import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";

import type { Item } from "../ai/api";
import { createConversationStore } from "../ai/conversationStore";
import { createFakeAi, type FakeAi } from "../ai/fakeApi";
import { initI18n } from "../i18n";
import { BOTTOM_HEIGHT_KEY, BottomPanel, type BottomPanelProps } from "./BottomPanel";
import { idleMirrorApi } from "./mirrorApi";

// DESIGN.md 3.1.20: a panel under a device terminal, its height kept in localStorage.
const CONN = "ssh:10-0-0-1";

const run = (state: "running" | "done", itemId = 2): Item => ({
  kind: "tool_call",
  itemId,
  callId: `c${itemId}`,
  name: "run_command",
  input: JSON.stringify({ connection: CONN, command: "uptime" }),
  state,
  summary: "",
  result: state === "done" ? "状态：succeeded，退出码：0\n耗时：5 ms\n[stdout]\nup" : undefined,
});

/** A wrapper that holds the open state so the panel can call onOpenChange. */
function Controlled(
  props: Omit<BottomPanelProps, "open" | "onOpenChange"> & { startOpen?: boolean },
) {
  const { startOpen = false, ...rest } = props;
  const [open, setOpen] = useState(startOpen);
  return <BottomPanel {...rest} open={open} onOpenChange={setOpen} />;
}

function mountControlled(
  opts: { reveal?: { callId: string; nonce: number } | null; startOpen?: boolean } = {},
): FakeAi {
  const api = createFakeAi();
  const store = createConversationStore(api);
  store.ensure(CONN);
  render(
    <Controlled
      connectionId={CONN}
      tabKind="ssh"
      store={store}
      api={idleMirrorApi}
      onStop={() => undefined}
      reveal={opts.reveal ?? null}
      startOpen={opts.startOpen}
    />,
  );
  return api;
}

async function begin(api: FakeAi) {
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, CONN);
    api.emit(
      { type: "item_started", item: { kind: "user", itemId: 1, text: "go", refs: [] } },
      CONN,
    );
    api.emit({ type: "item_started", item: run("running") }, CONN);
  });
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

/* PLACEHOLDER_TESTS */

describe("BottomPanel", () => {
  it("is fully hidden when closed (no dock bar, no splitter)", () => {
    mountControlled({ startOpen: false });
    expect(screen.queryByRole("button", { name: "Hide panel" })).toBeNull();
    expect(screen.queryByRole("separator")).toBeNull();
  });

  it("shows the dock bar, splitter and body when open", () => {
    mountControlled({ startOpen: true });
    expect(screen.getByRole("button", { name: "Hide panel" })).toBeTruthy();
    expect(screen.getByRole("separator")).toBeTruthy();
  });

  it("auto-opens when a command runs (MirrorStrip sensor)", async () => {
    const api = mountControlled({ startOpen: false });
    await begin(api);
    // The sensor strip called onActive(true) → onOpenChange(true).
    expect(screen.getByText("uptime")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Hide panel" })).toBeTruthy();
  });

  it("hides again when the close button is clicked", async () => {
    const api = mountControlled({ startOpen: false });
    await begin(api);
    fireEvent.click(screen.getByRole("button", { name: "Hide panel" }));
    expect(screen.queryByRole("separator")).toBeNull();
  });

  it("does not re-open for a second command after being closed", async () => {
    const api = mountControlled({ startOpen: false });
    await begin(api);
    fireEvent.click(screen.getByRole("button", { name: "Hide panel" }));
    // A second command in the same turn does not re-open (wasBusy is still true).
    await act(async () => {
      api.emit({ type: "item_started", item: run("running", 3) }, CONN);
    });
    expect(screen.queryByRole("separator")).toBeNull();
  });

  it("keeps the height the person sets, and reads it back", () => {
    mountControlled({ startOpen: true });
    const bar = screen.getByRole("separator");
    fireEvent.keyDown(bar, { key: "ArrowUp", shiftKey: true });
    const stored = localStorage.getItem(BOTTOM_HEIGHT_KEY);
    expect(stored).not.toBeNull();
    cleanup();
    mountControlled({ startOpen: true });
    expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe(stored);
  });

  it("falls back to the default height when the stored one is not a number", () => {
    localStorage.setItem(BOTTOM_HEIGHT_KEY, "tall");
    mountControlled({ startOpen: true });
    expect(Number(screen.getByRole("separator").getAttribute("aria-valuenow"))).toBeGreaterThan(0);
  });

  it("opens when asked to show a call (reveal), with nothing running (T168)", () => {
    mountControlled({ reveal: { callId: "c2", nonce: 1 } });
    expect(screen.getByRole("button", { name: "Hide panel" })).toBeTruthy();
  });

  it("stays hidden without a reveal request", () => {
    mountControlled({ reveal: null, startOpen: false });
    expect(screen.queryByRole("button", { name: "Hide panel" })).toBeNull();
  });

  // DESIGN.md 3.1.20 (2026-12-13): the Agent page exists only once there is an Agent action.
  it("has no Agent tab for a session where nobody has run an Agent action", () => {
    mountControlled({ startOpen: true });
    expect(screen.queryByRole("button", { name: "Agent" })).toBeNull();
    expect(screen.getByRole("button", { name: "Local terminal" })).toBeTruthy();
  });

  it("shows the Agent tab once an exec action exists", async () => {
    const api = mountControlled({ startOpen: true });
    await begin(api);
    expect(screen.getByRole("button", { name: "Agent" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Local terminal" })).toBeTruthy();
    // The first action brings the Agent page forward.
    expect(screen.getByText("uptime")).toBeTruthy();
  });

  it("has no Agent tab for a serial connection without actions", () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("serial:COM3");
    render(
      <Controlled
        connectionId="serial:COM3"
        tabKind="serial"
        store={store}
        api={idleMirrorApi}
        onStop={() => undefined}
        reveal={null}
        startOpen
      />,
    );
    expect(screen.queryByRole("button", { name: "Agent" })).toBeNull();
    expect(screen.getByRole("button", { name: "Local terminal" })).toBeTruthy();
  });

  // The parent controls open via onOpenChange; verify the callback fires.
  it("calls onOpenChange(false) when hide is clicked", () => {
    const onChange = vi.fn();
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure(CONN);
    render(
      <BottomPanel
        connectionId={CONN}
        tabKind="ssh"
        store={store}
        api={idleMirrorApi}
        onStop={() => undefined}
        reveal={null}
        open
        onOpenChange={onChange}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Hide panel" }));
    expect(onChange).toHaveBeenCalledWith(false);
  });

  it("toggles maximize and restores the previous height", () => {
    mountControlled({ startOpen: true });
    const bar = screen.getByRole("separator");
    const originalHeight = bar.getAttribute("aria-valuenow");

    // Click maximize — the body height should switch to a CSS calc string.
    const maxBtn = screen.getByRole("button", { name: "Maximize panel" });
    fireEvent.click(maxBtn);

    // After maximizing, the button label switches to "Collapse panel".
    expect(screen.getByRole("button", { name: "Collapse panel" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Maximize panel" })).toBeNull();

    // Click collapse to restore.
    fireEvent.click(screen.getByRole("button", { name: "Collapse panel" }));
    expect(screen.getByRole("button", { name: "Maximize panel" })).toBeTruthy();

    // The splitter still carries the original height value.
    expect(bar.getAttribute("aria-valuenow")).toBe(originalHeight);
  });
});
