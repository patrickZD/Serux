import { describe, expect, it, vi } from "vitest";

import { viewMenuActions, viewMenuChecked } from "./viewMenu";

const prefs = (mode: "text" | "hex", charset: "utf8" | "gbk", showTimes = true) => ({
  view: { mode, charset },
  showTimes,
});

describe("viewMenuChecked", () => {
  it("ticks text view, its encoding and the time column", () => {
    expect(viewMenuChecked(prefs("text", "gbk"))).toEqual({
      "view.text": true,
      "view.hex": false,
      "view.utf8": false,
      "view.gbk": true,
      "view.timestamps": true,
    });
  });

  it("ticks no encoding in HEX view", () => {
    const ticks = viewMenuChecked(prefs("hex", "utf8", false));

    expect([ticks["view.hex"], ticks["view.utf8"], ticks["view.gbk"], ticks["view.timestamps"]]).toEqual([
      true, false, false, false,
    ]);
  });
});

describe("viewMenuActions", () => {
  it("keeps the remembered encoding when switching between text and HEX", () => {
    const setView = vi.fn();
    const a = viewMenuActions(prefs("text", "gbk"), setView, () => {});

    a["view.hex"]?.();
    a["view.text"]?.();

    expect(setView.mock.calls).toEqual([[{ mode: "hex", charset: "gbk" }], [{ mode: "text", charset: "gbk" }]]);
  });

  it("picking an encoding shows text in it, and the time item flips the column", () => {
    const setView = vi.fn();
    const setTimes = vi.fn();
    const a = viewMenuActions(prefs("hex", "utf8", true), setView, setTimes);

    a["view.gbk"]?.();
    a["view.timestamps"]?.();

    expect(setView).toHaveBeenCalledWith({ mode: "text", charset: "gbk" });
    expect(setTimes).toHaveBeenCalledWith(false);
  });
});
