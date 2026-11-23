import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { BAR_HEIGHT_PX, BAR_WIDTH_PX, SelectionBar, placeBar, type BarGeometry } from "./SelectionBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const GEO: BarGeometry = {
  startRow: 5,
  startCol: 4,
  endRow: 7,
  endCol: 20,
  cellW: 8,
  cellH: 16,
  originX: 30,
  boxW: 800,
  boxH: 400,
};

describe("placeBar (ADR-0034)", () => {
  it("goes right of the end of the selection, on the same line", () => {
    const at = placeBar(GEO);
    expect(at.flipped).toBe(false);
    expect(at.left).toBeGreaterThanOrEqual(30 + 20 * 8);
    expect(at.left).toBeLessThan(30 + 20 * 8 + 20);
    // The bar is centered on the row of the selection end.
    const rowTop = 7 * 16;
    expect(at.top).toBeLessThanOrEqual(rowTop);
    expect(at.top + BAR_HEIGHT_PX).toBeGreaterThanOrEqual(rowTop + 16);
  });

  it("goes above the selection when the right side is too narrow", () => {
    const at = placeBar({ ...GEO, boxW: 30 + 20 * 8 + BAR_WIDTH_PX - 1 });
    expect(at.flipped).toBe(true);
    expect(at.top + BAR_HEIGHT_PX).toBeLessThanOrEqual(5 * 16);
    expect(at.left + BAR_WIDTH_PX).toBeLessThanOrEqual(30 + 20 * 8 + BAR_WIDTH_PX - 1);
    expect(at.left).toBeGreaterThanOrEqual(0);
  });

  it("stays on the right when it just fits", () => {
    expect(placeBar({ ...GEO, boxW: 30 + 20 * 8 + 6 + BAR_WIDTH_PX }).flipped).toBe(false);
  });

  it("goes below when there is no room above the first row", () => {
    const at = placeBar({ ...GEO, startRow: 0, endRow: 1, boxW: 100 });
    expect(at.flipped).toBe(true);
    expect(at.top).toBeGreaterThanOrEqual(2 * 16);
  });
});

function setup(over: Partial<{ canAsk: boolean; hint: string | null }> = {}) {
  const on = { onAsk: vi.fn(), onSend: vi.fn(), onCopy: vi.fn() };
  render(<SelectionBar left={10} top={20} canAsk={over.canAsk ?? true} hint={over.hint ?? null} {...on} />);
  return on;
}

describe("SelectionBar", () => {
  it("has the three buttons, each with a name", () => {
    setup();
    expect(screen.getByRole("button", { name: "Ask AI" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Send to chat" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Copy" })).toBeTruthy();
  });

  it("runs the matching handler", () => {
    const on = setup();
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect([on.onAsk.mock.calls.length, on.onSend.mock.calls.length, on.onCopy.mock.calls.length]).toEqual([1, 1, 1]);
  });

  it("is placed where it is told", () => {
    setup();
    const bar = screen.getByRole("toolbar");
    expect(bar.style.left).toBe("10px");
    expect(bar.style.top).toBe("20px");
  });

  it("keeps a mouse press from taking the focus (and the selection) off the terminal", () => {
    setup();
    expect(fireEvent.mouseDown(screen.getByRole("button", { name: "Copy" }))).toBe(false);
  });

  it("without a way to the sidebar offers only Copy", () => {
    setup({ canAsk: false });
    expect(screen.queryByRole("button", { name: "Ask AI" })).toBeNull();
    expect(screen.getByRole("button", { name: "Copy" })).toBeTruthy();
  });

  it("says why a selection could not be quoted", () => {
    setup({ hint: "Cannot place this selection in the session record" });
    expect(screen.getByRole("status").textContent).toContain("Cannot place");
  });
});
