import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { CommandPalette, type PaletteDevice } from "./CommandPalette";
import type { PaletteConnection, PaletteRecent } from "./CommandPalette";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(cleanup);

const DEVICES: PaletteDevice[] = [
  { id: "n60", name: "N60", modelNo: "NX-60", tags: ["Acme", "Beta"] },
  { id: "thor", name: "Thor", modelNo: null, tags: ["Gamma"] },
  { id: "idle", name: "Idle board", modelNo: null, tags: [] },
];

const CONNECTIONS: PaletteConnection[] = [
  { connectionId: "com:n60-a", deviceId: "n60", name: "n60-a1d1-com", kind: "serial", deviceName: "N60" },
  { connectionId: "ssh:thor", deviceId: "thor", name: "thor-ssh", kind: "ssh", deviceName: "Thor" },
];

const RECENT: PaletteRecent[] = [
  { id: "20261120-n60-aaaaaa", deviceName: "N60", kind: "ssh" },
  { id: "20261119-thor-bbbbbb", deviceName: "Thor", kind: "serial" },
];

const setup = (over: Partial<Parameters<typeof CommandPalette>[0]> = {}) => {
  const props = {
    devices: DEVICES,
    connections: CONNECTIONS,
    recent: RECENT,
    onOpenRecent: vi.fn(),
    onCommand: vi.fn(),
    onSelectConnection: vi.fn(),
    onOpenDevice: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  render(<CommandPalette {...props} />);
  return props;
};

const box = () => screen.getByRole("combobox");
const options = () => within(screen.getByRole("listbox")).queryAllByRole("option");
const names = () => options().map((o) => o.getAttribute("data-entry"));
const type = (text: string) => fireEvent.change(box(), { target: { value: text } });
const key = (k: string, init: KeyboardEventInit = {}) => fireEvent.keyDown(box(), { key: k, ...init });

describe("CommandPalette shape (DESIGN.md 3.1.5)", () => {
  it("is a modal dialog with a search box that has the focus", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "Command palette" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(document.activeElement).toBe(box());
  });

  it("lists the commands and the open connections first, and no devices, before anything is typed", () => {
    setup();

    expect(names()).toEqual([
      "command:session.new-serial",
      "command:session.new-ssh",
      "command:session.new-local",
      "command:file.export",
      "command:file.settings",
      "command:device.manager",
      "command:view.ai-sidebar",
      "command:view.timeline",
      "command:ai.ask-selection",
      "command:ai.send-to-chat",
      "command:ai.stop",
      "command:help.whats-new",
      "connection:com:n60-a",
      "connection:ssh:thor",
      "recent:20261120-n60-aaaaaa",
      "recent:20261119-thor-bbbbbb",
    ]);
  });

  it("has no Skill, memory, model, hook or MCP entry, and the only AI entries are the four of T65", () => {
    setup();

    for (const word of ["a", "s", "m", "k", "i", "e"]) {
      type(word);
      for (const o of options()) {
        expect(o.textContent ?? "").not.toMatch(/skill|memory|model|hook|mcp/i);
      }
    }
    type("");
    const ai = options().filter((o) => (o.textContent ?? "").split(/[^A-Za-z]+/).includes("AI"));
    expect(ai.map((o) => o.getAttribute("data-entry"))).toEqual([
      "command:view.ai-sidebar",
      "command:ai.ask-selection",
      "command:ai.stop",
    ]);
    expect(names()).toContain("command:ai.send-to-chat");
  });

  it("finds the AI commands by what they do and runs them", () => {
    const p = setup();

    type("selected");
    expect(names().slice(0, 2).sort()).toEqual(["command:ai.ask-selection", "command:ai.send-to-chat"]);
    type("ask ai");
    expect(names()[0]).toBe("command:ai.ask-selection");
    key("Enter");
    expect(p.onCommand).toHaveBeenCalledWith("ai.ask-selection");

    type("stop");
    expect(names()[0]).toBe("command:ai.stop");
    type("sidebar");
    expect(names()[0]).toBe("command:view.ai-sidebar");
  });

  it("uses the combobox pattern: the box points at the highlighted option", () => {
    setup();

    const first = options()[0] as HTMLElement;
    expect(box().getAttribute("aria-controls")).toBe(screen.getByRole("listbox").id);
    expect(box().getAttribute("aria-expanded")).toBe("true");
    expect(box().getAttribute("aria-activedescendant")).toBe(first.id);
    expect(first.getAttribute("aria-selected")).toBe("true");
    expect(options()[1]?.getAttribute("aria-selected")).toBe("false");
  });

  it("shows a type beside each connection and device so two with one name can be told apart", () => {
    setup();
    type("thor");

    const text = options().map((o) => o.textContent ?? "");
    expect(text.some((x) => x.includes("thor-ssh") && x.includes("SSH"))).toBe(true);
    expect(text.some((x) => x.includes("Thor") && x.includes("Device"))).toBe(true);
  });
});

describe("CommandPalette search", () => {
  it("finds a device by its name", () => {
    setup();
    type("N60");

    expect(names()).toContain("device:n60");
  });

  it("finds a device by a customer tag and shows the tag", () => {
    setup();
    type("acme");

    expect(names()).toEqual(["device:n60"]);
    expect(options()[0]?.textContent).toContain("Acme");
  });

  it("says there are no results for a word that is nowhere, and offers nothing to run", () => {
    const p = setup();
    type("zzzzqq");

    expect(options()).toHaveLength(0);
    expect(screen.getByText("No results")).toBeTruthy();
    key("Enter");
    expect(p.onCommand).not.toHaveBeenCalled();
    expect(p.onClose).not.toHaveBeenCalled();
  });

  it("removes the no-results note when something matches again", () => {
    setup();
    type("zzzzqq");

    type("n60");

    expect(screen.queryByText("No results")).toBeNull();
  });

  it("starts at the first result again after each change of the text", () => {
    setup();
    key("ArrowDown");
    key("ArrowDown");

    type("n");

    expect(options()[0]?.getAttribute("aria-selected")).toBe("true");
  });

  it("shows device names and tags as text, never as markup (RL-15)", () => {
    setup({ devices: [{ id: "x", name: "<img src=x onerror=alert(1)>", modelNo: null, tags: ["<b>t</b>"] }] });
    type("img");

    expect(document.querySelector("img")).toBeNull();
    expect(document.querySelector("b")).toBeNull();
    // Matching is by characters in order, so a command may match too; the device
    // is there, and it is shown as the text it is.
    expect(names()).toContain("device:x");
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
  });

  it("works with no devices and no connections, showing only the commands", () => {
    setup({ devices: [], connections: [], recent: [] });

    expect(names()).toEqual([
      "command:session.new-serial",
      "command:session.new-ssh",
      "command:session.new-local",
      "command:file.export",
      "command:file.settings",
      "command:device.manager",
      "command:view.ai-sidebar",
      "command:view.timeline",
      "command:ai.ask-selection",
      "command:ai.send-to-chat",
      "command:ai.stop",
      "command:help.whats-new",
    ]);
  });
});

describe("CommandPalette running an entry", () => {
  it("runs a command on Enter and closes", () => {
    const p = setup();
    type("ssh");

    key("Enter");

    expect(p.onCommand).toHaveBeenCalledWith("session.new-ssh");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("jumps to an open connection on Enter", () => {
    const p = setup();
    type("n60-a1d1");

    key("Enter");

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60-a");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("goes to the first open connection of a device", () => {
    const p = setup();
    type("acme");

    key("Enter");

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60-a");
    expect(p.onOpenDevice).not.toHaveBeenCalled();
  });

  it("opens the device manager for a device with nothing open", () => {
    const p = setup();
    type("idle");

    key("Enter");

    expect(p.onOpenDevice).toHaveBeenCalledWith("idle");
    expect(p.onSelectConnection).not.toHaveBeenCalled();
  });

  it("runs the entry that was clicked", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("option", { name: /^Settings/ }));

    expect(p.onCommand).toHaveBeenCalledWith("file.settings");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("runs the local terminal command when it is clicked", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("option", { name: /^New local terminal/ }));

    expect(p.onCommand).toHaveBeenCalledWith("session.new-local");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("finds the local terminal command by typing a few letters of it", () => {
    const p = setup();
    type("local");

    key("Enter");

    expect(p.onCommand).toHaveBeenCalledWith("session.new-local");
  });

  it("runs the export command when it is clicked", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("option", { name: /^Export session log/ }));

    expect(p.onCommand).toHaveBeenCalledWith("file.export");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("does not run an entry on Enter while an input method is composing", () => {
    const p = setup();

    fireEvent.keyDown(box(), { key: "Enter", isComposing: true });

    expect(p.onCommand).not.toHaveBeenCalled();
    expect(p.onClose).not.toHaveBeenCalled();
  });
});

describe("CommandPalette keys", () => {
  const selected = () => options().findIndex((o) => o.getAttribute("aria-selected") === "true");

  it("moves the highlight down and up, wrapping at both ends", () => {
    setup();
    const last = options().length - 1;

    key("ArrowUp");
    expect(selected()).toBe(last);
    key("ArrowDown");
    expect(selected()).toBe(0);
    key("ArrowDown");
    expect(selected()).toBe(1);
  });

  it("keeps the arrow keys from moving the text cursor", () => {
    setup();

    expect(fireEvent.keyDown(box(), { key: "ArrowDown" })).toBe(false);
    expect(fireEvent.keyDown(box(), { key: "ArrowUp" })).toBe(false);
  });

  it("closes on Escape and does nothing else", () => {
    const p = setup();

    key("Escape");

    expect(p.onClose).toHaveBeenCalledTimes(1);
    expect(p.onCommand).not.toHaveBeenCalled();
  });

  it("closes when the dimmed area around it is clicked, not when the panel is", () => {
    const p = setup();

    fireEvent.mouseDown(screen.getByRole("dialog"));
    expect(p.onClose).not.toHaveBeenCalled();
    fireEvent.mouseDown(screen.getByTestId("palette-backdrop"));

    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("moves the highlight to what the mouse is over", () => {
    setup();

    fireEvent.mouseMove(options()[3] as HTMLElement);

    expect(selected()).toBe(3);
  });

  it("keeps the highlighted option in view", () => {
    setup();

    key("ArrowDown");

    expect(Element.prototype.scrollIntoView).toHaveBeenCalled();
  });

  it("keeps the focus in the box when Tab is pressed, since there is nothing else to reach", () => {
    setup();

    expect(fireEvent.keyDown(box(), { key: "Tab" })).toBe(false);
    expect(document.activeElement).toBe(box());
  });
});

describe("CommandPalette styling", () => {
  it("uses only theme variables for colors (RL-19)", () => {
    const css = readFileSync(resolve(__dirname, "palette.css"), "utf8");

    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgb\(|hsl\(/);
    expect(css).toMatch(/var\(--srx-/);
  });
});

describe("CommandPalette with no results", () => {
  it("does not fail on an arrow key when nothing matches, and keeps no highlight", () => {
    setup();
    type("zzzzqq");

    expect(() => {
      key("ArrowDown");
      key("ArrowUp");
    }).not.toThrow();

    expect(options()).toHaveLength(0);
    expect(box().hasAttribute("aria-activedescendant")).toBe(false);
  });

  it("highlights the first result again after the arrows were used with nothing to move to", () => {
    setup();
    type("zzzzqq");
    key("ArrowDown");

    type("n60");

    expect(options()[0]?.getAttribute("aria-selected")).toBe("true");
  });
});

describe("CommandPalette recent sessions", () => {
  it("shows what a recent entry will do: the device and the kind of session", () => {
    setup();

    const first = options().find((o) => o.getAttribute("data-entry") === "recent:20261120-n60-aaaaaa");
    expect(first?.textContent).toContain("N60");
    expect(first?.textContent).toContain("SSH");
    expect(first?.textContent).toContain("Recent");
  });

  it("opens a recent entry on Enter and closes", () => {
    const p = setup();
    type("thor com");
    const target = options().find((o) => o.getAttribute("data-entry")?.startsWith("recent:"));
    expect(target).toBeTruthy();

    key("Enter");

    // The best match for "thor com" is the recent Thor session: the kind is shown as COM.
    expect(names()[0]).toBe("recent:20261119-thor-bbbbbb");
    expect(p.onOpenRecent).toHaveBeenCalledWith("20261119-thor-bbbbbb");
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("opens a recent entry on click", () => {
    const p = setup();

    fireEvent.click(options().find((o) => o.getAttribute("data-entry") === "recent:20261120-n60-aaaaaa") as HTMLElement);

    expect(p.onOpenRecent).toHaveBeenCalledWith("20261120-n60-aaaaaa");
  });

  it("does not run the connection or device action for a recent entry", () => {
    const p = setup();
    type("n60");
    const at = names().indexOf("recent:20261120-n60-aaaaaa");
    for (let i = 0; i < at; i += 1) {
      key("ArrowDown");
    }

    key("Enter");

    expect(p.onSelectConnection).not.toHaveBeenCalled();
    expect(p.onOpenDevice).not.toHaveBeenCalled();
    expect(p.onOpenRecent).toHaveBeenCalledTimes(1);
  });

  it("works with no recent sessions", () => {
    setup({ recent: [] });

    expect(names().some((n) => n?.startsWith("recent:"))).toBe(false);
  });

  it("does not render a name as markup (RL-15)", () => {
    setup({ recent: [{ id: "x-aaaaaa", deviceName: "<img src=x onerror=alert(1)>", kind: "serial" }] });

    expect(document.querySelector("img")).toBeNull();
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
  });
});
