import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { useReconnect } from "./useReconnect";

afterEach(cleanup);

describe("useReconnect (DESIGN.md 3.1.18)", () => {
  it("runs once for two requests in the same tick, and is busy meanwhile", async () => {
    let finish: (v: string | null) => void = () => {};
    let calls = 0;
    const { result } = renderHook(() =>
      useReconnect(() => {
        calls += 1;
        return new Promise<string | null>((done) => (finish = done));
      }),
    );

    act(() => {
      result.current.run("com:a");
      result.current.run("com:a");
    });

    expect(calls).toBe(1);
    expect(result.current.busy.has("com:a")).toBe(true);
    await act(async () => finish(null));
    await waitFor(() => expect(result.current.busy.has("com:a")).toBe(false));
  });

  it("keeps the failure sentence until the next try, and a success clears it", async () => {
    const answers: Array<string | null> = ["No port.", null];
    const { result } = renderHook(() => useReconnect(async () => answers.shift() ?? null));

    await act(async () => result.current.run("com:a"));
    await waitFor(() => expect(result.current.failures["com:a"]).toBe("No port."));

    await act(async () => result.current.run("com:a"));
    await waitFor(() => expect(result.current.failures["com:a"]).toBeUndefined());
  });

  it("comes back from a reconnect that threw", async () => {
    const { result } = renderHook(() => useReconnect(async () => Promise.reject(new Error("boom"))));

    await act(async () => result.current.run("com:a"));

    await waitFor(() => expect(result.current.busy.size).toBe(0));
    expect(result.current.failures).toEqual({});
  });

  it("tracks each connection on its own", async () => {
    const pending: Array<(v: null) => void> = [];
    const { result } = renderHook(() => useReconnect(() => new Promise<null>((done) => pending.push(done))));

    act(() => {
      result.current.run("com:a");
      result.current.run("ssh:b");
    });

    expect(pending).toHaveLength(2);
    expect([...result.current.busy].sort()).toEqual(["com:a", "ssh:b"]);
    await act(async () => pending[0]?.(null));
    await waitFor(() => expect([...result.current.busy]).toEqual(["ssh:b"]));
  });
});
