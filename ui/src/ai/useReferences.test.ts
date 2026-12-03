import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useReferences } from "./useReferences";

// DESIGN.md 3.6.4: the task timeline's "Go to terminal" asks the tab of the action to show the
// row of the command. There is no record line for it, so the request carries the text only.

function setup(open: string[]) {
  const select = vi.fn();
  const hook = renderHook(() =>
    useReferences({ reveal: () => undefined, hasConnection: (id) => open.includes(id), select }),
  );
  return { hook, select };
}

describe("useReferences.goToText", () => {
  it("selects the tab and asks it to find the text, newest match first", () => {
    const { hook, select } = setup(["c1"]);
    let done = false;
    act(() => {
      done = hook.result.current.goToText("c1", "uptime");
    });
    expect(done).toBe(true);
    expect(select).toHaveBeenCalledWith("c1");
    expect(hook.result.current.jump).toMatchObject({ connection: "c1", text: "uptime", atMs: null, rows: 1 });
  });

  it("says no when the connection is not open any more", () => {
    const { hook, select } = setup([]);
    let done = true;
    act(() => {
      done = hook.result.current.goToText("c1", "uptime");
    });
    expect(done).toBe(false);
    expect(select).not.toHaveBeenCalled();
    expect(hook.result.current.jump).toBeNull();
  });

  it("makes a repeat of the same request a new one", () => {
    const { hook } = setup(["c1"]);
    act(() => void hook.result.current.goToText("c1", "uptime"));
    const first = hook.result.current.jump?.nonce ?? 0;
    act(() => void hook.result.current.goToText("c1", "uptime"));
    expect(hook.result.current.jump?.nonce).toBe(first + 1);
  });
});
