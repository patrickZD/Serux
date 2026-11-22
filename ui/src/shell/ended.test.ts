import { describe, expect, it } from "vitest";

import { endedKeyAction, endedReason } from "./ended";

// Echoes the key, so the tests see which sentence was picked, not its wording.
const t = (key: string) => key;

describe("endedReason (DESIGN.md 3.1.18)", () => {
  it.each([
    ["serial", "the port is in use by another program", "shell.ended.reason.portInUse"],
    ["serial", "the port was unplugged", "shell.ended.reason.unplugged"],
    ["serial", "more than one port matches this adapter (COM7, COM8); choose one by hand", "shell.ended.reason.ambiguous"],
    ["serial", "access to the port was denied", "serial.failure.accessDenied"],
    ["serial", "the port does not exist or was disconnected", "serial.failure.portGone"],
    ["serial", "the port cannot be opened: it may be in use by another program", "serial.failure.portUnavailable"],
    ["ssh", "the server did not answer in time", "shell.ended.reason.timeout"],
    ["ssh", "the connection was closed", "shell.ended.reason.closed"],
    ["ssh", "cannot reach the server: refused", "shell.ended.reason.unreachable"],
  ] as const)("words %s reason %j as %s", (kind, reason, key) => {
    expect(endedReason(kind, reason, t)).toBe(key);
  });

  it("says the plain thing when there is no reason or it is not recognised, never the backend text", () => {
    expect(endedReason("serial", null, t)).toBe("shell.ended.reason.serialDefault");
    expect(endedReason("serial", "weird driver text", t)).toBe("shell.ended.reason.serialDefault");
    expect(endedReason("ssh", null, t)).toBe("shell.ended.reason.sshDefault");
    expect(endedReason("ssh", "SSH error: boom", t)).toBe("shell.ended.reason.sshDefault");
  });
});

describe("endedKeyAction", () => {
  const key = (k: string, extra: Partial<KeyboardEvent> = {}) =>
    endedKeyAction({ key: k, ctrlKey: false, altKey: false, metaKey: false, isComposing: false, ...extra });

  it("maps R, Enter and S, in either case", () => {
    expect(key("r")).toBe("reconnect");
    expect(key("R", { shiftKey: true })).toBe("reconnect");
    expect(key("Enter")).toBe("close");
    expect(key("s")).toBe("save");
    expect(key("S")).toBe("save");
  });

  it("leaves every other key, and any key with Ctrl, Alt or Meta, to the terminal", () => {
    expect(key("a")).toBeNull();
    expect(key("Escape")).toBeNull();
    expect(key("r", { ctrlKey: true })).toBeNull();
    expect(key("s", { altKey: true })).toBeNull();
    expect(key("Enter", { metaKey: true })).toBeNull();
  });

  it("ignores a key that is part of an IME composition", () => {
    expect(key("r", { isComposing: true })).toBeNull();
  });
});
