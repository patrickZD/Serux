import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Toolstrip } from "./Toolstrip";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("Toolstrip (AC-179, DESIGN.md 3.7)", () => {
  it("has the New session and Devices buttons and nothing else", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(names).toEqual(["New session", "Devices"]);
  });

  it("has no search field and no 'Current:' line (the tab already says it, DESIGN.md 3.1.15)", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    expect(screen.queryByText("Search sessions")).toBeNull();
    expect(screen.queryByText(/^Current:/)).toBeNull();
  });

  // Maintainer 2026-12-04: the permission button is shown only for a tab with a device. On the
  // welcome page and the home page it was greyed ("no device for the AI to act on"), which read as
  // a disabled control in the corner of a screen where nothing can be set; it is simply not drawn.
  it("has no permission button without a device", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} mode={null} onMode={() => {}} />);

    expect(screen.queryByRole("button", { name: /Permission mode/ })).toBeNull();
  });

  it("has no permission button when the app gives it no way to change one", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    expect(screen.queryByRole("button", { name: /Permission mode/ })).toBeNull();
  });

  it("shows the permission mode all the time and opens a list of the three modes with the current one ticked", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} mode="ask" onMode={() => {}} />);

    const button = screen.getByRole("button", { name: "Permission mode: ask" });
    expect(button.textContent).toContain("ask");
    fireEvent.click(button);

    const items = screen.getAllByRole("menuitemradio");
    expect(items.map((i) => i.textContent)).toEqual(["observe", "ask", "auto"]);
    expect(items.map((i) => i.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
  });

  it("draws the tick of the current mode as an icon in its own slot, as the mockup's `.mk` does", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} mode="ask" onMode={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Permission mode: ask" }));

    const items = screen.getAllByRole("menuitemradio");
    // Every row has the slot, so the names line up; only the current one has the icon in it.
    expect(items.map((i) => i.querySelector(".srx-menu__mk") !== null)).toEqual([true, true, true]);
    expect(items.map((i) => i.querySelector(".srx-menu__mk [data-icon='check']") !== null)).toEqual([false, true, false]);
  });

  it("sets the mode that was picked, closes the list, and ignores a pick of the current one", () => {
    const onMode = vi.fn();
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} mode="ask" onMode={onMode} />);

    fireEvent.click(screen.getByRole("button", { name: "Permission mode: ask" }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "ask" }));
    expect(onMode).not.toHaveBeenCalled();
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Permission mode: ask" }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "observe" }));
    expect(onMode).toHaveBeenCalledWith("observe");
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("closes the list on Escape", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} mode="auto" onMode={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "Permission mode: auto" }));
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("calls back for both buttons", () => {
    const onNew = vi.fn();
    const onDevices = vi.fn();
    render(<Toolstrip onNew={onNew} onDevices={onDevices} />);

    fireEvent.click(screen.getByRole("button", { name: "New session" }));
    fireEvent.click(screen.getByRole("button", { name: "Devices" }));

    expect(onNew).toHaveBeenCalledTimes(1);
    expect(onDevices).toHaveBeenCalledTimes(1);
  });
});
