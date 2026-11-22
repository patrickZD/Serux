import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { StatsStore } from "../terminal/connectionStats";
import { DEFAULT_VIEW_PREFS, type ViewPrefs } from "../terminal/viewPrefs";
import type { SessionView } from "./api";
import { StatusBar } from "./StatusBar";

const NOW = Date.UTC(2026, 10, 22, 8, 0, 0);

const tab = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "c1",
  deviceId: "n100",
  kind: "serial",
  name: "n100-com",
  status: "connected",
  reason: null,
  target: "COM9",
  ...over,
});

function setup(over: { tab?: SessionView; prefs?: ViewPrefs; stats?: StatsStore; count?: number } = {}) {
  const stats = over.stats ?? new StatsStore();
  const onViewChange = vi.fn();
  const onShowTimesChange = vi.fn();
  const view = render(
    <StatusBar
      count={over.count ?? 3}
      tab={over.tab}
      stats={stats}
      prefs={over.prefs ?? DEFAULT_VIEW_PREFS}
      onViewChange={onViewChange}
      onShowTimesChange={onShowTimesChange}
    />,
  );
  return { stats, onViewChange, onShowTimesChange, view };
}

beforeEach(async () => {
  await initI18n({ navigatorLanguages: ["en-US"] });
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("StatusBar without a selected tab", () => {
  it("shows only the session count", () => {
    setup({ count: 3 });
    const bar = screen.getByRole("contentinfo");
    expect(bar.textContent).toBe("3 sessions");
    expect(within(bar).queryByRole("button")).toBeNull();
  });

  it("says 1 session in the singular", () => {
    setup({ count: 1 });
    expect(screen.getByText("1 session")).toBeTruthy();
  });
});

describe("StatusBar for the selected connection (DESIGN.md 3.1.15)", () => {
  it("shows the dot, the name, the target and the connected time", () => {
    const stats = new StatsStore();
    stats.noteStatus("c1", "connected", NOW - (12 * 60 + 41) * 1000);
    setup({ tab: tab(), stats });
    const bar = screen.getByRole("contentinfo");
    expect(within(bar).getByRole("img", { name: "Connected" })).toBeTruthy();
    expect(within(bar).getByText("n100-com")).toBeTruthy();
    expect(within(bar).getByText("COM9")).toBeTruthy();
    expect(within(bar).getByText("Connected 12:41")).toBeTruthy();
  });

  it("ticks the connected time every second", () => {
    const stats = new StatsStore();
    stats.noteStatus("c1", "connected", NOW);
    setup({ tab: tab(), stats });
    expect(screen.getByText("Connected 00:00")).toBeTruthy();
    act(() => void vi.advanceTimersByTime(5000));
    expect(screen.getByText("Connected 00:05")).toBeTruthy();
  });

  it("names the state without a time when not connected", () => {
    setup({ tab: tab({ status: "reconnecting" }) });
    const bar = screen.getByRole("contentinfo");
    expect(within(bar).getByText("Reconnecting")).toBeTruthy();
    expect(bar.textContent).not.toMatch(/\d\d:\d\d/);
  });

  it("shows the byte totals", () => {
    const stats = new StatsStore();
    stats.noteStatus("c1", "connected", NOW);
    stats.rx("c1", 12_700);
    stats.tx("c1", 86);
    setup({ tab: tab(), stats });
    expect(screen.getByRole("img", { name: "Received 12.4 KB" }).textContent).toBe("RX 12.4 KB");
    expect(screen.getByRole("img", { name: "Sent 86 B" }).textContent).toBe("TX 86 B");
  });

  it("keeps the RX and TX words and puts the arrow icon in front of each", () => {
    const stats = new StatsStore();
    stats.noteStatus("c1", "connected", NOW);
    setup({ tab: tab(), stats });

    expect(screen.getByRole("img", { name: /^Received/ }).querySelector("svg[data-icon='arrowDown']")).not.toBeNull();
    expect(screen.getByRole("img", { name: /^Sent/ }).querySelector("svg[data-icon='arrowUp']")).not.toBeNull();
  });

  it("has no silence indicator", () => {
    const stats = new StatsStore();
    stats.noteStatus("c1", "connected", NOW);
    setup({ tab: tab(), stats });
    act(() => void vi.advanceTimersByTime(30_000));
    expect(screen.queryByText(/silen|静默/i)).toBeNull();
  });

  it("shows the terminal size and the session count at the right", () => {
    const stats = new StatsStore();
    stats.size("c1", 120, 32);
    setup({ tab: tab(), stats, count: 2 });
    expect(screen.getByText("120×32")).toBeTruthy();
    expect(screen.getByRole("img", { name: "Terminal size: 120 columns × 32 rows" })).toBeTruthy();
    expect(screen.getByText("2 sessions")).toBeTruthy();
  });

  it("shows no size before the terminal reported one", () => {
    setup({ tab: tab() });
    expect(screen.queryByText(/×/)).toBeNull();
  });

  it("shows user@host:port for an SSH connection", () => {
    setup({ tab: tab({ kind: "ssh", target: "root@10.0.0.5:2222" }) });
    expect(screen.getByText("root@10.0.0.5:2222")).toBeTruthy();
  });
});

describe("StatusBar view controls", () => {
  it("marks the current view and changes it from the two buttons", () => {
    const { onViewChange } = setup({ tab: tab() });
    const text = screen.getByRole("button", { name: "Text" });
    const hex = screen.getByRole("button", { name: "HEX" });
    expect(text.getAttribute("aria-pressed")).toBe("true");
    expect(hex.getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(hex);
    expect(onViewChange).toHaveBeenCalledWith({ mode: "hex", charset: "utf8" });
  });

  it("keeps the encoding when going to Text, and offers UTF-8 and GBK by name", () => {
    const { onViewChange } = setup({ tab: tab(), prefs: { view: { mode: "hex", charset: "gbk" }, showTimes: true } });
    fireEvent.click(screen.getByRole("button", { name: "Text" }));
    expect(onViewChange).toHaveBeenCalledWith({ mode: "text", charset: "gbk" });

    const select = screen.getByRole("combobox", { name: "Encoding" }) as HTMLSelectElement;
    expect(select.value).toBe("gbk");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["UTF-8", "GBK"]);
  });

  it("changes the encoding and disables it in HEX", () => {
    const { onViewChange, view } = setup({ tab: tab() });
    fireEvent.change(screen.getByRole("combobox", { name: "Encoding" }), { target: { value: "gbk" } });
    expect(onViewChange).toHaveBeenCalledWith({ mode: "text", charset: "gbk" });

    view.rerender(
      <StatusBar
        count={1}
        tab={tab()}
        stats={new StatsStore()}
        prefs={{ view: { mode: "hex", charset: "utf8" }, showTimes: true }}
        onViewChange={vi.fn()}
        onShowTimesChange={vi.fn()}
      />,
    );
    expect((screen.getByRole("combobox", { name: "Encoding" }) as HTMLSelectElement).disabled).toBe(true);
  });

  it("toggles the time column with aria-pressed", () => {
    const { onShowTimesChange } = setup({ tab: tab(), prefs: { ...DEFAULT_VIEW_PREFS, showTimes: false } });
    const toggle = screen.getByRole("button", { name: "Times" });
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(toggle);
    expect(onShowTimesChange).toHaveBeenCalledWith(true);
  });

  it("reaches every control with the keyboard in a sensible order", () => {
    setup({ tab: tab() });
    const bar = screen.getByRole("contentinfo");
    const stops = Array.from(bar.querySelectorAll<HTMLElement>("button, select")).map((e) => e.tagName);
    expect(stops).toEqual(["BUTTON", "BUTTON", "SELECT", "BUTTON"]);
    for (const el of bar.querySelectorAll<HTMLElement>("button, select")) {
      expect(el.tabIndex).toBeGreaterThanOrEqual(0);
    }
  });
});
