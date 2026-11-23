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

const strip = (props: Partial<Parameters<typeof Toolstrip>[0]> = {}) => {
  const onSearch = vi.fn();
  render(<Toolstrip onNew={() => {}} onDevices={() => {}} onSearch={onSearch} {...props} />);
  return { onSearch };
};

describe("Toolstrip right side (prototype figure 5, DESIGN.md 3.7)", () => {
  it("says what is current once a connection tab is selected", () => {
    strip({ current: { device: "N60-A1D1", target: "COM5" } });

    expect(screen.getByText("Current: N60-A1D1 · COM5")).toBeTruthy();
    expect(screen.queryByText("Search sessions")).toBeNull();
  });

  it("offers the search while there is no tab", () => {
    strip();

    expect(screen.getByText("Search sessions")).toBeTruthy();
  });

  it("is still the way into the search: the name says so and a click opens it", () => {
    const { onSearch } = strip({ current: { device: "N60-A1D1", target: "COM5" } });

    fireEvent.click(screen.getByRole("button", { name: "Search sessions" }));

    expect(onSearch).toHaveBeenCalledTimes(1);
  });

  it("shows names as text, not as markup", () => {
    strip({ current: { device: "<img src=x onerror=alert(1)>", target: "root@10.0.0.1:22" } });

    expect(document.querySelector("img")).toBeNull();
    expect(screen.getByText("Current: <img src=x onerror=alert(1)> · root@10.0.0.1:22")).toBeTruthy();
  });
});
