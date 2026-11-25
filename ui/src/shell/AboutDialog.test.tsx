import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AboutDialog } from "./AboutDialog";

// Help, About (DESIGN.md 3.1.5): the product, its version and who made it.

const clipboard = vi.hoisted(() => ({ writeText: vi.fn(async () => undefined) }));

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  clipboard.writeText.mockReset();
  clipboard.writeText.mockResolvedValue(undefined);
  Object.defineProperty(globalThis.navigator, "clipboard", { value: clipboard, configurable: true });
});

afterEach(cleanup);

const setup = (onClose = vi.fn()) => {
  render(<AboutDialog version="0.2.5" onClose={onClose} />);
  return onClose;
};

describe("AboutDialog", () => {
  it("names the product, the version and the developer", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "About Serux" });
    expect(dialog.textContent).toContain("Serux");
    expect(dialog.textContent).toContain("Version 0.2.5");
    expect(dialog.textContent).toContain("Developer");
    expect(dialog.textContent).toContain("dzhang");
  });

  it("says what the app is", () => {
    setup();

    expect(screen.getByText(/serial and SSH terminal for FAEs/)).toBeTruthy();
  });

  it("draws the app icon beside the name", () => {
    setup();

    expect(screen.getByRole("dialog").querySelector("[data-app-mark]")).not.toBeNull();
  });

  it("copies the name and version, and nothing about this machine or its user", async () => {
    setup();

    fireEvent.click(screen.getByRole("button", { name: "Copy version info" }));

    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledWith("Serux 0.2.5"));
    expect(await screen.findByText("Copied")).toBeTruthy();
  });

  it("says so when the clipboard refuses, instead of doing nothing", async () => {
    clipboard.writeText.mockRejectedValue(new Error("denied"));
    setup();

    fireEvent.click(screen.getByRole("button", { name: "Copy version info" }));

    expect(await screen.findByText("Could not copy")).toBeTruthy();
  });

  it("closes with the Close button and with Escape", () => {
    const onClose = setup();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });

    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("starts with the focus on Close, so Enter or Space closes it", () => {
    setup();

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
  });
});
