import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { MENUS, MenuBar } from "./MenuBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const allActions = () => Object.fromEntries(MENUS.flatMap((m) => m.items).map((id) => [id, vi.fn()]));

const rows = (menu: HTMLElement) => [...menu.querySelectorAll<HTMLElement>(".srx-menu__item")];
const lit = (menu: HTMLElement) => rows(menu).filter((el) => el.hasAttribute("data-lit"));

function openMenu(name: string): HTMLElement {
  render(<MenuBar actions={allActions()} />);
  fireEvent.click(screen.getByRole("menuitem", { name }), { detail: 1 });
  return screen.getByRole("menu", { name });
}

// Reported three times: in File, "Export session log" and "Settings" were both lit. The first
// item takes focus when the menu opens, and `:focus` and `:hover` both painted the highlight.
describe("menu highlight: one item at a time", () => {
  it("lights nothing when a mouse click opens the menu", () => {
    const menu = openMenu("File");
    expect(lit(menu)).toHaveLength(0);
  });

  it("lights the first item when the keyboard opens the menu", () => {
    render(<MenuBar actions={allActions()} />);
    const title = screen.getByRole("menuitem", { name: "File" });
    fireEvent.click(title, { detail: 0 });
    expect(lit(screen.getByRole("menu", { name: "File" }))).toHaveLength(1);
  });

  it("moves with the pointer: hover A, then hover B", () => {
    const menu = openMenu("File");
    const [a, b] = rows(menu);
    fireEvent.mouseMove(a!);
    fireEvent.mouseMove(b!);
    expect(lit(menu)).toEqual([b]);
  });

  it("hover A, then focus B: only B is lit", () => {
    const menu = openMenu("File");
    const [a, b] = rows(menu);
    fireEvent.mouseMove(a!);
    act(() => (b as HTMLElement).focus());
    expect(lit(menu)).toEqual([b]);
  });

  it("moves with the arrow keys and leaves one item lit", () => {
    const menu = openMenu("File");
    const items = rows(menu);
    fireEvent.mouseMove(items[0]!);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(lit(menu)).toEqual([items[1]]);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(lit(menu)).toEqual([items[2]]);
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(lit(menu)).toEqual([items[1]]);
  });

  it("clears when the pointer leaves the menu", () => {
    const menu = openMenu("File");
    fireEvent.mouseMove(rows(menu)[1]!);
    fireEvent.mouseLeave(menu);
    expect(lit(menu)).toHaveLength(0);
  });

  it("holds at most one lit item in every menu, wherever the pointer and focus have been", () => {
    for (const m of MENUS) {
      cleanup();
      render(<MenuBar actions={allActions()} />);
      const title = screen.getByRole("menubar").querySelectorAll<HTMLElement>(".srx-menu__title")[MENUS.indexOf(m)]!;
      fireEvent.click(title, { detail: 1 });
      const menu = screen.getByRole("menu");
      const items = rows(menu);
      fireEvent.mouseMove(items[0]!);
      act(() => items[items.length - 1]!.focus());
      expect(lit(menu).length, m.id).toBeLessThanOrEqual(1);
    }
  });

  it("keeps the menu title open while an item is lit", () => {
    const menu = openMenu("File");
    fireEvent.mouseMove(rows(menu)[1]!);
    expect(screen.getByRole("menuitem", { name: "File" }).getAttribute("aria-expanded")).toBe("true");
  });
});

const css = readFileSync(resolve(__dirname, "shell.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const rules = (needle: string): string[] =>
  [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.includes(needle)).map((m) => m[1]!.trim() + " {" + m[2] + "}");

describe("menu highlight in the stylesheet", () => {
  it("paints the highlight from data-lit only, not from :hover or :focus", () => {
    const painted = rules(".srx-menubar .srx-menu__item").filter((r) => /background:\s*var\(--srx-hover-bg\)/.test(r));
    expect(painted.length).toBeGreaterThan(0);
    for (const r of painted) {
      expect(r).toMatch(/\[data-lit\]/);
      expect(r).not.toMatch(/:hover|:focus/);
    }
  });
  it("draws the keyboard focus ring only on the lit item", () => {
    const ring = rules(".srx-menubar .srx-menu__item").filter((r) => /outline:\s*var/.test(r));
    expect(ring.length).toBeGreaterThan(0);
    for (const r of ring) expect(r).toMatch(/\[data-lit\]/);
  });
  it("keeps the check mark in the accent and the item text in its own colour", () => {
    expect(css).toMatch(/\.srx-menu__item\[aria-checked="true"\]::before\s*\{[^}]*var\(--srx-accent-primary\)/);
  });
});
