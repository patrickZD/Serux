import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { DEFAULT_VIEW_PREFS, useViewPrefs } from "./viewPrefs";

describe("useViewPrefs (DESIGN.md 3.1.15)", () => {
  it("gives every connection the defaults of the old terminal bar", () => {
    const { result } = renderHook(() => useViewPrefs());
    expect(result.current.prefsOf("a")).toEqual({
      view: { mode: "text", charset: "utf8" },
      showTimes: true,
    });
    expect(DEFAULT_VIEW_PREFS.showTimes).toBe(true);
  });

  it("remembers the view and the time switch per connection", () => {
    const { result } = renderHook(() => useViewPrefs());
    act(() => result.current.setView("a", { mode: "hex", charset: "gbk" }));
    act(() => result.current.setShowTimes("b", false));

    expect(result.current.prefsOf("a")).toEqual({ view: { mode: "hex", charset: "gbk" }, showTimes: true });
    expect(result.current.prefsOf("b")).toEqual({ view: { mode: "text", charset: "utf8" }, showTimes: false });
    expect(result.current.prefsOf("c")).toEqual(DEFAULT_VIEW_PREFS);
  });

  it("keeps a connection's choice when another one changes", () => {
    const { result } = renderHook(() => useViewPrefs());
    act(() => result.current.setShowTimes("a", false));
    act(() => result.current.setView("b", { mode: "hex", charset: "utf8" }));
    expect(result.current.prefsOf("a").showTimes).toBe(false);
  });
});
