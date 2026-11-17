import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { initI18n } from "./i18n";

// The xterm-backed view needs a real canvas; this test only checks which
// screen App shows, so the terminal is replaced by a marker.
vi.mock("./terminal/TerminalPanel", () => ({
  TerminalPanel: () => <div data-testid="terminal-view" />,
}));
vi.mock("./device/DevicePanel", () => ({
  DevicePanel: () => <div data-testid="device-panel" />,
}));
vi.mock("./shell/RecoveryNotice", () => ({ RecoveryNotice: () => null }));

describe("App", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
  });

  it("asks for a language on the first run, before showing the terminal", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    render(<App />);

    expect(screen.getByText("选择界面语言")).toBeTruthy();
    expect(screen.queryByTestId("terminal-view")).toBeNull();
  });

  it("asks for a theme after the language, still before the terminal", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);

    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
    expect(screen.queryByTestId("terminal-view")).toBeNull();
  });

  it("shows the terminal once language and theme are confirmed", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);

    fireEvent.click(screen.getByText("继续"));
    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByTestId("terminal-view")).toBeTruthy());
  });

  it("goes straight to the terminal when both were chosen before", async () => {
    localStorage.setItem("serux.language", "zh");
    localStorage.setItem("serux.theme", "dark");
    await initI18n({ navigatorLanguages: ["en-US"] });

    render(<App />);

    expect(screen.getByTestId("terminal-view")).toBeTruthy();
  });

  it("asks only for the theme when the language is already known", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["en-US"] });

    render(<App />);

    expect(screen.getByText("选择界面主题")).toBeTruthy();
  });

  describe("device panel entry", () => {
    beforeEach(async () => {
      localStorage.setItem("serux.language", "en");
      localStorage.setItem("serux.theme", "dark");
      await initI18n({ navigatorLanguages: ["en-US"] });
    });

    it("is closed to start with, and the terminal is showing", () => {
      render(<App />);

      expect(screen.getByTestId("terminal-view")).toBeTruthy();
      expect(screen.queryByTestId("device-panel")).toBeNull();
    });

    it("opens the device panel from a Devices button", () => {
      render(<App />);

      fireEvent.click(screen.getByRole("button", { name: "Devices" }));

      expect(screen.getByTestId("device-panel")).toBeTruthy();
    });

    it("keeps the terminal mounted underneath, so its session is not restarted", () => {
      render(<App />);
      const before = screen.getByTestId("terminal-view");

      fireEvent.click(screen.getByRole("button", { name: "Devices" }));

      expect(screen.getByTestId("terminal-view")).toBe(before);
    });

    it("closes the device panel again", () => {
      render(<App />);
      fireEvent.click(screen.getByRole("button", { name: "Devices" }));

      fireEvent.click(screen.getByRole("button", { name: "Close" }));

      expect(screen.queryByTestId("device-panel")).toBeNull();
    });
  });
});
