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

  it("shows the session count at the right and no terminal size", () => {
    const stats = new StatsStore();
    stats.size("c1", 120, 32);
    setup({ tab: tab(), stats, count: 2 });
    expect(screen.getByText("2 sessions")).toBeTruthy();
    expect(screen.queryByText("120×32")).toBeNull();
    expect(screen.queryByRole("img", { name: /Terminal size/ })).toBeNull();
  });

});

describe("StatusBar look (user feedback 2026-11-22)", () => {
  it("does not repeat the connection name, target, state or time of the tab", () => {
    setup({ tab: tab() });
    const bar = screen.getByRole("contentinfo");
    expect(bar.textContent).not.toContain("n100-com");
    expect(bar.textContent).not.toContain("COM9");
    expect(bar.textContent).not.toContain("Connected");
    expect(bar.querySelector(".srx-statusbar__left")).toBeNull();
  });

  it("puts RX and TX at the left, each in its own color", () => {
    setup({ tab: tab() });
    const rx = screen.getByRole("img", { name: /^Received/ });
    const tx = screen.getByRole("img", { name: /^Sent/ });
    expect(rx.className).toContain("srx-statusbar__rx");
    expect(tx.className).toContain("srx-statusbar__tx");
  });

  it("gives each control and fact its own icon, so the bar is not one color", () => {
    setup({ tab: tab() });
    const bar = screen.getByRole("contentinfo");
    const icons = Array.from(bar.querySelectorAll("svg")).map((s) => s.getAttribute("data-icon"));
    expect(icons).toEqual(expect.arrayContaining(["arrowDown", "arrowUp", "eye", "type", "clock", "layers"]));
  });
});

describe("StatusBar view controls", () => {
  it("changes the view from a dropdown that names Text and HEX", () => {
    const { onViewChange } = setup({ tab: tab() });
    const select = screen.getByRole("combobox", { name: "View" }) as HTMLSelectElement;
    expect(select.value).toBe("text");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["Text", "HEX"]);

    fireEvent.change(select, { target: { value: "hex" } });
    expect(onViewChange).toHaveBeenCalledWith({ mode: "hex", charset: "utf8" });
  });

  it("keeps the encoding when going to Text, and offers UTF-8 and GBK by name", () => {
    const { onViewChange } = setup({ tab: tab(), prefs: { view: { mode: "hex", charset: "gbk" }, showTimes: true } });
    fireEvent.change(screen.getByRole("combobox", { name: "View" }), { target: { value: "text" } });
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
    expect(stops).toEqual(["SELECT", "SELECT", "BUTTON"]);
    for (const el of bar.querySelectorAll<HTMLElement>("button, select")) {
      expect(el.tabIndex).toBeGreaterThanOrEqual(0);
    }
  });
});

// DESIGN.md 3.1.15 (v0.2.5): a local terminal shows the byte totals, the session
// count and the time switch. It is shown as UTF-8 text, so it has no HEX view and
// no encoding choice. The time column is drawn for it, so the switch is there.
describe("StatusBar for a local terminal", () => {
  const local = () =>
    tab({ connectionId: "pty:local-pwsh-1", deviceId: undefined, kind: "local", name: "Local pwsh", target: "pwsh.exe" });

  it("shows the byte totals and the session count", () => {
    const stats = new StatsStore();
    stats.noteStatus("pty:local-pwsh-1", "connected", NOW);
    stats.rx("pty:local-pwsh-1", 2048);
    stats.tx("pty:local-pwsh-1", 12);
    setup({ tab: local(), stats, count: 2 });
    expect(screen.getByRole("img", { name: "Received 2.0 KB" })).toBeTruthy();
    expect(screen.getByRole("img", { name: "Sent 12 B" })).toBeTruthy();
    expect(screen.getByText("2 sessions")).toBeTruthy();
  });

  it("has no view or encoding control, only the time switch", () => {
    setup({ tab: local() });
    const bar = screen.getByRole("contentinfo");
    expect(within(bar).queryByRole("combobox")).toBeNull();
    expect(bar.querySelector("svg[data-icon='eye']")).toBeNull();
    expect(bar.querySelector("svg[data-icon='type']")).toBeNull();
    expect(within(bar).getAllByRole("button")).toHaveLength(1);
    expect(within(bar).getByRole("button", { name: "Times" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("tells the app when the time switch is clicked", () => {
    const { onShowTimesChange } = setup({ tab: local() });

    fireEvent.click(screen.getByRole("button", { name: "Times" }));

    expect(onShowTimesChange).toHaveBeenCalledWith(false);
  });

  it("still has them for a device connection next to it", () => {
    setup({ tab: tab() });
    expect(screen.getByRole("combobox", { name: "View" })).toBeTruthy();
  });
});
