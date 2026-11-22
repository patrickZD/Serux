import { describe, expect, it, vi } from "vitest";

import type { BannerFrame } from "./banner";
import { drawBannerFrame, paintFrame } from "./bannerDraw";

const frame: BannerFrame = { left: 10, width: 40, height: 6, ruleRows: [2], rowsAboveCursor: 8 };

describe("paintFrame (DESIGN.md 3.1.10)", () => {
  it("draws one box and one rule, from the middle of the first cell to the middle of the last", () => {
    const el = document.createElement("div");

    paintFrame(el, frame);

    const box = el.querySelector<HTMLElement>(".srx-banner-frame__box");
    expect(box?.style.left).toBe("1.25%");
    expect(box?.style.right).toBe("1.25%");
    expect(parseFloat(box?.style.top ?? "")).toBeCloseTo(50 / 6, 3);
    const rule = el.querySelector<HTMLElement>(".srx-banner-frame__rule");
    expect(parseFloat(rule?.style.top ?? "")).toBeCloseTo((2.5 / 6) * 100, 3);
    expect(el.querySelectorAll(".srx-banner-frame__rule")).toHaveLength(1);
  });

  it("does not add a second frame when xterm renders again", () => {
    const el = document.createElement("div");

    paintFrame(el, frame);
    paintFrame(el, frame);

    expect(el.querySelectorAll(".srx-banner-frame__box")).toHaveLength(1);
  });

  it("uses no color of its own: the stylesheet colors it from a theme variable", () => {
    const el = document.createElement("div");

    paintFrame(el, frame);

    expect(el.innerHTML).not.toMatch(/#[0-9a-f]{3,6}|rgb/i);
  });
});

describe("drawBannerFrame", () => {
  it("puts a marker on the first box row and a decoration the size of the box", () => {
    const marker = { line: 3 };
    const registerMarker = vi.fn(() => marker);
    const registerDecoration = vi.fn(() => ({ onRender: vi.fn() }));
    const term = { registerMarker, registerDecoration } as never;

    drawBannerFrame(term, frame);

    expect(registerMarker).toHaveBeenCalledWith(-8);
    expect(registerDecoration).toHaveBeenCalledWith(
      expect.objectContaining({ marker, x: 10, width: 40, height: 6, layer: "top" }),
    );
  });

  it("draws nothing when xterm gives no marker", () => {
    const registerDecoration = vi.fn();
    const term = { registerMarker: () => undefined, registerDecoration } as never;

    expect(drawBannerFrame(term, frame)).toBeUndefined();
    expect(registerDecoration).not.toHaveBeenCalled();
  });
});
