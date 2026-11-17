import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { initI18n } from "./i18n";

// The xterm-backed view needs a real canvas; this test only checks which
// screen App shows, so the terminal is replaced by a marker.
vi.mock("./terminal/Terminal", () => ({
  TerminalView: () => <div data-testid="terminal-view" />,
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

  it("shows the terminal once the language is confirmed", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);

    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByTestId("terminal-view")).toBeTruthy());
  });

  it("goes straight to the terminal when a language was chosen before", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["en-US"] });

    render(<App />);

    expect(screen.getByTestId("terminal-view")).toBeTruthy();
  });
});
