import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { createRef } from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Toolstrip } from "./Toolstrip";
import { Welcome, type RecentSession } from "./Welcome";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const recent = (n: number, over: Partial<RecentSession> = {}): RecentSession => ({
  id: `s${n}`,
  kind: n % 2 === 0 ? "ssh" : "serial",
  name: `board-${n}`,
  usedAtMs: Date.UTC(2026, 10, 20, 8, n),
  ...over,
});

const setup = (over: Partial<Parameters<typeof Welcome>[0]> = {}) => {
  const props = {
    recent: [] as RecentSession[],
    error: null as string | null,
    onSerial: vi.fn(),
    onSsh: vi.fn(),
    onLocal: vi.fn(),
    localAvailable: true,
    onOpenRecent: vi.fn(),
    version: "0.2.0",
    ...over,
  };
  render(<Welcome {...props} />);
  return props;
};

describe("Welcome quick entries (DESIGN.md 3.7)", () => {
  it("has the serial and SSH entries and runs them", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    fireEvent.click(screen.getByRole("button", { name: "New SSH session" }));

    expect(p.onSerial).toHaveBeenCalledTimes(1);
    expect(p.onSsh).toHaveBeenCalledTimes(1);
  });

  it("opens a local terminal from its own entry, between SSH and resume (DESIGN.md 3.7, v0.2.5)", () => {
    const p = setup();

    const names = screen.getAllByRole("button").map((b) => b.textContent);
    expect(names.slice(0, 3)).toEqual(["New serial session", "New SSH session", "Open local terminal"]);
    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));

    expect(p.onLocal).toHaveBeenCalledTimes(1);
  });

  it("draws the local entry with the terminal icon", () => {
    setup();

    const icon = screen.getByRole("button", { name: "Open local terminal" }).querySelector("[data-icon]");
    expect(icon?.getAttribute("data-icon")).toBe("terminal");
  });

  it("disables the local entry and says why when no shell was found", () => {
    const p = setup({ localAvailable: false });

    const entry = screen.getByRole("button", { name: /Open local terminal/ }) as HTMLButtonElement;
    expect(entry.disabled).toBe(true);
    expect(entry.textContent).toContain("No shell was found on this computer");
    fireEvent.click(entry);
    expect(p.onLocal).not.toHaveBeenCalled();
  });

  it("offers to resume the last session by its name, and opens that one", () => {
    const p = setup({ recent: [recent(1), recent(2)] });

    // The card names the most recent session, so the person knows what it opens.
    fireEvent.click(screen.getByRole("button", { name: /Resume last session.*board-2/ }));

    expect(p.onOpenRecent).toHaveBeenCalledWith("s2");
  });

  it("shows the resume entry as unavailable when there is nothing to resume", () => {
    const p = setup();
    const card = screen.getByRole("button", { name: /Resume last session/ });

    expect((card as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(card);
    expect(p.onOpenRecent).not.toHaveBeenCalled();
  });

  it("keeps the entries when the list of open sessions could not be read", () => {
    const p = setup({ error: "could not list" });

    expect(screen.getByRole("alert").textContent).toContain("could not list");
    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    expect(p.onSerial).toHaveBeenCalled();
  });
});

describe("Welcome as the prototype draws it (figure 2)", () => {
  it("has a header with the app mark, the name, the version and one line of positioning", () => {
    setup();
    const title = screen.getByRole("heading", { level: 1 });

    expect(title.textContent).toContain("Serux");
    expect(title.textContent).toContain("v0.2.0");
    expect(screen.getByText("FAE AI workbench")).toBeTruthy();
    expect(document.querySelector(".srx-welcome__logo svg")).not.toBeNull();
  });

  it("gives every quick entry an icon above its name", () => {
    setup({ recent: [recent(1)] });

    for (const card of document.querySelectorAll(".srx-card")) {
      expect(card.querySelector(".srx-card__icon svg"), card.textContent ?? "").not.toBeNull();
    }
  });

  it("draws serial as the slotted host and SSH as the lock, as figure 2 does", () => {
    setup({ recent: [recent(1)] });

    const icons = [...document.querySelectorAll(".srx-card .srx-card__icon [data-icon]")].map((i) =>
      i.getAttribute("data-icon"),
    );
    expect(icons).toEqual(["deviceHost", "sshLock", "terminal", "restore"]);
  });

  it("keeps the four quick entries on one row instead of wrapping the fourth", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.match(/\.srx-welcome__cards\s*\{[^}]*\}/)?.[0] ?? "";
    expect(rule).toMatch(/grid-template-columns:\s*repeat\(4,\s*1fr\)/);
  });

  it("names what resume opens on a second line: the session, its type and when", () => {
    setup({ recent: [recent(1)] });
    const card = screen.getByRole("button", { name: /Resume last session/ });

    expect(card.querySelector(".srx-card__title")?.textContent).toBe("Resume last session");
    const detail = card.querySelector(".srx-card__desc")?.textContent ?? "";
    expect(detail).toContain("board-1");
    expect(detail).toContain("COM");
  });

  it("shows no second line on resume when there is nothing to resume", () => {
    setup();

    expect(document.querySelector(".srx-card__desc")).toBeNull();
  });

  it("puts an icon in front of each block heading", () => {
    setup();

    for (const h of document.querySelectorAll(".srx-welcome h2")) {
      expect(h.querySelector("svg"), h.textContent ?? "").not.toBeNull();
    }
  });

  it("draws the troubleshooting block greyed out, with a search field drawn but not usable", () => {
    setup();
    const block = document.querySelector(".srx-welcome__guide") as HTMLElement;

    expect(within(block).getByText("Search playbooks")).toBeTruthy();
    expect(block.querySelector("input")).toBeNull();
    expect(block.getAttribute("aria-disabled")).toBe("true");
  });
});

describe("Welcome recent sessions", () => {
  it("lists the newest first and at most five", () => {
    setup({ recent: [1, 2, 3, 4, 5, 6, 7].map((n) => recent(n)) });

    const list = screen.getByRole("list", { name: "Recent sessions" });
    const names = within(list)
      .getAllByRole("listitem")
      .map((li) => li.textContent ?? "");

    expect(names).toHaveLength(5);
    expect(names[0]).toContain("board-7");
    expect(names[4]).toContain("board-3");
  });

  it("tags each with its type, text and not colour alone", () => {
    setup({ recent: [recent(1), recent(2)] });

    const list = screen.getByRole("list", { name: "Recent sessions" });
    expect(within(list).getByText("COM")).toBeTruthy();
    expect(within(list).getByText("SSH")).toBeTruthy();
  });

  it("opens the one that was clicked", () => {
    const p = setup({ recent: [recent(1), recent(2), recent(3)] });

    fireEvent.click(screen.getByRole("button", { name: /board-1/ }));

    expect(p.onOpenRecent).toHaveBeenCalledWith("s1");
  });

  it("says nothing instead of an empty list when there are none", () => {
    setup();

    expect(screen.queryByRole("list", { name: "Recent sessions" })).toBeNull();
  });

  it("does not render a name as markup (RL-15)", () => {
    setup({ recent: [recent(1, { name: "<img src=x onerror=alert(1)>" })] });

    expect(document.querySelector("img")).toBeNull();
    expect(screen.getAllByText(/<img src=x/).length).toBeGreaterThan(0);
  });

  it("marks each type with its own colored badge, as figure 2 does", () => {
    setup({ recent: [recent(1), recent(2)] });

    const marks = within(screen.getByRole("list", { name: "Recent sessions" }))
      .getAllByText(/^(COM|SSH)$/)
      .map((m) => m.className);
    expect(marks).toEqual(["srx-recent__kind srx-recent__kind--ssh", "srx-recent__kind srx-recent__kind--serial"]);
  });

  it("opens the search from All sessions, and leaves the link out when there is nothing to open", () => {
    const onAllSessions = vi.fn();
    setup({ onAllSessions });
    fireEvent.click(screen.getByRole("button", { name: "All sessions →" }));
    expect(onAllSessions).toHaveBeenCalledTimes(1);

    cleanup();
    setup();
    expect(screen.queryByRole("button", { name: /All sessions/ })).toBeNull();
  });

  // AC-180, DESIGN.md 3.7 footer: "Skip this page at start-up" at the right end.
  it("has a skip checkbox in the footer that reports the new choice", () => {
    const onSkipWelcomeChange = vi.fn();
    setup({ skipWelcome: false, onSkipWelcomeChange });

    const box = screen.getByRole("checkbox", { name: "Skip this page at start-up" }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    fireEvent.click(box);

    expect(onSkipWelcomeChange).toHaveBeenCalledWith(true);
  });

  it("shows the checkbox ticked when the page is already skipped", () => {
    setup({ skipWelcome: true, onSkipWelcomeChange: vi.fn() });

    const box = screen.getByRole("checkbox", { name: "Skip this page at start-up" }) as HTMLInputElement;
    expect(box.checked).toBe(true);
  });

  it("leaves the checkbox out when nothing can store the choice", () => {
    setup();

    expect(screen.queryByRole("checkbox", { name: "Skip this page at start-up" })).toBeNull();
  });

  it("reserves the troubleshooting block as unavailable, with no entry in it", () => {
    setup();

    // AI shipped in v0.2; the playbooks themselves have not, so the mark no longer mentions AI.
    expect(screen.getByText("Not available yet")).toBeTruthy();
  });
});

describe("Toolstrip (DESIGN.md 3.7, AC-41)", () => {
  it("has exactly New session and Devices, and runs them", () => {
    const onNew = vi.fn();
    const onDevices = vi.fn();
    render(<Toolstrip onNew={onNew} onDevices={onDevices} />);

    const buttons = screen.getAllByRole("button");
    fireEvent.click(screen.getByRole("button", { name: "New session" }));
    fireEvent.click(screen.getByRole("button", { name: "Devices" }));

    expect(buttons).toHaveLength(2);
    expect(onNew).toHaveBeenCalledTimes(1);
    expect(onDevices).toHaveBeenCalledTimes(1);
  });

  it("hands the New session button to onNew and to the ref, for the type dialog (DESIGN.md 3.1.17)", () => {
    const onNew = vi.fn();
    const ref = createRef<HTMLButtonElement>();
    render(<Toolstrip onNew={onNew} newRef={ref} onDevices={() => {}} />);
    const button = screen.getByRole("button", { name: "New session" });

    fireEvent.click(button);

    expect(onNew).toHaveBeenCalledWith(button);
    expect(ref.current).toBe(button);
    expect(button.getAttribute("aria-haspopup")).toBe("dialog");
  });

  it("draws the prototype's own icons for New session and Devices", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    expect(screen.getByRole("button", { name: "New session" }).querySelector("svg")?.getAttribute("data-icon")).toBe(
      "newSession",
    );
    expect(screen.getByRole("button", { name: "Devices" }).querySelector("svg")?.getAttribute("data-icon")).toBe(
      "deviceHost",
    );
  });

  it("has no search field at the right end: the title bar search is the only entry (AC-179)", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    expect(screen.queryByRole("button", { name: "Search sessions" })).toBeNull();
  });

  it("stacks the icon over its label, as the prototype does", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.match(/\.srx-tool\s*\{[^}]*\}/)?.[0] ?? "";

    expect(rule).toMatch(/flex-direction:\s*column/);
    expect(rule).toMatch(/min-width:\s*68px/);
  });

  it("starts at the window edge, with no gap before the first button", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.match(/\.srx-toolstrip\s*\{[^}]*\}/)?.[0] ?? "";

    expect(rule).toMatch(/padding:\s*0;/);
  });

  it("lines the three quick cards up from the top, not the middle", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.match(/\.srx-card\s*\{[^}]*\}/)?.[0] ?? "";

    expect(rule).toMatch(/justify-content:\s*flex-start/);
  });

  it("keeps each button named when its text label is hidden", () => {
    render(<Toolstrip onNew={() => {}} onDevices={() => {}} />);

    for (const b of screen.getAllByRole("button")) {
      // The label is a span the stylesheet can hide; the name must not depend on it.
      expect(b.getAttribute("aria-label")).toBeTruthy();
      expect(b.querySelector(".srx-tool__label")).not.toBeNull();
      expect(b.querySelector("svg")).not.toBeNull();
    }
  });

  it("hides the labels below 1200 and keeps both buttons down to 720", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.split("}").find((r) => /@media\s*\(max-width:\s*1199px\)/.test(r)) ?? "";

    expect(rule).toContain(".srx-tool__label");
    expect(rule).toMatch(/display:\s*none/);
    // Nothing may hide a button itself at the smallest width.
    expect(css).not.toMatch(/@media[^{]*\{[^}]*\.srx-tool\s*\{[^}]*display:\s*none/);
  });
});

describe("recent sessions with one session name", () => {
  // Prove-It: a session that has both a serial and an SSH connection comes back once per
  // kind with the same session name, and React warned about two children with one key.
  it("draws both kinds without a duplicate-key warning", () => {
    const errors: string[] = [];
    vi.spyOn(console, "error").mockImplementation((...a) => void errors.push(a.map(String).join(" ")));

    setup({
      recent: [
        recent(1, { id: "20261215-115858-n1100-rom3s6", kind: "serial", name: "n1100" }),
        recent(2, { id: "20261215-115858-n1100-rom3s6", kind: "ssh", name: "n1100" }),
      ],
    });

    expect(errors.filter((e) => e.includes("same key"))).toEqual([]);
    vi.restoreAllMocks();
  });
});
