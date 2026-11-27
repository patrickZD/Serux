import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { StatsStore } from "../terminal/connectionStats";
import { DEFAULT_VIEW_PREFS } from "../terminal/viewPrefs";
import { StatusBar } from "./StatusBar";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const full = { cpuPercent: 23, memoryPercent: 35, gpuPercent: 8 };

function setVisibility(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
  document.dispatchEvent(new Event("visibilitychange"));
}

function renderBar() {
  return render(
    <StatusBar
      count={1}
      stats={new StatsStore()}
      prefs={DEFAULT_VIEW_PREFS}
      onViewChange={vi.fn()}
      onShowTimesChange={vi.fn()}
    />,
  );
}

/** Let the pending invoke promise settle inside act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(async () => {
  await initI18n({ navigatorLanguages: ["en-US"] });
  vi.useFakeTimers();
  invoke.mockReset();
  setVisibility("visible");
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("StatusBar host load group (T153, DESIGN.md 3.1.15)", () => {
  it("shows CPU, GPU and memory as percentages with a bar each", async () => {
    invoke.mockResolvedValue(full);
    renderBar();
    await flush();
    const group = screen.getByRole("group", { name: "This computer · the one running Serux" });
    expect(group.textContent).toBe("CPU 23%GPU 8%RAM 35%");
    const fills = group.querySelectorAll<HTMLElement>(".srx-host__bar > i");
    expect([...fills].map((f) => f.style.width)).toEqual(["23%", "8%", "35%"]);
    expect(invoke).toHaveBeenCalledWith("host_sample");
  });

  it("hides the GPU item when it cannot be read and keeps the rest", async () => {
    invoke.mockResolvedValue({ ...full, gpuPercent: null });
    renderBar();
    await flush();
    expect(screen.getByRole("group").textContent).toBe("CPU 23%RAM 35%");
  });

  it("shows no group when sampling fails or reads nothing, and the bar stays", async () => {
    invoke.mockRejectedValue(new Error("boom"));
    renderBar();
    await flush();
    expect(screen.queryByRole("group")).toBeNull();
    expect(screen.getByRole("contentinfo").textContent).toBe("1 session");
    cleanup();
    invoke.mockResolvedValue({ cpuPercent: null, memoryPercent: null, gpuPercent: null });
    renderBar();
    await flush();
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("refreshes every 2 seconds", async () => {
    invoke.mockResolvedValue(full);
    renderBar();
    await flush();
    expect(invoke).toHaveBeenCalledTimes(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(invoke).toHaveBeenCalledTimes(2);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4000);
    });
    expect(invoke).toHaveBeenCalledTimes(4);
  });

  it("pauses while the window is hidden and reads again when it shows", async () => {
    invoke.mockResolvedValue(full);
    renderBar();
    await flush();
    act(() => setVisibility("hidden"));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(invoke).toHaveBeenCalledTimes(1);
    act(() => setVisibility("visible"));
    await flush();
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("stops polling when the bar goes away", async () => {
    invoke.mockResolvedValue(full);
    const view = renderBar();
    await flush();
    view.unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});
