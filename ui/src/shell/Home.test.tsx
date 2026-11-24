import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Home } from "./Home";
import type { RecentSession } from "./Welcome";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const recent: RecentSession[] = [
  { id: "s-old", name: "thor-com", kind: "serial", usedAtMs: 1_000 },
  { id: "s-new", name: "n60-ssh", kind: "ssh", usedAtMs: 9_000 },
] as RecentSession[];

function homeProps(over: Partial<Parameters<typeof Home>[0]> = {}) {
  return {
    version: "0.1.0",
    recent,
    devices: [{ id: "d-thor", name: "Thor-A1" }],
    keys: { palette: "Ctrl+K", newSession: "Ctrl+T" },
    onSerial: vi.fn(),
    onSsh: vi.fn(),
    onLocal: vi.fn(),
    localAvailable: true,
    onOpenRecent: vi.fn(),
    onOpenDevice: vi.fn(),
    ...over,
  };
}

function setup(over: Partial<Parameters<typeof Home>[0]> = {}) {
  const props = homeProps(over);
  render(<Home {...props} />);
  return props;
}

const search = () => screen.getByRole("searchbox", { name: /Find a device/ });

describe("Home (DESIGN.md 3.1.11)", () => {
  it("draws the mark as a prompt and a cursor block inside a frame", () => {
    const { container } = render(<Home {...homeProps()} />);

    const mark = container.querySelector("svg.srx-home__mark");
    expect(mark?.getAttribute("aria-hidden")).toBe("true");
    expect(mark?.querySelector("path.srx-home__prompt")).not.toBeNull();
    expect(mark?.querySelector("rect.srx-home__cursor")).not.toBeNull();
    expect(mark?.querySelectorAll("rect.srx-home__frame, rect.srx-home__inner-frame")).toHaveLength(2);
  });

  it("names the app and its version", () => {
    setup();

    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Serux");
    expect(screen.getByText(/v0\.1\.0/)).toBeTruthy();
  });

  it("opens a local terminal from a third button (v0.2.5)", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));

    expect(p.onLocal).toHaveBeenCalledTimes(1);
  });

  it("disables that button and says why when no shell was found", () => {
    const p = setup({ localAvailable: false });

    const button = screen.getByRole("button", { name: /Open local terminal/ }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(button.getAttribute("title")).toBe("No shell was found on this computer");
    fireEvent.click(button);
    expect(p.onLocal).not.toHaveBeenCalled();
  });

  it("starts a serial or an SSH session from its two buttons", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    fireEvent.click(screen.getByRole("button", { name: "New SSH session" }));

    expect(p.onSerial).toHaveBeenCalledTimes(1);
    expect(p.onSsh).toHaveBeenCalledTimes(1);
  });

  it("lists recent sessions newest first and opens the one clicked", () => {
    const p = setup();

    const items = screen.getAllByRole("button").filter((b) => b.className.includes("srx-home__item"));
    expect(items.map((b) => b.querySelector(".srx-home__name")?.textContent)).toEqual(["n60-ssh", "thor-com"]);
    fireEvent.click(items[1] as HTMLElement);
    expect(p.onOpenRecent).toHaveBeenCalledWith("s-old");
  });

  it("says so when there is no recent session", () => {
    setup({ recent: [] });

    expect(screen.getByText("No session yet. Start one above.")).toBeTruthy();
  });

  it("finds devices and recent sessions by name, and opens the first on Enter", () => {
    const p = setup();

    fireEvent.change(search(), { target: { value: "thor" } });
    const found = screen.getByRole("region", { name: "Search results" });
    expect(found.textContent).toContain("Thor-A1");
    expect(found.textContent).toContain("thor-com");

    fireEvent.keyDown(search(), { key: "Enter" });
    const opened = vi.mocked(p.onOpenDevice).mock.calls.length + vi.mocked(p.onOpenRecent).mock.calls.length;
    expect(opened).toBe(1);
  });

  it("opens a device found by the search", () => {
    const p = setup();

    fireEvent.change(search(), { target: { value: "A1" } });
    fireEvent.click(screen.getByText("Thor-A1"));

    expect(p.onOpenDevice).toHaveBeenCalledWith("d-thor");
  });

  it("says when nothing matches, and Escape clears the search", () => {
    setup();

    fireEvent.change(search(), { target: { value: "zzz" } });
    expect(screen.getByText("No device or session matches.")).toBeTruthy();

    fireEvent.keyDown(search(), { key: "Escape" });
    expect((search() as HTMLInputElement).value).toBe("");
    expect(screen.getByText("Recent sessions")).toBeTruthy();
  });

  it("mentions only the keys that are bound", () => {
    setup({ keys: { palette: "Ctrl+K" } });

    expect(screen.getByText("Ctrl+K")).toBeTruthy();
    expect(screen.queryByText("Ctrl+T")).toBeNull();
  });

  it("shows names as text, never as markup (RL-15)", () => {
    const evil = '<img src=x onerror="alert(1)">';
    const { container } = render(
      <Home
        version="0.1.0"
        recent={[{ id: "x", name: evil, kind: "serial", usedAtMs: 1 } as RecentSession]}
        devices={[]}
        keys={{}}
        onSerial={vi.fn()}
        onSsh={vi.fn()}
        onLocal={vi.fn()}
        localAvailable
        onOpenRecent={vi.fn()}
        onOpenDevice={vi.fn()}
      />,
    );

    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain(evil);
  });
});
