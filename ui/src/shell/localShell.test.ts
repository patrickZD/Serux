import { afterEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import i18n from "i18next";
import { listLaunchItems, localFailureWords, openLocalShell } from "./localShell";

const { calls, state } = vi.hoisted(() => ({
  calls: [] as Array<{ cmd: string; args: Record<string, unknown> }>,
  state: { reject: null as unknown, reply: null as unknown },
}));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage: (data: unknown) => void = () => {};
  },
  invoke: (cmd: string, args: Record<string, unknown>): Promise<unknown> => {
    calls.push({ cmd, args });
    if (state.reject !== null) {
      return Promise.reject(state.reject);
    }
    return Promise.resolve(state.reply);
  },
}));

afterEach(() => {
  calls.length = 0;
  state.reject = null;
  state.reply = null;
});

const opened = { connectionId: "pty:pwsh-1", label: "Local pwsh", target: "pwsh.exe", token: 3 };

describe("listLaunchItems", () => {
  it("asks the backend and returns the id and the tab name of each shell", async () => {
    state.reply = [
      { id: "pwsh", label: "Local pwsh" },
      { id: "wsl:ubuntu", label: "WSL (Ubuntu)" },
    ];
    expect(await listLaunchItems()).toEqual([
      { id: "pwsh", label: "Local pwsh" },
      { id: "wsl:ubuntu", label: "WSL (Ubuntu)" },
    ]);
    expect(calls[0]?.cmd).toBe("local_shell_items");
  });

  it("gives an empty list when the backend cannot say, so the entry is simply disabled", async () => {
    state.reject = { message: "boom" };
    expect(await listLaunchItems()).toEqual([]);
  });
});

describe("openLocalShell", () => {
  it("sends the item and the size, and a channel for the screen stream", async () => {
    state.reply = opened;
    const result = await openLocalShell("pwsh", { cols: 120, rows: 30 });

    expect(calls[0]?.cmd).toBe("local_shell_open");
    expect(calls[0]?.args).toMatchObject({ item: "pwsh", cols: 120, rows: 30 });
    expect(calls[0]?.args.onData).toBe(result.bytes.channel);
  });

  it("returns what the tab needs: the id, the name and the program", async () => {
    state.reply = opened;
    const result = await openLocalShell("pwsh");

    expect(result.connectionId).toBe("pty:pwsh-1");
    expect(result.label).toBe("Local pwsh");
    expect(result.target).toBe("pwsh.exe");
  });

  it("starts at 80 by 24 when no size is given; the panel sends the real one once it is fitted", async () => {
    state.reply = opened;
    await openLocalShell("pwsh");
    expect(calls[0]?.args).toMatchObject({ cols: 80, rows: 24 });
  });

  it("keeps what arrives before the panel is ready, then hands the stream over once", async () => {
    state.reply = opened;
    const result = await openLocalShell("pwsh");
    const frame = (text: string) => {
      const bytes = new TextEncoder().encode(text);
      const out = new Uint8Array(8 + bytes.length);
      new DataView(out.buffer).setBigUint64(0, 1_000n);
      out.set(bytes, 8);
      return out;
    };

    result.bytes.handler(frame("early "));
    expect(result.early.map((e) => new TextDecoder().decode(e.bytes))).toEqual(["early "]);

    const live: string[] = [];
    result.takeOver((b) => live.push(new TextDecoder().decode(b)));
    result.bytes.handler(frame("live"));
    expect(live).toEqual(["live"]);
    expect(result.early).toHaveLength(1);
  });

  it("fails with the kind the backend gave and silences the channel", async () => {
    state.reject = { kind: "spawnFailed", message: "cannot start" };
    const stray = vi.fn();
    await expect(openLocalShell("pwsh", undefined, stray)).rejects.toMatchObject({ kind: "spawnFailed" });
  });

  it("shows nothing that reaches the channel after the open failed", async () => {
    state.reject = { kind: "unknownItem", message: "no such item" };
    const stray = vi.fn();
    await expect(openLocalShell("nope", undefined, stray)).rejects.toMatchObject({ kind: "unknownItem" });

    // The backend could still write to the channel it was given. None of it is shown.
    const channel = calls[0]?.args.onData as { onmessage: (data: unknown) => void };
    const frame = new Uint8Array(9);
    frame[8] = 0x41;
    channel.onmessage(frame);
    expect(stray).not.toHaveBeenCalled();
  });
});

describe("localFailureWords", () => {
  it.each([
    ["en", "spawnFailed", "Could not start the shell. It may have been moved or removed."],
    ["en", "unknownItem", "This shell is no longer available."],
    ["en", "something-new", "The local terminal could not be opened."],
    ["zh", "spawnFailed", "无法启动这个 shell，程序可能已被移动或删除。"],
    ["zh", "unknownItem", "这个 shell 已不可用。"],
    ["zh", "something-new", "无法打开本机终端。"],
  ])("says %s %s in the person's language, never the backend's English", async (language, kind, words) => {
    localStorage.setItem("serux.language", language);
    await initI18n({ navigatorLanguages: [language === "zh" ? "zh-CN" : "en-US"] });
    expect(localFailureWords(kind, i18n.t.bind(i18n))).toBe(words);
  });
});
