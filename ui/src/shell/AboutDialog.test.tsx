import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AboutDialog } from "./AboutDialog";
import type { ManualCheck } from "./updateApi";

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

const setup = (onClose = vi.fn(), check: () => Promise<ManualCheck> = async () => ({ status: "upToDate" })) => {
  const onAvailable = vi.fn();
  render(<AboutDialog version="0.2.5" onClose={onClose} onCheckUpdate={check} onAvailable={onAvailable} />);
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

    // The same line as the welcome page (figure 2): a workbench, not only a terminal (2026-11-25).
    expect(screen.getByText("FAE AI workbench")).toBeTruthy();
  });

  // Maintainer 2026-11-25: laid out like Cursor's About. Icon, name and version
  // centered, no title bar, one main button, the close button in the corner.
  it("is laid out like Cursor's: the icon and the name centered, no title bar", () => {
    setup();
    const dialog = screen.getByRole("dialog", { name: "About Serux" });

    expect(dialog.querySelector("[data-app-mark]")).not.toBeNull();
    expect(screen.getByRole("heading", { level: 2, name: "Serux" })).toBeTruthy();
    expect(dialog.querySelector(".srx-nf__hd")).toBeNull();
    expect(dialog.classList.contains("srx-about")).toBe(true);
  });

  it("has Copy version info as the main button, Check for updates, and a close button with no text in the corner", () => {
    setup();

    const buttons = screen.getAllByRole("button");
    expect(buttons.map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
      "Close",
      "Copy version info",
      "Check for updates",
    ]);
    expect(screen.getByRole("button", { name: "Copy version info" }).classList.contains("srx-about__main")).toBe(true);
    expect(screen.getByRole("button", { name: "Close" }).textContent).toBe("");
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

describe("AboutDialog update check (ADR-0073 D4)", () => {
  it("says when Serux is up to date", async () => {
    setup(vi.fn(), async () => ({ status: "upToDate" }));

    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));

    expect(await screen.findByText("Serux is up to date")).toBeTruthy();
  });

  it("says when the check failed", async () => {
    setup(vi.fn(), async () => ({ status: "failed" }));

    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));

    expect(await screen.findByText("Could not check for updates")).toBeTruthy();
  });

  it("hands a found version to the window to open the update offer", async () => {
    const update = { version: "0.3.2", currentVersion: "0.2.5", date: "2026-12-09", notes: null };
    const onAvailable = vi.fn();
    render(
      <AboutDialog
        version="0.2.5"
        onClose={vi.fn()}
        onCheckUpdate={async () => ({ status: "available", update })}
        onAvailable={onAvailable}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));

    await waitFor(() => expect(onAvailable).toHaveBeenCalledWith(update));
  });
});
