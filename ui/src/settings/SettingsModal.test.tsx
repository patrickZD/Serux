import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { DEFAULT_SETTINGS, type Settings } from "./api";
import { SettingsModal } from "./SettingsModal";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(cleanup);

const USAGE = {
  sessions: 3,
  bytes: 2048,
  expiredSessions: 1,
  expiredBytes: 10,
  conversations: 2,
  conversationBytes: 512,
  expiredConversations: 0,
  expiredConversationBytes: 0,
};

const KEYMAP = {
  bindings: [
    { command: "terminal.next_tab", keys: "Ctrl+Tab", when: "focus:app" as const, defaultKeys: "Ctrl+Tab" },
    { command: "session.new", keys: "Ctrl+T", when: "focus:app" as const, defaultKeys: "Ctrl+T" },
  ],
  problem: null as string | null,
  save: async () => {},
  reset: async () => {},
  pause: () => {},
};

const setup = (over: Partial<Settings> = {}, extra: Partial<Parameters<typeof SettingsModal>[0]> = {}) => {
  const props = {
    keymap: KEYMAP,
    availableCommands: new Set(["session.new"]),
    storage: {
      readUsage: vi.fn(async () => ({
        sessions: 0,
        bytes: 0,
        expiredSessions: 0,
        expiredBytes: 0,
        conversations: 0,
        conversationBytes: 0,
        expiredConversations: 0,
        expiredConversationBytes: 0,
      })),
      clean: vi.fn(async () => ({
        removed: 0,
        freedBytes: 0,
        failed: [],
        removedConversations: 0,
        freedConversationBytes: 0,
      })),
    },
    endpoints: {
      list: vi.fn(async () => ({ endpoints: [], default: null, problem: null })),
      save: vi.fn(),
      remove: vi.fn(),
      setDefault: vi.fn(),
      test: vi.fn(),
      efforts: vi.fn(async () => []),
    },
    search: {
      list: vi.fn(async () => ({ providers: [], allowedDomains: [], allowPrivateHosts: [], proxy: null, problem: null })),
      save: vi.fn(),
      remove: vi.fn(),
      setEnabled: vi.fn(),
      setDomains: vi.fn(),
      setPrivateHosts: vi.fn(),
      setProxy: async (p: string) => (p === "" ? null : p),
      test: vi.fn(),
    },
    rules: { list: vi.fn(async () => ({ rows: [], builtin: 0, problem: null })), remove: vi.fn() },
    updates: {
      api: {
        checkManual: vi.fn(async () => ({ status: "upToDate" as const })),
        clearSkip: vi.fn(async () => {}),
        status: vi.fn(async () => ({ skippedVersion: null, lastCheck: null })),
      },
      version: "0.3.1",
      onAvailable: vi.fn(),
    },
    settings: { ...DEFAULT_SETTINGS, language: "en" as const, theme: "dark" as const, ...over },
    problem: null as string | null,
    sessionsPath: "C:\\Users\\x\\.serux\\sessions",
    sessionsDir: { custom: false, pick: vi.fn(async () => null), choose: vi.fn(async () => {}) },
    onChange: vi.fn(async () => {}),
    onClose: vi.fn(),
    ...extra,
  };
  render(<SettingsModal {...props} />);
  return props;
};

describe("SettingsModal shape (DESIGN.md 4.13.1, mockup figure 6)", () => {
  it("is a modal dialog named Settings", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "Settings" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
  });

  it("lists the eight sections and none of the later ones", () => {
    setup();

    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    const names = within(nav)
      .getAllByRole("button")
      .map((b) => b.textContent);

    expect(names).toEqual([
      "Language and appearance",
      "Logs and storage",
      "Terminal",
      "Keyboard shortcuts",
      "Models",
      "Web search",
      "Rules",
      "Updates",
    ]);
    expect(document.body.textContent).not.toMatch(/skill|hook|mcp/i);
  });

  it("groups the list as the prototype does: General, AI, System, and no empty group", () => {
    setup();
    const nav = screen.getByRole("navigation", { name: "Settings sections" });

    const general = within(nav).getByRole("group", { name: "General" });
    const ai = within(nav).getByRole("group", { name: "AI" });
    const system = within(nav).getByRole("group", { name: "System" });

    expect(within(general).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Language and appearance",
      "Logs and storage",
      "Terminal",
      "Keyboard shortcuts",
    ]);
    expect(within(ai).getAllByRole("button").map((b) => b.textContent)).toEqual(["Models", "Web search", "Rules"]);
    expect(within(system).getAllByRole("button").map((b) => b.textContent)).toEqual(["Updates"]);
    expect(within(nav).getAllByRole("group")).toHaveLength(3);
  });

  it("lists the sections in the content pane in the same order as the list", () => {
    setup();

    const headings = [...document.querySelectorAll(".srx-set__main section > h3")].map((h) => h.textContent);

    expect(headings).toEqual([
      "Language and appearance",
      "Logs and storage",
      "Terminal",
      "Keyboard shortcuts",
      "Models",
      "Web search",
      "Rules",
      "Updates",
    ]);
  });

  it("moves to a section from the list and marks it", () => {
    setup();
    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    const main = document.querySelector<HTMLElement>(".srx-set__main");
    const scrollTo = vi.fn();
    Object.assign(main as HTMLElement, { scrollTo });

    fireEvent.click(within(nav).getByRole("button", { name: "Terminal" }));

    // Only the content pane scrolls. scrollIntoView would also scroll the
    // overflow-hidden card and cut off its header (and then every later click
    // on a section near the end did nothing).
    expect(scrollTo).toHaveBeenCalledTimes(1);
    expect(Element.prototype.scrollIntoView).not.toHaveBeenCalled();
    expect(within(nav).getByRole("button", { name: "Terminal" }).getAttribute("aria-current")).toBe("true");
    expect(within(nav).getByRole("button", { name: "Logs and storage" }).getAttribute("aria-current")).toBeNull();
  });

  it("sizes the select wrapper to the select, so the chevron sits against the box", () => {
    const css = readFileSync(resolve(__dirname, "settings.css"), "utf8");
    const rule = css.match(/\.srx-set \.srx-select\s*\{[^}]*\}/)?.[0] ?? "";

    expect(rule).toMatch(/display:\s*inline-block/);
  });

  it("keeps the header slim: 6px of padding above and below, and a close button of 24px", () => {
    const css = readFileSync(resolve(__dirname, "settings.css"), "utf8");
    const header = css.match(/\.srx-set__hd\s*\{[^}]*\}/)?.[0] ?? "";
    const close = css.match(/\.srx-set__x\s*\{[^}]*\}/)?.[0] ?? "";

    expect(header).toMatch(/padding:\s*6px 14px/);
    expect(close).toMatch(/width:\s*24px/);
    expect(close).toMatch(/height:\s*24px/);
  });

  it("draws the gear in front of the title, as figure 6 does", () => {
    setup();

    expect(document.querySelector(".srx-set__hd svg[data-icon='settings']")).not.toBeNull();
  });

  it("starts on the first section", () => {
    setup();

    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    expect(within(nav).getByRole("button", { name: "Language and appearance" }).getAttribute("aria-current")).toBe(
      "true",
    );
  });

  it("closes from the button and from Escape", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });

    expect(p.onClose).toHaveBeenCalledTimes(2);
  });

  it("puts the focus inside when it opens", () => {
    setup();

    expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
  });

  it("says why the file was not used, when it was not", () => {
    setup({}, { problem: "config.toml: broken" });

    expect(screen.getByRole("alert").textContent).toContain("config.toml: broken");
  });

  it("shows no notice when the file was fine", () => {
    setup();

    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows the shortcuts in its last section, from the key bindings it is given", () => {
    setup();

    const section = screen.getByRole("region", { name: "Keyboard shortcuts" });
    expect(within(section).getByText("Next tab")).toBeTruthy();
    expect(within(section).getByText("Ctrl+T")).toBeTruthy();
  });

  it("lets only the commands it was told are available be changed", () => {
    setup();

    const section = screen.getByRole("region", { name: "Keyboard shortcuts" });
    expect(within(section).getAllByRole("button", { name: /Change keys for/ })).toHaveLength(1);
    expect(within(section).getByRole("button", { name: "Change keys for New session" })).toBeTruthy();
  });
});

describe("SettingsModal language and appearance", () => {
  it("shows the saved language, theme and font size", () => {
    setup({ language: "zh", theme: "system", fontSize: 16 });

    expect((screen.getByLabelText("Interface language") as HTMLSelectElement).value).toBe("zh");
    expect((screen.getByLabelText("Theme") as HTMLSelectElement).value).toBe("system");
    expect((screen.getByLabelText("Font size") as HTMLInputElement).value).toBe("16");
    expect(screen.getByText("16px")).toBeTruthy();
  });

  it("offers the two languages and the three themes", () => {
    setup();

    const options = (label: string) =>
      within(screen.getByLabelText(label)).getAllByRole("option").map((o) => o.textContent);
    expect(options("Interface language")).toEqual(["中文", "English"]);
    expect(options("Theme")).toEqual(["Dark", "Light", "Follow system"]);
  });

  it("saves a language change at once", () => {
    const p = setup();

    fireEvent.change(screen.getByLabelText("Interface language"), { target: { value: "zh" } });

    expect(p.onChange).toHaveBeenCalledWith({ language: "zh" });
  });

  it("saves a theme change at once", () => {
    const p = setup();

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    expect(p.onChange).toHaveBeenCalledWith({ theme: "light" });
  });

  it("limits the font size to the range of the design", () => {
    setup();
    const slider = screen.getByLabelText("Font size") as HTMLInputElement;

    expect(slider.min).toBe("12");
    expect(slider.max).toBe("18");
    expect(slider.step).toBe("1");
  });

  it("shows the size while it is dragged, and saves it when it is let go", () => {
    const p = setup();
    const slider = screen.getByLabelText("Font size");

    fireEvent.change(slider, { target: { value: "17" } });
    expect(screen.getByText("17px")).toBeTruthy();
    expect(p.onChange).not.toHaveBeenCalled();
    fireEvent.pointerUp(slider);

    expect(p.onChange).toHaveBeenCalledWith({ fontSize: 17 });
  });

  it("saves a size set with the keyboard when the key is let go", () => {
    const p = setup();
    const slider = screen.getByLabelText("Font size");

    fireEvent.change(slider, { target: { value: "15" } });
    fireEvent.keyUp(slider, { key: "ArrowRight" });

    expect(p.onChange).toHaveBeenCalledWith({ fontSize: 15 });
  });

  it("does not save a size that did not change", () => {
    const p = setup();

    fireEvent.pointerUp(screen.getByLabelText("Font size"));

    expect(p.onChange).not.toHaveBeenCalled();
  });

  it("falls back to the language in use when none is saved yet", () => {
    setup({ language: null });

    expect((screen.getByLabelText("Interface language") as HTMLSelectElement).value).toBe("en");
  });
});

describe("SettingsModal logs and storage", () => {
  it("shows the folder as text that cannot be typed into, with a browse button", () => {
    setup();

    const path = screen.getByLabelText("Save location") as HTMLInputElement;
    expect(path.value).toBe("C:\\Users\\x\\.serux\\sessions");
    expect(path.readOnly).toBe(true);
    expect(screen.getByRole("button", { name: "Browse" })).toBeTruthy();
  });

  it("offers 7, 30 and 90 days and never, and saves the choice", () => {
    const p = setup();
    const select = screen.getByLabelText("Keep records for");

    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "7 days",
      "30 days",
      "90 days",
      "Never clean up",
    ]);
    fireEvent.change(select, { target: { value: "90d" } });

    expect(p.onChange).toHaveBeenCalledWith({ retention: "90d" });
  });

  it("offers the same four choices for the conversation history, and saves them on their own", () => {
    const p = setup({ conversationRetention: "30d" });
    const select = screen.getByLabelText("Keep conversation history for") as HTMLSelectElement;

    expect(select.value).toBe("30d");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "7 days",
      "30 days",
      "90 days",
      "Never clean up",
    ]);
    fireEvent.change(select, { target: { value: "7d" } });

    expect(p.onChange).toHaveBeenCalledWith({ conversationRetention: "7d" });
  });

  it("counts again when only the conversation retention is changed", async () => {
    const storage = { readUsage: vi.fn(async () => USAGE), clean: vi.fn() };
    const p = setup({}, { storage });
    await screen.findByText("2.0 KB");

    cleanup();
    render(<SettingsModal {...p} settings={{ ...p.settings, conversationRetention: "7d" }} storage={storage} />);

    await waitFor(() => expect(storage.readUsage).toHaveBeenCalledTimes(2));
  });

  it("shows what the records take and a clean-up, from the storage calls it is given", async () => {
    const storage = {
      readUsage: vi.fn(async () => USAGE),
      clean: vi.fn(async () => ({
        removed: 1,
        freedBytes: 10,
        failed: [],
        removedConversations: 0,
        freedConversationBytes: 0,
      })),
    };
    setup({}, { storage });

    expect(await screen.findByText("2.0 KB")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Clean up now" })).toBeTruthy();
  });

  it("tells the storage part the retention it has, so records kept for good say so", async () => {
    setup({ retention: "never", conversationRetention: "never" });

    expect(await screen.findByText("Records are kept for good, so there is nothing to clean up.")).toBeTruthy();
  });

  it("counts again with the new retention once it is changed", async () => {
    const storage = {
      readUsage: vi.fn(async () => USAGE),
      clean: vi.fn(),
    };
    const p = setup({ retention: "30d" }, { storage });
    await screen.findByText("2.0 KB");

    cleanup();
    render(<SettingsModal {...p} settings={{ ...p.settings, retention: "7d" }} storage={storage} />);

    await waitFor(() => expect(storage.readUsage).toHaveBeenCalledTimes(2));
  });
});

describe("SettingsModal close confirmation", () => {
  const check = () => screen.getByLabelText("Confirm before closing a running session") as HTMLInputElement;

  it("is in the Terminal section and shows the saved choice", () => {
    setup({ confirmClose: true });

    expect(check().checked).toBe(true);
    const terminal = screen.getByRole("heading", { name: "Terminal" }).closest("section");
    expect(terminal?.contains(check())).toBe(true);
  });

  it("saves turning it off", () => {
    const p = setup({ confirmClose: true });

    fireEvent.click(check());

    expect(p.onChange).toHaveBeenCalledWith({ confirmClose: false });
  });

  it("saves turning it back on", () => {
    const p = setup({ confirmClose: false });

    expect(check().checked).toBe(false);
    fireEvent.click(check());

    expect(p.onChange).toHaveBeenCalledWith({ confirmClose: true });
  });
});

describe("SettingsModal terminal", () => {
  const box = () => screen.getByLabelText("Scrollback lines") as HTMLInputElement;

  it("shows the saved number of lines", () => {
    setup({ scrollbackLines: 20000 });

    expect(box().value).toBe("20000");
  });

  it("saves a number in range when the field is left", () => {
    const p = setup();

    fireEvent.change(box(), { target: { value: "50000" } });
    fireEvent.blur(box());

    expect(p.onChange).toHaveBeenCalledWith({ scrollbackLines: 50000 });
  });

  it("saves on Enter", () => {
    const p = setup();

    fireEvent.change(box(), { target: { value: "2000" } });
    fireEvent.keyDown(box(), { key: "Enter" });

    expect(p.onChange).toHaveBeenCalledWith({ scrollbackLines: 2000 });
  });

  it("accepts the two ends of the range", () => {
    const p = setup();

    fireEvent.change(box(), { target: { value: "1000" } });
    fireEvent.blur(box());
    fireEvent.change(box(), { target: { value: "100000" } });
    fireEvent.blur(box());

    expect(p.onChange).toHaveBeenNthCalledWith(1, { scrollbackLines: 1000 });
    expect(p.onChange).toHaveBeenNthCalledWith(2, { scrollbackLines: 100000 });
  });

  it.each(["999", "100001", "abc", "12.5", "-5", "", "1e4"])("refuses %j with a message and saves nothing", (text) => {
    const p = setup();

    fireEvent.change(box(), { target: { value: text } });
    fireEvent.blur(box());

    expect(p.onChange).not.toHaveBeenCalled();
    expect(screen.getByText("Enter a whole number from 1000 to 100000.")).toBeTruthy();
    expect(box().getAttribute("aria-invalid")).toBe("true");
  });

  it("clears the message once the number is right", () => {
    setup();
    fireEvent.change(box(), { target: { value: "5" } });
    fireEvent.blur(box());

    fireEvent.change(box(), { target: { value: "5000" } });
    fireEvent.blur(box());

    expect(screen.queryByText("Enter a whole number from 1000 to 100000.")).toBeNull();
  });

  it("does not save a number that did not change", () => {
    const p = setup();

    fireEvent.blur(box());

    expect(p.onChange).not.toHaveBeenCalled();
  });
});

describe("SettingsModal when a save fails", () => {
  it("shows the reason", async () => {
    const onChange = vi.fn(async () => Promise.reject(new Error("could not read or save the settings")));
    setup({}, { onChange });

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not read or save the settings"));
  });

  it("puts the control back to the saved value", async () => {
    const onChange = vi.fn(async () => Promise.reject(new Error("nope")));
    setup({ theme: "dark" }, { onChange });

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect((screen.getByLabelText("Theme") as HTMLSelectElement).value).toBe("dark");
  });

  it("puts the slider and the number field back as well", async () => {
    const onChange = vi.fn(async () => Promise.reject(new Error("nope")));
    setup({ fontSize: 13, scrollbackLines: 10000 }, { onChange });
    const slider = screen.getByLabelText("Font size") as HTMLInputElement;
    fireEvent.change(slider, { target: { value: "18" } });
    fireEvent.pointerUp(slider);

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());

    expect(slider.value).toBe("13");
    expect(screen.getByText("13px")).toBeTruthy();
  });

  it("clears the reason when the next save works", async () => {
    const onChange = vi.fn().mockRejectedValueOnce(new Error("first fails")).mockResolvedValue(undefined);
    setup({}, { onChange });
    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });
    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "system" } });

    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("shows a reason as text, not markup (RL-15)", async () => {
    const onChange = vi.fn(async () => Promise.reject(new Error("<img src=x onerror=alert(1)>")));
    setup({}, { onChange });

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(document.querySelector("img")).toBeNull();
  });
});

describe("SettingsModal styling", () => {
  it("uses only theme variables for colors (RL-19)", () => {
    const css = readFileSync(resolve(__dirname, "settings.css"), "utf8");

    expect(css).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgb\(|hsl\(/);
    expect(css).toMatch(/var\(--srx-/);
  });
});

describe("SettingsModal gaps found by mutation", () => {
  it("refuses a decimal even when it is inside the range", () => {
    const p = setup();
    const box = screen.getByLabelText("Scrollback lines");

    fireEvent.change(box, { target: { value: "5000.5" } });
    fireEvent.blur(box);

    expect(p.onChange).not.toHaveBeenCalled();
    expect(box.getAttribute("aria-invalid")).toBe("true");
  });

  it("shows a failed save over the notice about the file, since it is the newer news", async () => {
    const onChange = vi.fn(async () => Promise.reject(new Error("save failed")));
    setup({}, { problem: "config.toml: broken", onChange });

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("save failed"));
    expect(screen.getByRole("alert").textContent).not.toContain("config.toml: broken");
  });
});

describe("SettingsModal skip welcome (AC-180)", () => {
  const check = () => screen.getByLabelText("Skip the welcome page at start-up") as HTMLInputElement;

  it("shows the stored choice and saves a change either way", () => {
    const off = setup({ skipWelcome: false });
    expect(check().checked).toBe(false);
    fireEvent.click(check());
    expect(off.onChange).toHaveBeenCalledWith({ skipWelcome: true });
    cleanup();

    const on = setup({ skipWelcome: true });
    expect(check().checked).toBe(true);
    fireEvent.click(check());
    expect(on.onChange).toHaveBeenCalledWith({ skipWelcome: false });
  });
});

describe("SettingsModal update check (ADR-0073, DESIGN.md 4.18.3)", () => {
  const check = () => screen.getByLabelText("Check for updates at start-up") as HTMLInputElement;

  it("is on by default in the Updates section and saves a change either way", () => {
    const on = setup();
    const updates = screen.getByRole("heading", { name: "Updates" }).closest("section");
    expect(updates?.contains(check())).toBe(true);
    expect(check().checked).toBe(true);
    fireEvent.click(check());
    expect(on.onChange).toHaveBeenCalledWith({ checkUpdatesOnStart: false });
    cleanup();

    const off = setup({ checkUpdatesOnStart: false });
    expect(check().checked).toBe(false);
    fireEvent.click(check());
    expect(off.onChange).toHaveBeenCalledWith({ checkUpdatesOnStart: true });
  });

  it("shows the current version and the manual check, without an update source or releases link", async () => {
    setup();
    const section = screen.getByRole("heading", { name: "Updates" }).closest("section") as HTMLElement;

    expect(section.textContent).toContain("Current version");
    expect(section.textContent).toContain("0.3.1");
    expect(section.textContent).not.toContain("github.com/patrickZD/Serux");
    expect(section.textContent).not.toContain("Update source");
    expect(section.textContent).not.toContain("Releases");

    fireEvent.click(within(section).getByRole("button", { name: "Check now" }));
    await waitFor(() => expect(section.textContent).toContain("Serux is up to date"));
  });

  it("shows the last failed check time and the skipped version with Show again", async () => {
    const at = Math.floor(new Date(2026, 11, 10, 9, 12).getTime() / 1000);
    const updates = {
      api: {
        checkManual: vi.fn(async () => ({ status: "upToDate" as const })),
        clearSkip: vi.fn(async () => {}),
        status: vi.fn(async () => ({ skippedVersion: "0.3.0", lastCheck: { ok: false, at } })),
      },
      version: "0.3.1",
      onAvailable: vi.fn(),
    };
    setup({}, { updates });
    const section = screen.getByRole("heading", { name: "Updates" }).closest("section") as HTMLElement;
    await waitFor(() => expect(section.textContent).toContain("Last check failed"));
    expect(section.textContent).toContain("2026-12-10 09:12");
    expect(section.textContent).toContain("0.3.0");

    fireEvent.click(within(section).getByRole("button", { name: "Show again" }));
    await waitFor(() => expect(updates.api.clearSkip).toHaveBeenCalled());
  });
});

describe("SettingsModal SSH password offer (ADR-0050)", () => {
  const check = () =>
    screen.getByLabelText("After an SSH password login, offer to save the password") as HTMLInputElement;

  it("is in the Terminal section and shows the saved choice", () => {
    setup({ offerSavePassword: true });

    expect(check().checked).toBe(true);
    const terminal = screen.getByRole("heading", { name: "Terminal" }).closest("section");
    expect(terminal?.contains(check())).toBe(true);
  });

  it("saves turning it off and back on", () => {
    const off = setup({ offerSavePassword: true });
    fireEvent.click(check());
    expect(off.onChange).toHaveBeenCalledWith({ offerSavePassword: false });
    cleanup();

    const on = setup({ offerSavePassword: false });
    expect(check().checked).toBe(false);
    fireEvent.click(check());
    expect(on.onChange).toHaveBeenCalledWith({ offerSavePassword: true });
  });
});
