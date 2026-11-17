import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { initI18n } from "./i18n";

// The xterm-backed view needs a real canvas; this test only checks which
// screen App shows, so the terminal is replaced by a marker.
vi.mock("./terminal/TerminalPanel", () => ({
  TerminalPanel: () => <div data-testid="terminal-view" />,
}));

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
});
