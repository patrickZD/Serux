import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { MENUS, MenuBar } from "./MenuBar";
import { ResizeHandles } from "./ResizeHandles";
import { TitleBar } from "./TitleBar";
import type { WindowApi } from "./windowApi";
import { WindowControls } from "./WindowControls";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

/** A window the test can drive: what it was asked to do, and a way to resize it. */
function fakeWindow(maximized = false) {
  const resizeHandlers: Array<() => void> = [];
  const state = { maximized };
  const api: WindowApi = {
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {
      state.maximized = !state.maximized;
      resizeHandlers.forEach((h) => h());
    }),
    close: vi.fn(async () => {}),
    isMaximized: vi.fn(async () => state.maximized),
    onResized: vi.fn(async (h: () => void) => {
      resizeHandlers.push(h);
      return () => {};
    }),
    startDragging: vi.fn(async () => {}),
    startResizeDragging: vi.fn(async () => {}),
  };
  return { api, state, resize: () => resizeHandlers.forEach((h) => h()) };
}

describe("WindowControls", () => {
  it("has minimize, maximize and close, in that order, close last", () => {
    const w = fakeWindow();
    render(<WindowControls api={w.api} />);

    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));

    expect(names).toEqual(["Minimize", "Maximize", "Close window"]);
  });

  it("asks the window to do what each button says", async () => {
    const w = fakeWindow();
    render(<WindowControls api={w.api} />);

    fireEvent.click(screen.getByRole("button", { name: "Minimize" }));
    fireEvent.click(screen.getByRole("button", { name: "Maximize" }));
    fireEvent.click(screen.getByRole("button", { name: "Close window" }));

    expect(w.api.minimize).toHaveBeenCalledTimes(1);
    expect(w.api.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(w.api.close).toHaveBeenCalledTimes(1);
  });

  it("shows Restore once the window is maximized, from the window's own state", async () => {
    const w = fakeWindow(true);

    render(<WindowControls api={w.api} />);

    await waitFor(() => expect(screen.getByRole("button", { name: "Restore" })).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Maximize" })).toBeNull();
  });

  it("follows the window when it is resized by something else", async () => {
    const w = fakeWindow(false);
    render(<WindowControls api={w.api} />);
    await waitFor(() => expect(w.api.onResized).toHaveBeenCalled());

    w.state.maximized = true;
    act(() => w.resize());

    await waitFor(() => expect(screen.getByRole("button", { name: "Restore" })).toBeTruthy());
  });

  it("does not fail when the window cannot be asked, and stays usable", async () => {
    const w = fakeWindow();
    (w.api.isMaximized as ReturnType<typeof vi.fn>).mockRejectedValue(new Error("no window"));

    render(<WindowControls api={w.api} />);

    await waitFor(() => expect(w.api.isMaximized).toHaveBeenCalled());
    expect(screen.getByRole("button", { name: "Maximize" })).toBeTruthy();
  });

  it("stops listening when it goes away, even if the listener was not ready yet", async () => {
    const stop = vi.fn();
    let ready: (f: () => void) => void = () => {};
    const w = fakeWindow();
    w.api.onResized = vi.fn(() => new Promise<() => void>((r) => (ready = r)));

    const { unmount } = render(<WindowControls api={w.api} />);
    unmount();
    ready(stop);

    await waitFor(() => expect(stop).toHaveBeenCalledTimes(1));
  });

  it("ignores a late answer after it went away", async () => {
    const w = fakeWindow();
    let answer: (v: boolean) => void = () => {};
    w.api.isMaximized = vi.fn(() => new Promise<boolean>((r) => (answer = r)));
    const error = vi.spyOn(console, "error").mockImplementation(() => {});

    const { unmount } = render(<WindowControls api={w.api} />);
    unmount();
    await act(async () => answer(true));

    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });
});

describe("ResizeHandles", () => {
  it("has four edges and four corners, each starting the right resize", () => {
    const w = fakeWindow();
    render(<ResizeHandles api={w.api} />);

    const dirs = ["North", "South", "East", "West", "NorthWest", "NorthEast", "SouthWest", "SouthEast"];
    const handles = Array.from(document.querySelectorAll("[data-resize]"));
    expect(handles.map((h) => h.getAttribute("data-resize")).sort()).toEqual([...dirs].sort());

    for (const d of dirs) {
      fireEvent.mouseDown(document.querySelector(`[data-resize="${d}"]`) as Element, { button: 0 });
    }
    expect((w.api.startResizeDragging as ReturnType<typeof vi.fn>).mock.calls.map((c) => c[0]).sort()).toEqual(
      [...dirs].sort(),
    );
  });

  it("only starts on the primary button", () => {
    const w = fakeWindow();
    render(<ResizeHandles api={w.api} />);

    fireEvent.mouseDown(document.querySelector('[data-resize="East"]') as Element, { button: 2 });

    expect(w.api.startResizeDragging).not.toHaveBeenCalled();
  });

  it("sizes the hit areas as designed: edges 4 px, corners 8 by 8", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = (sel: string) => css.split("}").find((r) => r.includes(sel)) ?? "";

    expect(rule(".srx-rz--edge-n")).toMatch(/height:\s*4px/);
    expect(rule(".srx-rz--edge-s")).toMatch(/height:\s*4px/);
    expect(rule(".srx-rz--edge-e")).toMatch(/width:\s*4px/);
    expect(rule(".srx-rz--edge-w")).toMatch(/width:\s*4px/);
    expect(rule(".srx-rz--corner")).toMatch(/width:\s*8px/);
    expect(rule(".srx-rz--corner")).toMatch(/height:\s*8px/);
  });
});

describe("MenuBar (DESIGN.md 3.1.1)", () => {
  it.each([
    ["File", 2],
    ["Edit", 1],
    ["View", 3],
    ["Session", 2],
    ["Device", 0],
    ["Tools", 0],
    ["Help", 1],
  ])("groups the %s menu with %i separator(s), as prototype figure 3 does", (name, count) => {
    render(<MenuBar actions={{}} />);

    fireEvent.click(screen.getByRole("menuitem", { name }));

    expect(within(screen.getByRole("menu", { name })).queryAllByRole("separator")).toHaveLength(count);
  });

  it("keeps arrow-key movement on the items when separators sit between them", () => {
    render(<MenuBar actions={{ "file.settings": vi.fn() }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    const menu = screen.getByRole("menu", { name: "File" });

    fireEvent.keyDown(menu, { key: "ArrowDown" });

    expect(document.activeElement?.getAttribute("aria-label")).toBe("Settings…");
  });

  it("turns a menu title blue on hover, as the prototype does (.menubar .m:hover)", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.match(/\.srx-menu__title:hover[^{]*\{[^}]*\}/)?.[0] ?? "";

    expect(rule).toMatch(/color:\s*var\(--srx-accent-primary\)/);
  });

  it("marks an item that is a current state as checked, and only such items", () => {
    render(<MenuBar actions={{ "view.sidebar": vi.fn() }} checked={{ "view.sidebar": true, "view.text": false }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));

    const on = screen.getByRole("menuitemcheckbox", { name: "Device bar" });
    const off = screen.getByRole("menuitemcheckbox", { name: "Text view" });

    expect(on.getAttribute("aria-checked")).toBe("true");
    expect(off.getAttribute("aria-checked")).toBe("false");
    expect(screen.queryByRole("menuitemcheckbox", { name: "HEX view" })).toBeNull();
  });

  it("has the seven menus in order and none for AI or Skills", () => {
    render(<MenuBar actions={{}} />);

    const names = within(screen.getByRole("menubar"))
      .getAllByRole("menuitem")
      .map((b) => b.textContent);

    expect(names).toEqual(["File", "Edit", "View", "Session", "Device", "Tools", "Help"]);
    expect(MENUS.map((m) => m.id)).toEqual(["file", "edit", "view", "session", "device", "tools", "help"]);
  });

  it("opens a menu on click and lists its items", () => {
    render(<MenuBar actions={{}} />);

    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    const items = within(screen.getByRole("menu")).getAllByRole("menuitem");
    expect(items.map((i) => i.textContent)).toEqual([
      "New session",
      "Next tab",
      "Close tab",
    ]);
  });

  it("lists no grey placeholder in the Tools menu: an item with no feature is left out (T191)", () => {
    render(<MenuBar actions={{ "tools.palette": vi.fn() }} />);

    fireEvent.click(screen.getByRole("menuitem", { name: "Tools" }));

    const items = within(screen.getByRole("menu")).getAllByRole("menuitem");
    expect(items.map((i) => i.textContent)).toEqual(["Command palette"]);
    expect(items.every((i) => i.getAttribute("aria-disabled") !== "true")).toBe(true);
  });

  it("writes no menu label with an ellipsis (T191)", () => {
    render(<MenuBar actions={{}} />);

    for (const title of ["File", "Edit", "View", "Session", "Device", "Tools", "Help"]) {
      fireEvent.click(screen.getByRole("menuitem", { name: title }));
      const labels = within(screen.getByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent ?? "");
      expect(labels.filter((l) => /\.\.\.|…/.test(l))).toEqual([]);
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    }
  });

  it("runs the action of an item and closes the menu", () => {
    const run = vi.fn();
    render(<MenuBar actions={{ "session.new": run }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    fireEvent.click(screen.getByRole("menuitem", { name: "New session" }));

    expect(run).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("shows an item with no action as disabled, keeps its place, and does not run anything", () => {
    render(<MenuBar actions={{}} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));
    const before = within(screen.getByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent);

    const item = screen.getByRole("menuitem", { name: "Close tab" });
    fireEvent.click(item);

    expect(item.getAttribute("aria-disabled")).toBe("true");
    expect(screen.getByRole("menu")).toBeTruthy();
    expect(within(screen.getByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(before);
  });

  it("shows no shortcut it cannot honour yet", () => {
    render(<MenuBar actions={{}} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    expect(screen.getByRole("menu").textContent).not.toMatch(/Ctrl/);
  });

  it("switches menu on hover while one is open, and not while none is", () => {
    render(<MenuBar actions={{}} />);

    fireEvent.mouseEnter(screen.getByRole("menuitem", { name: "Edit" }));
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.mouseEnter(screen.getByRole("menuitem", { name: "Edit" }));

    expect(screen.getByRole("menu", { name: "Edit" })).toBeTruthy();
  });

  it("closes on Escape and gives the focus back to the menu title", () => {
    render(<MenuBar actions={{}} />);
    const title = screen.getByRole("menuitem", { name: "File" });
    fireEvent.click(title);

    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(title);
  });

  it("closes when the click lands outside", () => {
    render(
      <div>
        <MenuBar actions={{}} />
        <p>elsewhere</p>
      </div>,
    );
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));

    fireEvent.mouseDown(screen.getByText("elsewhere"));

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("moves between menus with the left and right keys, wrapping", () => {
    render(<MenuBar actions={{}} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));

    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowLeft" });
    expect(screen.getByRole("menu", { name: "Help" })).toBeTruthy();

    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowRight" });
    expect(screen.getByRole("menu", { name: "File" })).toBeTruthy();
  });

  it("moves between items with the up and down keys, and can land on a disabled one", () => {
    render(<MenuBar actions={{ "session.new": () => {} }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));
    const items = () => within(screen.getByRole("menu")).getAllByRole("menuitem");
    expect(document.activeElement).toBe(items()[0]);

    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
    expect(document.activeElement).toBe(items()[1]);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowUp" });
    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowUp" });

    expect(document.activeElement).toBe(items()[items().length - 1]);
    expect(items()[items().length - 1]?.getAttribute("aria-disabled")).toBe("true");
  });

  it("wraps from the last item to the first with the down key", () => {
    render(<MenuBar actions={{}} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Help" }));
    const items = () => within(screen.getByRole("menu")).getAllByRole("menuitem");

    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });

    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });

    expect(items()).toHaveLength(3);
    expect(document.activeElement).toBe(items()[0]);
  });

  it("lists the items of every menu in the order of DESIGN.md 3.1.1", () => {
    const want: Record<string, string[]> = {
      File: ["Export session log…", "Settings…", "Exit"],
      Edit: ["Copy", "Paste", "Find…"],
      View: ["Device bar", "AI sidebar", "Text view", "HEX view", "Encoding: UTF-8", "Encoding: GBK", "Show timestamps"],
      Device: ["New device", "Device manager"],
      Tools: ["Command palette"],
      Help: ["Keyboard shortcuts", "What's new", "About Serux"],
    };
    render(<MenuBar actions={{}} />);

    for (const [menu, names] of Object.entries(want)) {
      fireEvent.click(screen.getByRole("menuitem", { name: menu }));
      expect(within(screen.getByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(names);
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    }
  });

  it("runs the focused item on Enter", () => {
    const run = vi.fn();
    render(<MenuBar actions={{ "session.new": run }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    fireEvent.keyDown(screen.getByRole("menu"), { key: "Enter" });

    expect(run).toHaveBeenCalledTimes(1);
  });

  it("does not run a disabled item on Enter", () => {
    const run = vi.fn();
    render(<MenuBar actions={{ "session.new": run }} />);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));
    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });

    fireEvent.keyDown(screen.getByRole("menu"), { key: "Enter" });

    expect(run).not.toHaveBeenCalled();
  });

  it("opens the menu on a click on its title a second time closes it", () => {
    render(<MenuBar actions={{}} />);
    const title = screen.getByRole("menuitem", { name: "File" });

    fireEvent.click(title);
    fireEvent.click(title);

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("marks the title as having a popup and whether it is expanded", () => {
    render(<MenuBar actions={{}} />);
    const title = screen.getByRole("menuitem", { name: "File" });
    expect(title.getAttribute("aria-haspopup")).toBe("menu");
    expect(title.getAttribute("aria-expanded")).toBe("false");

    fireEvent.click(title);

    expect(title.getAttribute("aria-expanded")).toBe("true");
  });
});

describe("TitleBar (AC-42)", () => {
  const bar = (over = {}) => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{}} {...over} />);
    return w;
  };

  it("is in the order logo, menu, drag area, search, settings, divider, window buttons", () => {
    bar();

    const order = Array.from(document.querySelectorAll("[data-part]")).map((e) => e.getAttribute("data-part"));

    expect(order).toEqual(["logo", "menu", "drag", "search", "settings", "divider", "window"]);
  });

  it("colors only the tick of a checked menu item, not its text (S3)", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = (sel: string) => css.split("}").find((r) => r.includes(sel)) ?? "";

    expect(rule('.srx-menu__item[aria-checked="true"] {')).not.toMatch(/color:/);
    const tick = rule('.srx-menu__item[aria-checked="true"]::before');
    expect(tick).toMatch(/background:\s*var\(--srx-accent-primary\)/);
    expect(tick).toContain("var(--srx-tick-mask)");
  });

  it("keeps menu labels on one left edge and the shortcut at the end", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = (sel: string) => css.split("}").find((r) => r.includes(sel)) ?? "";
    const row = css.split("}").find((r) => r.includes(".srx-menu__item {") && r.includes("display: flex")) ?? "";

    // space-between puts a checked label in the shortcut column when the row has no key.
    expect(row).not.toMatch(/justify-content:\s*space-between/);
    expect(rule(".srx-menu__item::before")).toMatch(/width:\s*13px/);
    expect(rule(".srx-menu__key {")).toMatch(/margin-left:\s*auto/);
  });

  it("puts the close button last in the bar", () => {
    bar();

    const buttons = Array.from(document.querySelectorAll(".srx-titlebar button"));

    expect(buttons[buttons.length - 1]?.getAttribute("aria-label")).toBe("Close window");
  });

  it("leaves no space between the close button and the window edge", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.split("}").find((r) => /\.srx-titlebar\s*\{/.test(r)) ?? "";

    expect(rule).toMatch(/padding:\s*0\s*;|padding-right:\s*0\s*;/);
    const win = css.split("}").find((r) => /\.srx-winctl\s*\{/.test(r)) ?? "";
    expect(win).not.toMatch(/margin-right:\s*[1-9]/);
  });

  it("has no collapse button: the device bar collapses from its own title row, the menu and Ctrl+[ (S17)", () => {
    bar({ actions: { "view.sidebar": () => {}, "titlebar.collapse": () => {} } });

    expect(screen.queryByRole("button", { name: /device bar/i })).toBeNull();
    expect(document.querySelector('[data-part="collapse"]')).toBeNull();
  });

  it("shows search and settings as unavailable until they exist", () => {
    bar();

    for (const name of ["Search", "Settings"]) {
      const b = screen.getByRole("button", { name });
      expect((b as HTMLButtonElement).disabled).toBe(true);
      expect(b.getAttribute("title") ?? "").not.toMatch(/Ctrl/);
    }
  });

  it("shows a key beside a menu item, and says it to a screen reader as a shortcut", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "session.new": () => {} }} hints={{ "session.new": "Ctrl+T" }} />);

    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));
    const item = screen.getByRole("menuitem", { name: "New session" });

    expect(item.textContent).toContain("Ctrl+T");
    expect(item.getAttribute("aria-keyshortcuts")).toBe("Control+T");
  });

  it("shows no key beside an item that has none", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{}} hints={{ "session.new": "Ctrl+T" }} />);

    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    expect(screen.getByRole("menuitem", { name: "Close tab" }).querySelector("kbd")).toBeNull();
    expect(screen.getByRole("menuitem", { name: "Close tab" }).hasAttribute("aria-keyshortcuts")).toBe(false);
  });

  it("names the key in the settings button title", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "file.settings": () => {} }} hints={{ "file.settings": "Ctrl+," }} />);

    expect(screen.getByRole("button", { name: "Settings" }).getAttribute("title")).toBe("Settings (Ctrl+,)");
  });

  it("has no key in the title when the settings have none", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "file.settings": () => {} }} />);

    expect(screen.getByRole("button", { name: "Settings" }).hasAttribute("title")).toBe(false);
  });

  it("draws the app mark in front of the name, not a plain square", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{}} hints={{}} />);

    const logo = document.querySelector('[data-part="logo"]') as HTMLElement;

    expect(logo.querySelector("svg")).not.toBeNull();
    expect(logo.textContent).toContain("Serux");
  });

  it("shows the search as a field with its prompt text and the shortcut", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "tools.palette": vi.fn() }} hints={{ "tools.palette": "Ctrl+K" }} />);

    const search = screen.getByRole("button", { name: "Search" });

    expect(search.textContent).toContain("Search commands, devices, tags");
    expect(search.textContent).toContain("Ctrl+K");
  });

  it("turns the search button on when it is given something to do, and runs it", () => {
    const run = vi.fn();
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "tools.palette": run }} hints={{ "tools.palette": "Ctrl+K" }} />);

    const search = screen.getByRole("button", { name: "Search" }) as HTMLButtonElement;
    fireEvent.click(search);

    expect(search.disabled).toBe(false);
    expect(search.getAttribute("title")).toBe("Search (Ctrl+K)");
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("leaves the search button off until there is something for it to open", () => {
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{}} />);

    expect((screen.getByRole("button", { name: "Search" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("turns the settings button on when it is given something to do, and runs it", () => {
    const run = vi.fn();
    const w = fakeWindow();
    render(<TitleBar api={w.api} actions={{ "file.settings": run }} />);

    const gear = screen.getByRole("button", { name: "Settings" }) as HTMLButtonElement;
    fireEvent.click(gear);

    expect(gear.disabled).toBe(false);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("drags the window from the empty area, and maximizes on a double click", () => {
    const w = bar();
    const drag = document.querySelector('[data-part="drag"]') as Element;

    fireEvent.mouseDown(drag, { button: 0, detail: 1 });
    expect(w.api.startDragging).toHaveBeenCalledTimes(1);

    fireEvent.mouseDown(drag, { button: 0, detail: 2 });
    expect(w.api.toggleMaximize).toHaveBeenCalledTimes(1);
    // The second press of a double click must not also start a drag.
    expect(w.api.startDragging).toHaveBeenCalledTimes(1);
  });

  it("does not drag from the buttons or the menu", () => {
    const w = bar();

    fireEvent.mouseDown(screen.getByRole("menuitem", { name: "File" }), { button: 0 });
    fireEvent.mouseDown(screen.getByRole("button", { name: "Minimize" }), { button: 0 });

    expect(w.api.startDragging).not.toHaveBeenCalled();
  });

  it("does not drag on the secondary button", () => {
    const w = bar();

    fireEvent.mouseDown(document.querySelector('[data-part="drag"]') as Element, { button: 2 });

    expect(w.api.startDragging).not.toHaveBeenCalled();
  });
});

describe("window permission (DESIGN.md 3.1.4)", () => {
  const root = resolve(__dirname, "../../../src-tauri");
  const caps = JSON.parse(readFileSync(resolve(root, "capabilities/default.json"), "utf8")) as {
    permissions: string[];
  };
  const conf = JSON.parse(readFileSync(resolve(root, "tauri.conf.json"), "utf8")) as {
    app: { windows: Array<{ decorations?: boolean; minWidth?: number }> };
  };

  it("removes the system frame and keeps the minimum width", () => {
    expect(conf.app.windows[0]?.decorations).toBe(false);
    expect(conf.app.windows[0]?.minWidth).toBe(720);
  });

  it("grants only the window calls the bar makes, and no write beyond them", () => {
    expect([...caps.permissions].sort()).toEqual(
      [
        "core:window:allow-close",
        // Letting a held window close ends it (DESIGN.md 3.1.16).
        "core:window:allow-destroy",
        "core:window:allow-is-maximized",
        "core:window:allow-minimize",
        "core:window:allow-start-dragging",
        "core:window:allow-start-resize-dragging",
        "core:window:allow-toggle-maximize",
        "core:event:allow-listen",
        "core:event:allow-unlisten",
      ].sort(),
    );
  });
});
