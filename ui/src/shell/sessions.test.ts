import { describe, expect, it } from "vitest";

import type { SessionView } from "./api";
import {
  aiConnectionOpen,
  aiConversationKey,
  aiDeviceOf,
  closeTab,
  emptyShell,
  hasOpenConnection,
  moveTab,
  openTab,
  replaceTab,
  selectTab,
  setStatus,
  syncFrom,
  tabsOf,
  type ShellState,
} from "./sessions";

const view = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

const two = (): ShellState =>
  openTab(openTab(emptyShell(), view()), view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" }));

describe("openTab", () => {
  it("adds a tab and selects it", () => {
    const s = openTab(emptyShell(), view());

    expect(tabsOf(s).map((t) => t.connectionId)).toEqual(["com:n60-com"]);
    expect(s.selected).toBe("com:n60-com");
  });

  it("selects the newest tab, so the one just opened is the one shown", () => {
    expect(two().selected).toBe("ssh:n60-ssh");
  });

  it("keeps tabs in the order they were opened", () => {
    expect(tabsOf(two()).map((t) => t.connectionId)).toEqual(["com:n60-com", "ssh:n60-ssh"]);
  });

  it("does not add the same connection twice; it selects the one there", () => {
    const s = openTab(two(), view());

    expect(tabsOf(s)).toHaveLength(2);
    expect(s.selected).toBe("com:n60-com");
  });

  it("takes the new view of a connection that is opened again, and keeps its place", () => {
    const ended = setStatus(two(), "com:n60-com", "disconnected", "the port was unplugged");

    const s = openTab(ended, view({ status: "connected", reason: null }));

    expect(s.byId["com:n60-com"]?.status).toBe("connected");
    expect(s.byId["com:n60-com"]?.reason).toBeNull();
    expect(s.order).toEqual(["com:n60-com", "ssh:n60-ssh"]);
  });

  it("does not change the state it was given", () => {
    const before = emptyShell();

    openTab(before, view());

    expect(tabsOf(before)).toEqual([]);
  });
});

describe("moveTab (drag a tab, or Ctrl+Shift+arrow)", () => {
  const three = (): ShellState =>
    openTab(two(), view({ connectionId: "pty:local-pwsh-1", deviceId: undefined, kind: "local", name: "Local pwsh" }));
  const ids = (s: ShellState) => tabsOf(s).map((t) => t.connectionId);

  it("puts the tab at the new place and shifts the others", () => {
    expect(ids(moveTab(three(), "pty:local-pwsh-1", 0))).toEqual(["pty:local-pwsh-1", "com:n60-com", "ssh:n60-ssh"]);
    expect(ids(moveTab(three(), "com:n60-com", 2))).toEqual(["ssh:n60-ssh", "pty:local-pwsh-1", "com:n60-com"]);
  });

  it("keeps the selection on the same connection", () => {
    const s = selectTab(three(), "ssh:n60-ssh");
    expect(moveTab(s, "com:n60-com", 2).selected).toBe("ssh:n60-ssh");
  });

  it("clamps a place past either end and ignores an unknown tab", () => {
    expect(ids(moveTab(three(), "com:n60-com", 9))).toEqual(["ssh:n60-ssh", "pty:local-pwsh-1", "com:n60-com"]);
    expect(ids(moveTab(three(), "com:n60-com", -3))).toEqual(["com:n60-com", "ssh:n60-ssh", "pty:local-pwsh-1"]);
    const s = three();
    expect(moveTab(s, "com:nope", 0)).toBe(s);
  });

  it("returns the same state when the tab is already there", () => {
    const s = three();
    expect(moveTab(s, "ssh:n60-ssh", 1)).toBe(s);
  });
});

describe("selectTab", () => {
  it("selects an existing tab", () => {
    expect(selectTab(two(), "com:n60-com").selected).toBe("com:n60-com");
  });

  it("ignores a connection that has no tab, instead of selecting nothing", () => {
    expect(selectTab(two(), "com:gone").selected).toBe("ssh:n60-ssh");
  });
});

describe("closeTab", () => {
  it("removes the tab", () => {
    const s = closeTab(two(), "com:n60-com");

    expect(tabsOf(s).map((t) => t.connectionId)).toEqual(["ssh:n60-ssh"]);
  });

  it("selects the neighbour to the left when the selected one is closed", () => {
    const s = closeTab(openTab(two(), view({ connectionId: "com:third", name: "third" })), "com:third");

    expect(s.selected).toBe("ssh:n60-ssh");
  });

  it("selects the left neighbour, not simply the last tab, when a middle tab is closed", () => {
    // a, b, c with b shown. Closing b must land on a, its left neighbour.
    const three = openTab(two(), view({ connectionId: "com:c", name: "c" }));
    const onB = selectTab(three, "ssh:n60-ssh");

    const s = closeTab(onB, "ssh:n60-ssh");

    expect(s.selected).toBe("com:n60-com");
  });

  it("selects the next one when the first and selected one is closed", () => {
    const s = closeTab(selectTab(two(), "com:n60-com"), "com:n60-com");

    expect(s.selected).toBe("ssh:n60-ssh");
  });

  it("keeps the selection when a different tab is closed", () => {
    const s = closeTab(selectTab(two(), "com:n60-com"), "ssh:n60-ssh");

    expect(s.selected).toBe("com:n60-com");
  });

  it("has nothing selected after the last tab is closed, which is the welcome page", () => {
    const s = closeTab(closeTab(two(), "com:n60-com"), "ssh:n60-ssh");

    expect(s.selected).toBeNull();
    expect(tabsOf(s)).toEqual([]);
  });

  it("ignores a connection that has no tab", () => {
    expect(closeTab(two(), "com:gone")).toEqual(two());
  });
});

describe("setStatus", () => {
  it("changes the status and reason of one tab only", () => {
    const s = setStatus(two(), "ssh:n60-ssh", "disconnected", "the connection was closed");

    const [a, b] = tabsOf(s);
    expect(a?.status).toBe("connected");
    expect(b?.status).toBe("disconnected");
    expect(b?.reason).toBe("the connection was closed");
  });

  it("clears the reason when the status comes back to connected", () => {
    const down = setStatus(two(), "ssh:n60-ssh", "disconnected", "lost");

    const up = setStatus(down, "ssh:n60-ssh", "connected", null);

    expect(tabsOf(up)[1]?.reason).toBeNull();
  });

  it("ignores an event for a connection with no tab, so a late event cannot create one", () => {
    const s = setStatus(two(), "com:gone", "connected", null);

    expect(tabsOf(s)).toHaveLength(2);
    expect(s).toEqual(two());
    expect(s.byId["com:gone"]).toBeUndefined();
  });

  it("does not bring a closed tab back when its last status event arrives late", () => {
    const closed = closeTab(two(), "ssh:n60-ssh");

    const s = setStatus(closed, "ssh:n60-ssh", "disconnected", "late");

    expect(s).toEqual(closed);
    // If it were back, opening the same connection later would find it already
    // there and select a ghost instead of making a real tab.
    expect(openTab(s, view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", status: "connected" })).byId["ssh:n60-ssh"]?.status).toBe("connected");
  });

  it("does not change which tab is selected", () => {
    const s = setStatus(selectTab(two(), "com:n60-com"), "ssh:n60-ssh", "error", "x");

    expect(s.selected).toBe("com:n60-com");
  });
});

describe("syncFrom (a window that has just loaded)", () => {
  it("builds the tabs from what the backend says is open, in connection-id order", () => {
    const s = syncFrom(emptyShell(), [
      view({ connectionId: "ssh:b", name: "b", kind: "ssh" }),
      view({ connectionId: "com:a", name: "a" }),
    ]);

    expect(tabsOf(s).map((t) => t.connectionId)).toEqual(["ssh:b", "com:a"]);
  });

  it("selects the first tab when there was no selection", () => {
    const s = syncFrom(emptyShell(), [view()]);

    expect(s.selected).toBe("com:n60-com");
  });

  it("keeps the selection if that connection is still open", () => {
    const start = selectTab(two(), "com:n60-com");

    const s = syncFrom(start, [view(), view({ connectionId: "ssh:n60-ssh", kind: "ssh" })]);

    expect(s.selected).toBe("com:n60-com");
  });

  it("keeps the selection on the second tab when both are still open", () => {
    // The selection is the one the person chose, not just the first tab.
    const start = selectTab(two(), "ssh:n60-ssh");

    const s = syncFrom(start, [
      view(),
      view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" }),
    ]);

    expect(s.selected).toBe("ssh:n60-ssh");
  });

  it("follows the backend's order even when the window remembered a different one", () => {
    // The window opened ssh first, then com. The backend lists by connection id.
    const remembered = openTab(
      openTab(emptyShell(), view({ connectionId: "ssh:z", kind: "ssh", name: "z" })),
      view({ connectionId: "com:a", name: "a" }),
    );

    const s = syncFrom(remembered, [
      view({ connectionId: "com:a", name: "a" }),
      view({ connectionId: "ssh:z", kind: "ssh", name: "z" }),
    ]);

    expect(tabsOf(s).map((t) => t.connectionId)).toEqual(["com:a", "ssh:z"]);
  });

  it("drops a tab the backend no longer has, and moves the selection off it", () => {
    const s = syncFrom(two(), [view()]);

    expect(tabsOf(s).map((t) => t.connectionId)).toEqual(["com:n60-com"]);
    expect(s.selected).toBe("com:n60-com");
  });

  it("takes the status and reason from the backend, not from what the window remembered", () => {
    const s = syncFrom(
      two(),
      [view({ status: "reconnecting", reason: "the port was unplugged" })],
    );

    expect(tabsOf(s)[0]?.status).toBe("reconnecting");
    expect(tabsOf(s)[0]?.reason).toBe("the port was unplugged");
  });

  it("is empty with nothing open, so the welcome page shows", () => {
    const s = syncFrom(two(), []);

    expect(tabsOf(s)).toEqual([]);
    expect(s.selected).toBeNull();
  });
});

describe("hasOpenConnection", () => {
  it("is false with no tab", () => {
    expect(hasOpenConnection(tabsOf(emptyShell()))).toBe(false);
  });

  it("counts a connected, connecting or reconnecting tab", () => {
    for (const status of ["connected", "connecting", "reconnecting"] as const) {
      expect(hasOpenConnection(tabsOf(openTab(emptyShell(), view({ status }))))).toBe(true);
    }
  });

  it("does not count a tab whose connection is gone, which stays open for the person to read", () => {
    for (const status of ["disconnected", "error"] as const) {
      expect(hasOpenConnection(tabsOf(openTab(emptyShell(), view({ status }))))).toBe(false);
    }
  });

  it("is true as soon as one of several tabs is alive", () => {
    const s = openTab(openTab(emptyShell(), view({ status: "error" })), view({ connectionId: "b", status: "connected" }));
    expect(hasOpenConnection(tabsOf(s))).toBe(true);
  });
});

// ADR-0049 D4: a local terminal belongs to no device.
const local = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "pty:local-pwsh-1",
  kind: "local",
  name: "Local pwsh",
  status: "connected",
  reason: null,
  target: "pwsh.exe",
  ...over,
});

describe("a local terminal tab", () => {
  it("is not an open device connection, whatever its status", () => {
    for (const status of ["connected", "connecting", "reconnecting", "disconnected", "error"] as const) {
      expect(hasOpenConnection(tabsOf(openTab(emptyShell(), local({ status }))))).toBe(false);
    }
  });

  it("does not hide a device connection that is open next to it", () => {
    const s = openTab(openTab(emptyShell(), view()), local());
    expect(hasOpenConnection(tabsOf(s))).toBe(true);
  });

  it("does not take the selection from a device tab (ADR-0071, 2026-12-18)", () => {
    const opened = openTab(openTab(emptyShell(), view()), local());

    expect(opened.selected).toBe("com:n60-com");
    expect(tabsOf(opened).map((t) => t.connectionId)).toEqual(["com:n60-com", "pty:local-pwsh-1"]);
  });

  it("leaves no selection when it is the only tab, and closing it changes nothing", () => {
    const opened = openTab(emptyShell(), local());

    expect(opened.selected).toBeNull();
    expect(closeTab(opened, "pty:local-pwsh-1").selected).toBeNull();
  });

  it("is skipped when the selected device tab closes", () => {
    const s = openTab(openTab(openTab(emptyShell(), view()), local()), view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" }));

    expect(closeTab(selectTab(s, "com:n60-com"), "com:n60-com").selected).toBe("ssh:n60-ssh");
    expect(closeTab(selectTab(s, "ssh:n60-ssh"), "ssh:n60-ssh").selected).toBe("com:n60-com");
  });
});

describe("aiDeviceOf", () => {
  it("is the device of a device tab", () => {
    expect(aiDeviceOf(view())).toBe("n60");
  });

  it("is null for a local terminal, so a message goes with no device", () => {
    expect(aiDeviceOf(local())).toBeNull();
  });

  it("is null with no tab", () => {
    expect(aiDeviceOf(undefined)).toBeNull();
  });
});

// ADR-0062 B1: a serial or SSH tab has its own conversation; the rest share the general one.
describe("aiConversationKey", () => {
  it("is the connection id of a serial or an SSH tab", () => {
    expect(aiConversationKey(view())).toBe("com:n60-com");
    expect(aiConversationKey(view({ connectionId: "ssh:lab", kind: "ssh" }))).toBe("ssh:lab");
  });

  it("is null for a local terminal and for no tab", () => {
    expect(aiConversationKey(local())).toBeNull();
    expect(aiConversationKey(undefined)).toBeNull();
  });
});

describe("aiConnectionOpen", () => {
  it("is true on a device tab while a device connection is up", () => {
    const s = openTab(emptyShell(), view());
    expect(aiConnectionOpen(tabsOf(s), s.selected)).toBe(true);
  });

  it("stays true when a local terminal opens next to a device tab", () => {
    const s = openTab(openTab(emptyShell(), view()), local());
    expect(s.selected).toBe("com:n60-com");
    expect(aiConnectionOpen(tabsOf(s), s.selected)).toBe(true);
  });

  it("is false when no device tab is selected", () => {
    const s = openTab(emptyShell(), local());
    expect(s.selected).toBeNull();
    expect(aiConnectionOpen(tabsOf(s), s.selected)).toBe(false);
  });

  it("is true again once a device tab is shown", () => {
    const s = selectTab(openTab(openTab(emptyShell(), view()), local()), "com:n60-com");
    expect(aiConnectionOpen(tabsOf(s), s.selected)).toBe(true);
  });
});

// DESIGN.md 3.1.18 (v0.2.5): a local terminal that ended says how, and starts again in its place.
describe("a local terminal that ended", () => {
  const shell = () => openTab(openTab(emptyShell(), view()), local());

  it("keeps the exit code the event brought", () => {
    const s = setStatus(shell(), "pty:local-pwsh-1", "disconnected", "the shell exited", 3);

    expect(s.byId["pty:local-pwsh-1"]).toMatchObject({ status: "disconnected", exitCode: 3 });
  });

  it("keeps an exit code of 0 as 0, not as none", () => {
    const s = setStatus(shell(), "pty:local-pwsh-1", "disconnected", "the shell exited", 0);

    expect(s.byId["pty:local-pwsh-1"]?.exitCode).toBe(0);
  });

  it("has no exit code when the event gave none, whatever an earlier one said", () => {
    const first = setStatus(shell(), "pty:local-pwsh-1", "disconnected", "the shell exited", 3);

    const again = setStatus(first, "pty:local-pwsh-1", "disconnected", "the shell exited", null);

    expect(again.byId["pty:local-pwsh-1"]?.exitCode).toBeNull();
  });

  it("is not given an exit code by a plain device event", () => {
    const s = setStatus(shell(), "com:n60-com", "disconnected", "unplugged");

    expect(s.byId["com:n60-com"]).not.toHaveProperty("exitCode");
  });
});

describe("replaceTab", () => {
  const three = () =>
    openTab(
      openTab(openTab(emptyShell(), view()), local()),
      view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" }),
    );
  const fresh = local({ connectionId: "pty:local-pwsh-2" });

  it("puts the new tab where the old one was and drops the old one", () => {
    const s = replaceTab(three(), "pty:local-pwsh-1", fresh);

    expect(s.order).toEqual(["com:n60-com", "pty:local-pwsh-2", "ssh:n60-ssh"]);
    expect(s.byId["pty:local-pwsh-1"]).toBeUndefined();
    expect(s.byId["pty:local-pwsh-2"]).toBe(fresh);
  });

  it("keeps the selected device tab when a local terminal starts again", () => {
    const s = replaceTab(selectTab(three(), "com:n60-com"), "pty:local-pwsh-1", fresh);

    expect(s.selected).toBe("com:n60-com");
    expect(s.byId["pty:local-pwsh-2"]).toBe(fresh);
  });

  it("adds the tab at the end when the old one is already gone, without taking the selection", () => {
    const s = replaceTab(selectTab(three(), "com:n60-com"), "pty:local-gone", fresh);

    expect(s.order).toEqual(["com:n60-com", "pty:local-pwsh-1", "ssh:n60-ssh", "pty:local-pwsh-2"]);
    expect(s.selected).toBe("com:n60-com");
  });

  it("does not change the state it was given", () => {
    const before = three();
    const order = [...before.order];

    replaceTab(before, "pty:local-pwsh-1", fresh);

    expect(before.order).toEqual(order);
  });
});

describe("syncFrom with a local terminal that ended", () => {
  it("takes the exit code and the launch item from the backend", () => {
    const s = syncFrom(emptyShell(), [
      local({ status: "disconnected", reason: "the shell exited", exitCode: 3, launchItem: "pwsh" }),
    ]);

    expect(s.byId["pty:local-pwsh-1"]).toMatchObject({ exitCode: 3, launchItem: "pwsh" });
  });
});
