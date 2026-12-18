import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { DeviceView, TagView } from "../device/api";
import { initI18n } from "../i18n";
import type { SessionView } from "./api";
import { DeviceBar, worstStatus } from "./DeviceBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const dev = (id: string, name: string, tags: string[] = []): DeviceView => ({
  id,
  name,
  modelNo: null,
  softwareVersion: null,
  tags,
});
const tag = (id: string, name: string): TagView => ({ id, name, color: 17, devicesUsing: 1 });
const conn = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

const DEVICES = [dev("n60", "N60-A1D1", ["t1"]), dev("t80", "T80-A3D1"), dev("idle", "Idle board")];
const TAGS = [tag("t1", "Acme")];

const setup = (over: Partial<Parameters<typeof DeviceBar>[0]> = {}) => {
  const props = {
    devices: DEVICES,
    tags: TAGS,
    connections: [
      conn(),
      conn({ connectionId: "ssh:n60", kind: "ssh", name: "n60-ssh", status: "reconnecting" }),
      conn({ connectionId: "com:t80", deviceId: "t80", name: "t80-com", status: "error" }),
    ],
    selectedConnectionId: null as string | null,
    collapsed: false,
    onToggle: vi.fn(),
    onSelectConnection: vi.fn(),
    onNewForDevice: vi.fn(),
    onOpenLast: vi.fn(),
    onConnectionSettings: vi.fn(),
    ...over,
  };
  render(<DeviceBar {...props} />);
  return props;
};

const row = (name: string) => screen.getByRole("listitem", { name });

describe("DeviceBar row actions", () => {
  // Maintainer 2026-12-13: the pencil beside the name added little, so it is gone. A device is
  // edited from the Devices window.
  it("has no edit button on a device row", () => {
    setup();
    for (const name of ["N60-A1D1", "T80-A3D1", "Idle board"]) {
      expect(within(row(name)).queryByRole("button", { name: /^Edit/ })).toBeNull();
    }
  });
});

describe("DeviceBar connection settings (F-SER-12, AC-233)", () => {
  it("opens the settings of a connection on a right click, and does not switch to it", () => {
    const props = setup();

    fireEvent.contextMenu(within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ }));

    expect(props.onConnectionSettings).toHaveBeenCalledWith("ssh:n60");
    expect(props.onSelectConnection).not.toHaveBeenCalled();
  });

  it("asks for the settings of the connection that was clicked, not the first one of the device", () => {
    const props = setup();

    fireEvent.contextMenu(within(row("N60-A1D1")).getByRole("button", { name: /n60-com/ }));

    expect(props.onConnectionSettings).toHaveBeenCalledWith("com:n60");
  });

  it("keeps the browser menu off the connection button", () => {
    setup();
    const button = within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ });

    const allowed = fireEvent.contextMenu(button);

    expect(allowed).toBe(false);
  });

  it("opens the settings from the keyboard with Shift+F10", () => {
    const props = setup();
    const button = within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ });

    fireEvent.keyDown(button, { key: "F10", shiftKey: true });

    expect(props.onConnectionSettings).toHaveBeenCalledWith("ssh:n60");
  });

  it("has no settings entry on a device with no open connection", () => {
    const props = setup();

    fireEvent.contextMenu(row("Idle board"));

    expect(props.onConnectionSettings).not.toHaveBeenCalled();
  });
});

describe("DeviceBar port names", () => {
  it("shows the port after a serial connection name and not after an SSH one", () => {
    setup();
    expect(screen.getByText("n60-com · COM5")).toBeTruthy();
    expect(screen.getByText("n60-ssh")).toBeTruthy();
  });
});

describe("worstStatus", () => {
  it("takes the worst state present, in the order error, reconnecting, connecting, disconnected, connected", () => {
    const order = ["connected", "disconnected", "connecting", "reconnecting", "error"] as const;
    for (let i = 1; i < order.length; i += 1) {
      expect(worstStatus([order[i - 1] as never, order[i] as never])).toBe(order[i]);
      expect(worstStatus([order[i] as never, order[i - 1] as never])).toBe(order[i]);
    }
  });

  it("is null when there is no connection", () => {
    expect(worstStatus([])).toBeNull();
  });
});

describe("DeviceBar list (DESIGN.md 3.1.6)", () => {
  it("lists every device, in the order of the catalog", () => {
    setup();

    const items = within(screen.getByRole("list", { name: "Device list" })).getAllByRole("listitem");

    expect(items.map((i) => i.getAttribute("aria-label"))).toEqual(["N60-A1D1", "T80-A3D1", "Idle board"]);
  });

  it("shows a device's customer tags as capsules", () => {
    setup();

    expect(within(row("N60-A1D1")).getByText("Acme")).toBeTruthy();
  });

  it("shows each open connection with its state and its type", () => {
    setup();

    const r = row("N60-A1D1");
    expect(within(r).getByRole("button", { name: /n60-com/ }).textContent).toContain("COM");
    expect(within(r).getByRole("button", { name: /n60-ssh/ }).textContent).toContain("SSH");
    expect(within(r).getByRole("img", { name: "Connected" })).toBeTruthy();
    expect(within(r).getByRole("img", { name: "Reconnecting" })).toBeTruthy();
  });

  it("names each connection and marks its type with an icon (DESIGN.md 3.1.14)", () => {
    setup();

    const r = row("N60-A1D1");
    const com = within(r).getByRole("button", { name: /n60-com/ });
    const ssh = within(r).getByRole("button", { name: /n60-ssh/ });
    expect(com.textContent).toContain("n60-com");
    expect(com.querySelector("[data-icon]")?.getAttribute("data-icon")).toBe("serial");
    expect(ssh.querySelector("[data-icon]")?.getAttribute("data-icon")).toBe("ssh");
  });

  it("joins the connections of one device on a single line with a middle dot (figure 5, .meta)", () => {
    setup();

    const line = row("N60-A1D1").querySelector(".srx-devbar__conns");
    expect(line?.querySelectorAll(".srx-devbar__sep")).toHaveLength(1);
    expect(line?.textContent).toContain("·");
  });

  it("gives a device with no open connection a grey dot before its offline text", () => {
    setup();

    const off = row("Idle board").querySelector(".srx-devbar__off");
    expect(off?.querySelector(".srx-dot--disconnected")).not.toBeNull();
    expect(off?.textContent).toContain("Offline");
  });

  it("says a device with no open connection is not connected", () => {
    setup();

    expect(within(row("Idle board")).getByText("Offline")).toBeTruthy();
    expect(within(row("N60-A1D1")).queryByText("Offline")).toBeNull();
  });

  it("says so when there are no devices", () => {
    setup({ devices: [], connections: [] });

    expect(screen.getByText("No devices yet")).toBeTruthy();
  });

  it("shows names and tags as text, never as markup (RL-15)", () => {
    setup({
      devices: [dev("x", "<img src=x onerror=alert(1)>", ["t2"])],
      tags: [tag("t2", "<b>t</b>")],
      connections: [],
    });

    expect(document.querySelector("img")).toBeNull();
    expect(document.querySelector("b")).toBeNull();
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
  });

  it("marks the device of the selected tab, and no other", () => {
    setup({ selectedConnectionId: "ssh:n60" });

    expect(row("N60-A1D1").getAttribute("aria-current")).toBe("true");
    expect(row("T80-A3D1").getAttribute("aria-current")).toBeNull();
  });

  it("marks no device when no tab is selected", () => {
    setup({ selectedConnectionId: null });

    expect(document.querySelector("[aria-current]")).toBeNull();
  });

  it("does not mark a device for a selected tab that belongs to none", () => {
    setup({ selectedConnectionId: "com:stray" });

    expect(document.querySelector("[aria-current]")).toBeNull();
  });
});

describe("DeviceBar double-click (F-SER-11)", () => {
  afterEach(() => vi.useRealTimers());

  const doubleClick = (button: HTMLElement) => {
    fireEvent.click(button);
    fireEvent.click(button);
    fireEvent.doubleClick(button);
  };

  it("opens the last serial connection of a device that has none open, and not the dialog", () => {
    vi.useFakeTimers();
    const p = setup();

    doubleClick(within(row("Idle board")).getByRole("button", { name: "Idle board" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).toHaveBeenCalledTimes(1);
    expect(p.onOpenLast).toHaveBeenCalledWith("idle");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("does the same from the dot of the collapsed bar", () => {
    vi.useFakeTimers();
    const p = setup({ collapsed: true });

    doubleClick(screen.getByRole("button", { name: "Idle board" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).toHaveBeenCalledWith("idle");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("only selects the connection for a device that already has one open", () => {
    vi.useFakeTimers();
    const p = setup();

    doubleClick(within(row("N60-A1D1")).getByRole("button", { name: "N60-A1D1" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).not.toHaveBeenCalled();
    expect(p.onNewForDevice).not.toHaveBeenCalled();
    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60");
  });

  it("still opens the dialog on a single click, after the time a second click would take", () => {
    vi.useFakeTimers();
    const p = setup();

    fireEvent.click(within(row("Idle board")).getByRole("button", { name: "Idle board" }));
    expect(p.onNewForDevice).not.toHaveBeenCalled();
    vi.advanceTimersByTime(500);

    expect(p.onNewForDevice).toHaveBeenCalledWith("idle");
    expect(p.onOpenLast).not.toHaveBeenCalled();
  });
});

describe("DeviceBar clicks", () => {
  it("goes to the first open connection of a device when its row is clicked", () => {
    const p = setup();

    fireEvent.click(within(row("N60-A1D1")).getByRole("button", { name: "N60-A1D1" }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("starts a new serial session for a device that has no connection", async () => {
    const p = setup();

    fireEvent.click(within(row("Idle board")).getByRole("button", { name: "Idle board" }));

    await waitFor(() => expect(p.onNewForDevice).toHaveBeenCalledWith("idle"));
    expect(p.onSelectConnection).not.toHaveBeenCalled();
  });

  it("goes to the very connection that was clicked", () => {
    const p = setup();

    fireEvent.click(within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("ssh:n60");
  });

  it("takes a click anywhere on the row, as figure 5's whole row is the target", () => {
    const p = setup();

    fireEvent.click(row("T80-A3D1"));

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:t80");
  });

  it("does not also run the row when a connection inside it is clicked", () => {
    const p = setup();

    fireEvent.click(within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ }));

    expect(p.onSelectConnection).toHaveBeenCalledTimes(1);
    expect(p.onSelectConnection).toHaveBeenCalledWith("ssh:n60");
  });

  it("lights a row under the pointer and the current one, as figure 5 does", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const hover = css.match(/\.srx-devbar__dev:not\(\[aria-current="true"\]\):hover\s*\{[^}]*\}/)?.[0] ?? "";
    expect(hover).toMatch(/background:\s*var\(--srx-hover-bg\)/);
    const rowRule = css.match(/\.srx-devbar__dev\s*\{[^}]*\}/)?.[0] ?? "";
    expect(rowRule).toMatch(/cursor:\s*pointer/);
  });

  it("lights the local terminal row that is shown, like a device row", () => {
    setup({
      connections: [conn({ connectionId: "pty:local-1", deviceId: undefined, kind: "local", name: "Local pwsh" })],
      selectedConnectionId: "pty:local-1",
    });

    const local = within(screen.getByRole("list", { name: "Local" })).getByRole("listitem");
    expect(local.getAttribute("aria-current")).toBe("true");
  });

  it("can be reached and used with the keyboard", () => {
    setup();

    const buttons = within(row("N60-A1D1")).getAllByRole("button");

    for (const b of buttons) {
      expect((b as HTMLButtonElement).tabIndex).toBeGreaterThanOrEqual(0);
      expect(b.tagName).toBe("BUTTON");
    }
  });
});

describe("DeviceBar collapsed (ADR-0028)", () => {
  it("shows an expand button and one dot per device, with no names or tags on screen", () => {
    setup({ collapsed: true });

    expect(screen.getByRole("button", { name: "Expand device bar" })).toBeTruthy();
    const dots = screen.getAllByTestId("rail-device");
    expect(dots).toHaveLength(3);
    expect(screen.queryByText("Acme")).toBeNull();
    expect(screen.queryByText("N60-A1D1")).toBeNull();
  });

  it("names each dot for a screen reader and in its title, and gives its first letter", () => {
    setup({ collapsed: true });

    const dot = screen.getByRole("button", { name: "N60-A1D1" });
    expect(dot.getAttribute("title")).toBe("N60-A1D1");
    expect(dot.textContent).toContain("N");
  });

  it("colours a dot by the worst state of its device", () => {
    setup({ collapsed: true });

    expect(screen.getByRole("button", { name: "N60-A1D1" }).getAttribute("data-status")).toBe("reconnecting");
    expect(screen.getByRole("button", { name: "T80-A3D1" }).getAttribute("data-status")).toBe("error");
    expect(screen.getByRole("button", { name: "Idle board" }).getAttribute("data-status")).toBe("none");
  });

  it("acts like the full row when a dot is clicked", async () => {
    const p = setup({ collapsed: true });

    fireEvent.click(screen.getByRole("button", { name: "T80-A3D1" }));
    fireEvent.click(screen.getByRole("button", { name: "Idle board" }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:t80");
    await waitFor(() => expect(p.onNewForDevice).toHaveBeenCalledWith("idle"));
  });

  it("marks the dot of the selected device", () => {
    setup({ collapsed: true, selectedConnectionId: "com:t80" });

    expect(screen.getByRole("button", { name: "T80-A3D1" }).getAttribute("aria-current")).toBe("true");
  });

  it("is 48 px wide", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.split("}").find((r) => r.includes(".srx-devbar--collapsed")) ?? "";

    expect(rule).toMatch(/width:\s*48px/);
  });
});

describe("DeviceBar toggle", () => {
  it("collapses with the button when it is open", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Collapse device bar" }));

    expect(p.onToggle).toHaveBeenCalledTimes(1);
  });

  it("expands with the button when it is collapsed", () => {
    const p = setup({ collapsed: true });

    fireEvent.click(screen.getByRole("button", { name: "Expand device bar" }));

    expect(p.onToggle).toHaveBeenCalledTimes(1);
  });

  it("tells a screen reader whether it is open", () => {
    setup();

    expect(screen.getByRole("button", { name: "Collapse device bar" }).getAttribute("aria-expanded")).toBe("true");
  });

  it("uses only theme variables for its colours (RL-19)", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rules = css.split("}").filter((r) => /\.srx-(devbar|rail)/.test(r));

    expect(rules.length).toBeGreaterThan(0);
    for (const rule of rules) {
      expect(rule).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgb\(|hsl\(/);
    }
  });
});

describe("DeviceBar rail letters", () => {
  it("takes the whole first character of a name, also one outside the basic plane", () => {
    setup({ devices: [dev("a", "\u{1D56C}board"), dev("b", "路由器")], connections: [], collapsed: true });

    const letters = screen.getAllByTestId("rail-device").map((b) => b.textContent);

    expect(letters).toEqual(["\u{1D56C}", "路"]);
  });

  it("upper-cases a Latin letter", () => {
    setup({ devices: [dev("a", "n60")], connections: [], collapsed: true });

    expect(screen.getByTestId("rail-device").textContent).toBe("N");
  });
});

describe("DeviceBar tag placement (ui-gaps S5)", () => {
  it("puts the name button and the tag capsules in one row container", () => {
    setup();
    const item = screen.getByRole("listitem", { name: "N60-A1D1" });
    const nameButton = within(item).getByRole("button", { name: "N60-A1D1" });
    const capsule = within(item).getByText("Acme");
    const row = nameButton.parentElement;
    expect(row).not.toBe(item);
    expect(row?.className).toContain("srx-devbar__title");
    expect(row?.contains(capsule)).toBe(true);
  });
});

// DESIGN.md 3.1.6 (2026-12-09): one row per device; modelNo tells same-name devices apart.
describe("DeviceBar one row per device", () => {
  it("draws a device with two customer tags as one row holding both pills", () => {
    setup({
      devices: [dev("a", "N100", ["t1", "t2"])],
      tags: [tag("t1", "Acme"), tag("t2", "Globex")],
      connections: [],
    });

    const items = within(screen.getByRole("list", { name: "Device list" })).getAllByRole("listitem");
    expect(items).toHaveLength(1);
    expect(within(items[0] as HTMLElement).getByText("Acme")).toBeTruthy();
    expect(within(items[0] as HTMLElement).getByText("Globex")).toBeTruthy();
    expect(screen.getAllByText("N100")).toHaveLength(1);
  });

  it("folds tags past the third into +N", () => {
    const four = ["t1", "t2", "t3", "t4"].map((id) => tag(id, `C-${id}`));
    setup({ devices: [dev("a", "N100", ["t1", "t2", "t3", "t4"])], tags: four, connections: [] });

    expect(screen.getByText("+1")).toBeTruthy();
    expect(screen.queryByText("C-t4")).toBeNull();
  });

  it("shows modelNo in muted text when it differs from the name", () => {
    setup({
      devices: [{ ...dev("a", "Bench 1", ["t1"]), modelNo: "N100 A1.2" }],
      connections: [],
    });

    const el = within(row("Bench 1")).getByText("N100 A1.2");
    expect(el.className).toContain("srx-devbar__model");
    expect(el.getAttribute("title")).toBe("N100 A1.2");
  });

  it("appends the hardware version to the model line (T190)", () => {
    setup({
      devices: [{ ...dev("a", "Bench 1", ["t1"]), modelNo: "N1100", hardwareVersion: "A2.2" }],
      connections: [],
    });

    const el = within(row("Bench 1")).getByText("N1100 A2.2");
    expect(el.className).toContain("srx-devbar__model");
    expect(el.getAttribute("title")).toBe("N1100 A2.2");
  });

  it("shows the hardware version alone when the model is the name or empty (T190)", () => {
    setup({
      devices: [
        { ...dev("a", "N1100"), modelNo: "N1100", hardwareVersion: "A2.2" },
        { ...dev("b", "Other"), hardwareVersion: "A1.0" },
      ],
      connections: [],
    });

    const lines = Array.from(document.querySelectorAll(".srx-devbar__model")).map((e) => e.textContent);
    expect(lines).toEqual(["A2.2", "A1.0"]);
  });

  it("hides modelNo when it equals the name or is empty", () => {
    setup({
      devices: [{ ...dev("a", "N100"), modelNo: "n100" }, dev("b", "Other")],
      connections: [],
    });

    expect(document.querySelector(".srx-devbar__model")).toBeNull();
  });

  it("keeps three devices all named N100 apart by customer and modelNo", () => {
    setup({
      devices: [
        { ...dev("a", "N100", ["t1"]), modelNo: "N100 A1.2" },
        { ...dev("b", "N100", ["t1"]), modelNo: "N100 A2.1" },
        { ...dev("c", "N100", ["t2"]), modelNo: "N100 A1.2" },
      ],
      tags: [tag("t1", "Acme"), tag("t2", "Globex")],
      connections: [],
    });

    const items = within(screen.getByRole("list", { name: "Device list" })).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items.map((i) => i.querySelector(".srx-devbar__model")?.textContent)).toEqual([
      "N100 A1.2",
      "N100 A2.1",
      "N100 A1.2",
    ]);
  });
});

// ADR-0049 D4: the device bar lists a local terminal in a group of its own, not under a device.
describe("DeviceBar local terminals", () => {
  const local = (over: Partial<SessionView> = {}): SessionView => ({
    connectionId: "pty:local-pwsh-1",
    kind: "local",
    name: "Local pwsh",
    status: "connected",
    reason: null,
    target: "pwsh.exe",
    ...over,
  });
  const group = () => screen.getByRole("list", { name: "Local" });

  it("has no Local group while no local terminal is open", () => {
    setup();
    expect(screen.queryByRole("list", { name: "Local" })).toBeNull();
  });

  it("lists each local terminal in one Local group, after the devices", () => {
    setup({
      connections: [conn(), local(), local({ connectionId: "pty:local-cmd-2", name: "Local cmd" })],
    });

    const items = within(group()).getAllByRole("button");
    expect(items.map((b) => b.getAttribute("aria-label"))).toEqual(["Local pwsh Local", "Local cmd Local"]);
    const nav = screen.getByRole("navigation", { name: "Device bar" });
    const lists = Array.from(nav.querySelectorAll("ul")).map((u) => u.getAttribute("aria-label"));
    expect(lists).toEqual(["Device list", "Local"]);
  });

  it("does not put a local terminal under any device", () => {
    setup({ connections: [conn(), local()] });

    expect(within(row("N60-A1D1")).queryByText("Local pwsh")).toBeNull();
    expect(within(row("T80-A3D1")).queryByText("Local pwsh")).toBeNull();
    expect(within(row("Idle board")).getByText("Offline")).toBeTruthy();
  });

  it("selects the terminal on a click", () => {
    const props = setup({ connections: [local()] });

    fireEvent.click(within(group()).getByRole("button", { name: /Local pwsh/ }));

    expect(props.onSelectConnection).toHaveBeenCalledWith("pty:local-pwsh-1");
  });

  it("shows its status dot and the local tab icon, and keeps the word Local for screen readers", () => {
    setup({ connections: [local({ status: "disconnected" })] });

    const button = within(group()).getByRole("button", { name: "Local pwsh Local" });
    expect(within(button).getByLabelText("Disconnected")).toBeTruthy();
    expect(button.querySelector("[data-icon='localTab']")).not.toBeNull();
  });

  it("marks the shown local terminal as current", () => {
    setup({ connections: [local()], selectedConnectionId: "pty:local-pwsh-1" });

    expect(within(group()).getByRole("button", { name: /Local pwsh/ }).getAttribute("aria-current")).toBe("true");
  });

  it("is listed even when there is no device at all", () => {
    setup({ devices: [], connections: [local()] });

    expect(screen.getByText("No devices yet")).toBeTruthy();
    expect(within(group()).getByRole("button", { name: /Local pwsh/ })).toBeTruthy();
  });

  it("is one dot on the collapsed rail, coloured by the worst state of the local terminals", () => {
    setup({
      collapsed: true,
      connections: [local(), local({ connectionId: "pty:local-cmd-2", name: "Local cmd", status: "error" })],
    });

    const dot = screen.getByTestId("rail-local");
    expect(dot.getAttribute("data-status")).toBe("error");
    expect(dot.getAttribute("aria-label")).toBe("Local");
  });

  it("has no dot on the collapsed rail without a local terminal", () => {
    setup({ collapsed: true });
    expect(screen.queryByTestId("rail-local")).toBeNull();
  });

  it("selects the first local terminal from the rail", () => {
    const props = setup({ collapsed: true, connections: [local(), local({ connectionId: "pty:local-cmd-2" })] });

    fireEvent.click(screen.getByTestId("rail-local"));

    expect(props.onSelectConnection).toHaveBeenCalledWith("pty:local-pwsh-1");
  });
});

describe("DeviceBar devices and topics switch", () => {
  const switcher = () => screen.getByRole("radiogroup", { name: "Devices or topics" });

  it("has a two-cell switch, Devices selected first", () => {
    setup();

    const tabs = within(switcher()).getAllByRole("radio");
    expect(tabs.map((t) => t.textContent)).toEqual(["Devices", "Topics"]);
    expect(tabs.map((t) => t.getAttribute("aria-checked"))).toEqual(["true", "false"]);
  });

  it("shows the grouping keys and the devices only under Devices", () => {
    setup();

    expect(screen.getByRole("group", { name: "Group devices" })).toBeTruthy();
    expect(screen.getAllByRole("listitem").length).toBeGreaterThan(0);
  });

  it("swaps the device list for a placeholder under Topics, and back", () => {
    setup();

    fireEvent.click(within(switcher()).getByRole("radio", { name: "Topics" }));

    expect(screen.getByText("Topics are planned for v0.6")).toBeTruthy();
    expect(screen.queryByRole("group", { name: "Group devices" })).toBeNull();
    expect(screen.queryByRole("listitem", { name: "N60-A1D1" })).toBeNull();
    fireEvent.click(within(switcher()).getByRole("radio", { name: "Devices" }));
    expect(screen.getByRole("listitem", { name: "N60-A1D1" })).toBeTruthy();
    expect(screen.queryByText("Topics are planned for v0.6")).toBeNull();
  });

  it("moves between the two cells with the arrow keys", () => {
    setup();
    const [devices, topics] = within(switcher()).getAllByRole("radio");

    fireEvent.keyDown(devices as HTMLElement, { key: "ArrowRight" });

    expect(topics?.getAttribute("aria-checked")).toBe("true");
    fireEvent.keyDown(topics as HTMLElement, { key: "ArrowLeft" });
    expect(devices?.getAttribute("aria-checked")).toBe("true");
  });

  it("hides the local terminals along with the devices under Topics", () => {
    setup({ connections: [conn({ connectionId: "pty:1", deviceId: undefined, kind: "local", name: "Local powershell" })] });
    expect(screen.getByRole("list", { name: "Local" })).toBeTruthy();

    fireEvent.click(within(switcher()).getByRole("radio", { name: "Topics" }));

    expect(screen.queryByRole("list", { name: "Local" })).toBeNull();
  });

  it("is not remembered: a new bar starts on Devices", () => {
    setup();
    fireEvent.click(within(switcher()).getByRole("radio", { name: "Topics" }));
    cleanup();

    setup();

    expect(within(switcher()).getByRole("radio", { name: "Devices" }).getAttribute("aria-checked")).toBe("true");
  });

  it("is not on the collapsed rail, and keeps the fold button", () => {
    setup({ collapsed: true });

    expect(screen.queryByRole("radiogroup", { name: "Devices or topics" })).toBeNull();
  });
});

describe("DeviceBar grouping (T190)", () => {
  const modelled = (id: string, name: string, modelNo: string | null, tags: string[] = [], sw: string | null = null): DeviceView => ({
    ...dev(id, name, tags),
    modelNo,
    softwareVersion: sw,
  });
  const MIXED = [
    modelled("a", "Board A", "N1100", ["t1"], "Jetpack 6.2.1"),
    modelled("b", "Board B", "AGX Orin", ["t1", "t2"]),
    modelled("c", "Board C", "N1100"),
  ];
  const TWO_TAGS = [tag("t1", "Acme"), tag("t2", "Globex")];
  const modes = () => screen.getByRole("group", { name: "Group devices" });
  const pick = (name: string) => fireEvent.click(within(modes()).getByRole("button", { name }));

  it("lists the devices flat until a grouping is chosen, with no group headers", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });

    expect(document.querySelectorAll(".srx-devbar__gh")).toHaveLength(0);
    expect(within(modes()).getByRole("button", { name: "Default" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getAllByRole("listitem")).toHaveLength(3);
  });

  it("groups by model, each group header naming its count", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });

    pick("Model");

    expect(screen.getByRole("button", { name: /N1100\s*2/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /AGX Orin\s*1/ })).toBeTruthy();
  });

  it("puts a device with two customer tags under both groups and does not repeat that tag on the row", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });

    pick("Customer");

    const acme = screen.getByRole("button", { name: /Acme/ }).closest("section") as HTMLElement;
    const globex = screen.getByRole("button", { name: /Globex/ }).closest("section") as HTMLElement;
    expect(within(acme).getByRole("listitem", { name: "Board B" })).toBeTruthy();
    expect(within(globex).getByRole("listitem", { name: "Board B" })).toBeTruthy();
    // In the Acme group the Acme capsule is the group itself; Globex still shows.
    const inAcme = within(acme).getByRole("listitem", { name: "Board B" });
    expect(within(inAcme).queryByText("Acme")).toBeNull();
    expect(within(inAcme).getByText("Globex")).toBeTruthy();
  });

  it("folds a group when its header is clicked and opens it again on the next click", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });
    pick("Model");
    const header = screen.getByRole("button", { name: /AGX Orin/ });
    expect(header.getAttribute("aria-expanded")).toBe("true");

    fireEvent.click(header);

    expect(header.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByRole("listitem", { name: "Board B" })).toBeNull();
    fireEvent.click(header);
    expect(screen.getByRole("listitem", { name: "Board B" })).toBeTruthy();
  });

  it("folds every group with one click and opens them all again", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });
    expect(screen.queryByRole("button", { name: "Fold all groups" })).toBeNull();

    pick("Model");
    const headers = () => document.querySelectorAll(".srx-devbar__gh");
    const expanded = () => [...headers()].map((h) => h.getAttribute("aria-expanded"));
    expect(expanded()).toEqual(["true", "true"]);

    fireEvent.click(screen.getByRole("button", { name: "Fold all groups" }));

    expect(expanded()).toEqual(["false", "false"]);
    expect(screen.queryByRole("listitem", { name: "Board A" })).toBeNull();
    const unfold = screen.getByRole("button", { name: "Unfold all groups" });
    fireEvent.click(unfold);
    expect(expanded()).toEqual(["true", "true"]);
    expect(screen.getByRole("listitem", { name: "Board A" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Fold all groups" })).toBeTruthy();
  });

  it("folds all when only some groups are folded, and forgets the folds on a mode switch", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });
    pick("Model");
    const expanded = () =>
      [...document.querySelectorAll(".srx-devbar__gh")].map((h) => h.getAttribute("aria-expanded"));
    fireEvent.click(screen.getByRole("button", { name: /AGX Orin/ }));

    fireEvent.click(screen.getByRole("button", { name: "Fold all groups" }));

    expect(expanded()).toEqual(["false", "false"]);
    fireEvent.click(screen.getByRole("button", { name: "Unfold all groups" }));
    expect(expanded()).toEqual(["true", "true"]);

    fireEvent.click(screen.getByRole("button", { name: /AGX Orin/ }));
    pick("Customer");
    // Acme, Globex and Other (Board C has no tag): all open again.
    expect(expanded()).toEqual(["true", "true", "true"]);
    expect(screen.getByRole("button", { name: "Fold all groups" })).toBeTruthy();
  });

  it("offers the software-version grouping only when some device has a version", () => {
    const { unmount } = render(<span />);
    unmount();
    setup({ devices: MIXED, tags: TWO_TAGS });
    expect(within(modes()).queryByRole("button", { name: "Version" })).toBeTruthy();
    cleanup();

    setup({ devices: [modelled("c", "Board C", "N1100")], tags: TWO_TAGS });
    expect(within(modes()).queryByRole("button", { name: "Version" })).toBeNull();
  });

  it("remembers the chosen grouping for the next start", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });

    pick("Model");
    cleanup();
    setup({ devices: MIXED, tags: TWO_TAGS });

    expect(within(modes()).getByRole("button", { name: "Model" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("falls back to no grouping when the remembered one is no longer offered", () => {
    localStorage.setItem("serux.layout.devbarGroup", "sw");

    setup({ devices: [modelled("c", "Board C", "N1100")], tags: TWO_TAGS });

    expect(within(modes()).getByRole("button", { name: "Default" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("drops the model line when grouping by model, as the group header already says it", () => {
    setup({ devices: [{ ...modelled("a", "Board A", "N1100"), hardwareVersion: "A2.2" }], tags: TWO_TAGS });
    expect(within(screen.getByRole("listitem", { name: "Board A" })).getByText("N1100 A2.2")).toBeTruthy();

    pick("Model");

    expect(within(screen.getByRole("listitem", { name: "Board A" })).queryByText(/N1100/)).toBeNull();
  });

  it("keeps the hardware version on the row when grouping by model, as it is not in the header", () => {
    setup({ devices: [{ ...modelled("a", "Board A", "N1100"), hardwareVersion: "A2.2" }], tags: TWO_TAGS });

    pick("Model");

    expect(within(screen.getByRole("listitem", { name: "Board A" })).getByText("A2.2")).toBeTruthy();
  });

  it("keeps the model line under the other groupings", () => {
    setup({ devices: MIXED, tags: TWO_TAGS });

    for (const name of ["Customer", "Version"]) {
      pick(name);
      expect(within(screen.getAllByRole("listitem", { name: "Board C" })[0] as HTMLElement).getByText("N1100")).toBeTruthy();
    }
  });

  it("still opens a device's connection from a row inside a group", () => {
    const props = setup({ devices: MIXED, tags: TWO_TAGS, connections: [conn({ deviceId: "a" })] });
    pick("Model");

    fireEvent.click(screen.getByRole("listitem", { name: "Board A" }));

    expect(props.onSelectConnection).toHaveBeenCalledWith("com:n60");
  });

  it("shows group names as text, never as markup (RL-15)", () => {
    setup({ devices: [modelled("a", "Board A", "<img src=x onerror=alert(1)>")], tags: TWO_TAGS });

    pick("Model");

    expect(document.querySelector("img")).toBeNull();
    expect(screen.getAllByText("<img src=x onerror=alert(1)>", { exact: false }).length).toBeGreaterThan(0);
  });

  it("is not shown on the collapsed rail", () => {
    setup({ devices: MIXED, tags: TWO_TAGS, collapsed: true });

    expect(screen.queryByRole("group", { name: "Group devices" })).toBeNull();
  });
});
