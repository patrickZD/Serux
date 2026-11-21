import { describe, expect, it, vi } from "vitest";

import { clipboardKey, copyText, readText, type KeyState } from "./clipboard";

const key = (k: string, mods: Partial<KeyState> = {}): KeyState => ({
  key: k,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ...mods,
});

describe("clipboardKey (DESIGN.md 3.1.10)", () => {
  it("copies on Ctrl+C when text is selected, and lets it through as the interrupt otherwise", () => {
    expect(clipboardKey(key("c", { ctrlKey: true }), true)).toBe("copy");
    expect(clipboardKey(key("c", { ctrlKey: true }), false)).toBe("pass");
  });

  it.each([
    ["Ctrl+Shift+C", key("C", { ctrlKey: true, shiftKey: true })],
    ["Ctrl+Insert", key("Insert", { ctrlKey: true })],
  ])("always copies on %s, selection or not", (_name, state) => {
    expect(clipboardKey(state, true)).toBe("copy");
    expect(clipboardKey(state, false)).toBe("copy");
  });

  it.each([
    ["Ctrl+V", key("v", { ctrlKey: true })],
    ["Ctrl+Shift+V", key("V", { ctrlKey: true, shiftKey: true })],
    ["Shift+Insert", key("Insert", { shiftKey: true })],
  ])("pastes on %s", (_name, state) => {
    expect(clipboardKey(state, false)).toBe("paste");
  });

  it("leaves every other key to the device", () => {
    for (const state of [
      key("c"),
      key("v"),
      key("Insert"),
      key("d", { ctrlKey: true }),
      key("Insert", { ctrlKey: true, shiftKey: true }),
    ]) {
      expect(clipboardKey(state, true)).toBe("pass");
    }
  });

  it("does not take a key with Alt or Meta, which belong to the device or the system", () => {
    expect(clipboardKey(key("c", { ctrlKey: true, altKey: true }), true)).toBe("pass");
    expect(clipboardKey(key("v", { ctrlKey: true, metaKey: true }), false)).toBe("pass");
  });
});

describe("copyText", () => {
  it("puts the text on the clipboard and says so", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);

    expect(await copyText("ls -l", { writeText })).toBe(true);
    expect(writeText).toHaveBeenCalledWith("ls -l");
  });

  it("copies nothing when there is no text, and says so", async () => {
    const writeText = vi.fn();

    expect(await copyText("", { writeText })).toBe(false);
    expect(writeText).not.toHaveBeenCalled();
  });

  it("answers false instead of throwing when the system refuses or has no clipboard", async () => {
    expect(await copyText("x", { writeText: vi.fn().mockRejectedValue(new Error("denied")) })).toBe(false);
    expect(await copyText("x", undefined)).toBe(false);
  });
});

describe("readText", () => {
  it("returns what is on the clipboard", async () => {
    expect(await readText({ readText: vi.fn().mockResolvedValue("a\nb") })).toBe("a\nb");
  });

  it("returns null when the clipboard cannot be read", async () => {
    expect(await readText({ readText: vi.fn().mockRejectedValue(new Error("denied")) })).toBeNull();
    expect(await readText(undefined)).toBeNull();
  });
});
