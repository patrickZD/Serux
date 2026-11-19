import { describe, expect, it } from "vitest";

import {
  checkCanOpen,
  defaultConnectionName,
  hasFingerprint,
  SLUG_MAX_LEN,
  validateConnectionName,
} from "./rules";

describe("defaultConnectionName", () => {
  it("starts at <device>-com", () => {
    expect(defaultConnectionName("n60-a1d1", [])).toBe("n60-a1d1-com");
  });

  it("counts up from 2 when the name is taken", () => {
    expect(defaultConnectionName("n60-a1d1", ["n60-a1d1-com"])).toBe("n60-a1d1-com-2");
    expect(defaultConnectionName("n60-a1d1", ["n60-a1d1-com", "n60-a1d1-com-2"])).toBe(
      "n60-a1d1-com-3",
    );
  });

  it("fills a gap left by a deleted connection", () => {
    expect(defaultConnectionName("n60", ["n60-com", "n60-com-3"])).toBe("n60-com-2");
  });

  it("ignores names that belong to other devices", () => {
    expect(defaultConnectionName("n60", ["t80-com", "t80-com-2"])).toBe("n60-com");
  });

  it("does not mistake a longer name for a taken one", () => {
    expect(defaultConnectionName("n60", ["n60-com-extra", "n60-com-2x"])).toBe("n60-com");
  });

  it("stays within the slug limit by shortening the device part, not the suffix", () => {
    const device = "a".repeat(40);

    const first = defaultConnectionName(device, []);
    const second = defaultConnectionName(device, [first]);

    expect(first.length).toBeLessThanOrEqual(SLUG_MAX_LEN);
    expect(second.length).toBeLessThanOrEqual(SLUG_MAX_LEN);
    expect(first.endsWith("-com")).toBe(true);
    expect(second.endsWith("-com-2")).toBe(true);
    expect(second).not.toBe(first);
  });

  it("does not leave a trailing hyphen where it cut the device part", () => {
    const device = `${"a".repeat(27)}-bcd`;

    expect(defaultConnectionName(device, [])).not.toMatch(/--/);
    expect(defaultConnectionName(device, [])).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
  });

  it("falls back to a plain name for an empty device slug", () => {
    expect(defaultConnectionName("", [])).toBe("com");
    expect(defaultConnectionName("", ["com"])).toBe("com-2");
  });

  it("takes another ending, so an SSH connection is named <device>-ssh", () => {
    expect(defaultConnectionName("n60", [], "ssh")).toBe("n60-ssh");
    expect(defaultConnectionName("n60", ["n60-ssh"], "ssh")).toBe("n60-ssh-2");
  });

  it("does not mix the serial and SSH counters", () => {
    expect(defaultConnectionName("n60", ["n60-com", "n60-com-2"], "ssh")).toBe("n60-ssh");
  });
});

describe("checkCanOpen (F-SER-10)", () => {
  it("allows opening when the device has no serial connection", () => {
    expect(checkCanOpen([])).toEqual({ ok: true });
  });

  it("allows opening when the saved connections are all disconnected", () => {
    expect(
      checkCanOpen([
        { name: "n60-com", state: "disconnected" },
        { name: "n60-com-2", state: "error" },
      ]),
    ).toEqual({ ok: true });
  });

  it("refuses while another serial connection is connected and names it", () => {
    expect(checkCanOpen([{ name: "n60-com", state: "connected" }])).toEqual({
      ok: false,
      blockedBy: "n60-com",
    });
  });

  it.each(["connecting", "reconnecting"] as const)("refuses while one is %s", (state) => {
    expect(checkCanOpen([{ name: "n60-com", state }])).toEqual({
      ok: false,
      blockedBy: "n60-com",
    });
  });

  it("names the first busy one when several are listed", () => {
    const result = checkCanOpen([
      { name: "a", state: "disconnected" },
      { name: "b", state: "connected" },
      { name: "c", state: "connected" },
    ]);

    expect(result).toEqual({ ok: false, blockedBy: "b" });
  });
});

describe("hasFingerprint (F-DEV-04)", () => {
  it("is true for a USB port with a usable serial number", () => {
    expect(hasFingerprint({ vidPid: "1A86:7523", serialNumber: "A50285BI" })).toBe(true);
  });

  it.each([
    ["no USB ids", { vidPid: null, serialNumber: null }],
    ["no serial number", { vidPid: "1A86:7523", serialNumber: null }],
    ["an empty serial number", { vidPid: "1A86:7523", serialNumber: "" }],
    ["a one-character serial number", { vidPid: "1A86:7523", serialNumber: "4" }],
    ["an all-zero serial number", { vidPid: "10C4:EA60", serialNumber: "0000" }],
  ])("is false for %s", (_label, port) => {
    expect(hasFingerprint(port)).toBe(false);
  });
});

describe("validateConnectionName (ADR-0038)", () => {
  it.each(["n60-com", "a", "n60-a1d1-debug", "x".repeat(32), "uart0"])("accepts %j", (name) => {
    expect(validateConnectionName(name, [])).toBeNull();
  });

  it.each(["", "   "])("asks for a name when given %j", (name) => {
    expect(validateConnectionName(name, [])).toBe("required");
  });

  it.each(["UPPER", "has space", "a_b", "-lead", "trail-", "a--b", "x".repeat(33), "中文"])(
    "refuses %j as not a valid slug",
    (name) => {
      expect(validateConnectionName(name, [])).toBe("invalid");
    },
  );

  it("refuses a name the device already uses", () => {
    expect(validateConnectionName("n60-com", ["n60-com"])).toBe("taken");
  });

  it("ignores spaces around the name before judging it", () => {
    expect(validateConnectionName("  n60-com  ", ["n60-com"])).toBe("taken");
    expect(validateConnectionName("  n60-com  ", [])).toBeNull();
  });
});
