import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { SessionView } from "./api";
import { useShell, type ShellDeps } from "./useShell";

const view = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

/** The outside world as the hook sees it, all replaceable. */
function deps(over: Partial<ShellDeps> = {}) {
  const listeners: Array<(e: { connectionId: string; status: SessionView["status"]; reason: string | null }) => void> = [];
  const unlisten = vi.fn();
  const base: ShellDeps = {
    listSessions: vi.fn(async () => []),
    closeSession: vi.fn(async () => {}),
    onConnectionState: vi.fn(async (handler) => {
      listeners.push(handler);
      return unlisten;
    }),
  };
  return {
    deps: { ...base, ...over },
    emit: (e: { connectionId: string; status: SessionView["status"]; reason: string | null }) =>
      listeners.forEach((l) => l(e)),
    unlisten,
  };
}

afterEach(cleanup);
beforeEach(() => vi.clearAllMocks());

describe("useShell start-up", () => {
  it("starts with nothing and says it is still loading", () => {
    const { deps: d } = deps({ listSessions: vi.fn(() => new Promise<SessionView[]>(() => {})) });

    const { result } = renderHook(() => useShell(d));

    expect(result.current.tabs).toEqual([]);
    expect(result.current.loaded).toBe(false);
  });

  it("builds the tabs from what the backend holds, so a reload finds them again", async () => {
    const { deps: d } = deps({ listSessions: vi.fn(async () => [view(), view({ connectionId: "ssh:b", kind: "ssh", name: "b" })]) });

    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    expect(result.current.tabs.map((t) => t.connectionId)).toEqual(["com:n60-com", "ssh:b"]);
    expect(result.current.selected).toBe("com:n60-com");
  });

  it("is loaded and empty when nothing is open, so the empty state shows", async () => {
    const { deps: d } = deps();

    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    expect(result.current.tabs).toEqual([]);
    expect(result.current.selected).toBeNull();
  });

  it("is loaded and empty, not stuck loading, when the backend cannot be asked", async () => {
    const { deps: d } = deps({ listSessions: vi.fn(async () => { throw new Error("no backend"); }) });

    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    expect(result.current.tabs).toEqual([]);
    expect(result.current.loadError).toBe("no backend");
  });

  it("listens for status events once and stops listening when it goes away", async () => {
    const { deps: d, unlisten } = deps();

    const { unmount } = renderHook(() => useShell(d));
    await waitFor(() => expect(d.onConnectionState).toHaveBeenCalledTimes(1));
    unmount();

    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });

  it("stops listening even if it goes away before the listener was ready", async () => {
    let ready: (f: () => void) => void = () => {};
    const unlisten = vi.fn();
    const { deps: d } = deps({
      onConnectionState: vi.fn(() => new Promise<() => void>((r) => (ready = r))),
    });

    const { unmount } = renderHook(() => useShell(d));
    unmount();
    ready(unlisten);

    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });
});

describe("useShell events", () => {
  it("updates a tab's status and reason from a connection-state event", async () => {
    const { deps: d, emit } = deps({ listSessions: vi.fn(async () => [view()]) });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));
    await waitFor(() => expect(d.onConnectionState).toHaveBeenCalled());

    act(() => emit({ connectionId: "com:n60-com", status: "reconnecting", reason: "the port was unplugged" }));

    expect(result.current.tabs[0]?.status).toBe("reconnecting");
    expect(result.current.tabs[0]?.reason).toBe("the port was unplugged");
  });

  it("ignores an event for a tab that is not there", async () => {
    const { deps: d, emit } = deps({ listSessions: vi.fn(async () => [view()]) });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));
    await waitFor(() => expect(d.onConnectionState).toHaveBeenCalled());

    act(() => emit({ connectionId: "com:gone", status: "error", reason: "x" }));

    expect(result.current.tabs).toHaveLength(1);
  });
});

describe("useShell opening and closing", () => {
  it("opens a tab for a connection the dialogs made, and shows it", async () => {
    const { deps: d } = deps();
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    act(() => result.current.open(view()));

    expect(result.current.tabs.map((t) => t.connectionId)).toEqual(["com:n60-com"]);
    expect(result.current.selected).toBe("com:n60-com");
  });

  it("closes through the backend and then removes the tab", async () => {
    const { deps: d } = deps({ listSessions: vi.fn(async () => [view()]) });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    await act(async () => {
      await result.current.close("com:n60-com");
    });

    expect(d.closeSession).toHaveBeenCalledWith("com:n60-com");
    expect(result.current.tabs).toEqual([]);
  });

  it("keeps the tab, and says why, when the backend could not close the connection", async () => {
    // Removing the tab anyway would leave a serial port held with nothing on
    // screen to release it: the very orphan this whole design is meant to avoid.
    const { deps: d } = deps({
      listSessions: vi.fn(async () => [view()]),
      closeSession: vi.fn(async () => { throw new Error("the session could not be recorded"); }),
    });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    await act(async () => {
      await result.current.close("com:n60-com");
    });

    expect(result.current.tabs).toHaveLength(1);
    expect(result.current.closeError).toBe("the session could not be recorded");
  });

  it("clears an old close error once a later close works", async () => {
    const closeSession = vi
      .fn<(id: string) => Promise<void>>()
      .mockRejectedValueOnce(new Error("first failure"))
      .mockResolvedValueOnce(undefined);
    const { deps: d } = deps({ listSessions: vi.fn(async () => [view()]), closeSession });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));
    await act(async () => { await result.current.close("com:n60-com"); });

    await act(async () => { await result.current.close("com:n60-com"); });

    expect(result.current.closeError).toBeNull();
    expect(result.current.tabs).toEqual([]);
  });

  it("selects a tab", async () => {
    const { deps: d } = deps({ listSessions: vi.fn(async () => [view(), view({ connectionId: "ssh:b", kind: "ssh", name: "b" })]) });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    act(() => result.current.select("ssh:b"));

    expect(result.current.selected).toBe("ssh:b");
  });

  it("does not close the same connection twice while one close is running", async () => {
    let finish: () => void = () => {};
    const closeSession = vi.fn(() => new Promise<void>((done) => (finish = done)));
    const { deps: d } = deps({ listSessions: vi.fn(async () => [view()]), closeSession });
    const { result } = renderHook(() => useShell(d));
    await waitFor(() => expect(result.current.loaded).toBe(true));

    act(() => {
      void result.current.close("com:n60-com");
      void result.current.close("com:n60-com");
    });
    finish();

    await waitFor(() => expect(closeSession).toHaveBeenCalledTimes(1));
  });
});
