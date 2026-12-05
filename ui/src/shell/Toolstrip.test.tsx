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

  // The permission mode is set in the AI panel only (maintainer 2026-12-05): the strip had a
  // second control for the same setting right above it.
  it("has no permission button, with or without a device", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    expect(screen.queryByRole("button", { name: /Permission/ })).toBeNull();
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
