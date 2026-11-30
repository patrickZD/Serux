import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { PLATFORM_URL, PlatformHint } from "./PlatformHint";

// A pointer to a model service for a person who has none. Serux sends no request
// of its own: the click hands the address to the system browser (ADR-0047), and
// the address is Serux's own, so it opens without the "unknown source" question.

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

function setup() {
  const open = vi.fn((href: string) => {
    void href;
    return Promise.resolve();
  });
  render(<PlatformHint open={open} />);
  return { open };
}

describe("PlatformHint", () => {
  it("is a link, not a button, and carries no address of the page", () => {
    setup();
    const link = screen.getByRole("link");
    expect(link.getAttribute("href")).toBeNull();
    expect(link.getAttribute("title")).toBe(PLATFORM_URL);
  });

  it("opens the home page of the service on a click, with nothing added to the address", () => {
    const { open } = setup();
    fireEvent.click(screen.getByRole("link"));
    expect(open).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith("https://aicodewith.ai/zh");
  });

  it("opens on Enter and on Space, and not on any other key", () => {
    const { open } = setup();
    const link = screen.getByRole("link");
    fireEvent.keyDown(link, { key: "Tab" });
    expect(open).not.toHaveBeenCalled();
    fireEvent.keyDown(link, { key: "Enter" });
    fireEvent.keyDown(link, { key: " " });
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("asks nothing first, because the address is the app's own", () => {
    setup();
    fireEvent.click(screen.getByRole("link"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("says in one line that this is for a person without a model service", () => {
    setup();
    expect(screen.getByRole("link").textContent).toBe("No AI service? See AICodeWith");
  });

  it("says so when the system could not open it", async () => {
    const open = vi.fn(() => Promise.reject(new Error("refused")));
    render(<PlatformHint open={open} />);
    fireEvent.click(screen.getByRole("link"));
    expect(await screen.findByText("Could not open the link")).toBeTruthy();
  });
});
