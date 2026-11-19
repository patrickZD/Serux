import { afterEach, describe, expect, it, vi } from "vitest";

import { openSsh, type SshSessionForm } from "./api";

const { calls, state } = vi.hoisted(() => ({
  calls: [] as Array<{ cmd: string; args: Record<string, unknown> }>,
  state: { reject: null as unknown },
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
    return Promise.resolve({ connectionId: "ssh:n60-ssh", token: 3 });
  },
}));

afterEach(() => {
  calls.length = 0;
  state.reject = null;
});

const form: SshSessionForm = {
  deviceId: "n60",
  connectionName: "n60-ssh",
  host: "192.0.2.10",
  port: 22,
  user: "nvidia",
  auth: { kind: "password" },
  cols: 120,
  rows: 40,
};

const frame = (b: number) => {
  const f = new Uint8Array(9);
  f[8] = b;
  return f.buffer;
};

describe("openSsh", () => {
  it("sends the form and a channel to session_open_ssh", async () => {
    const opened = await openSsh(form);

    expect(calls[0]?.cmd).toBe("session_open_ssh");
    expect(calls[0]?.args.form).toEqual(form);
    expect(calls[0]?.args.onData).toBe(opened.bytes.channel);
    expect(opened.connectionId).toBe("ssh:n60-ssh");
  });

  it("carries no credential in what it sends", async () => {
    await openSsh(form);

    expect(JSON.stringify(calls[0]?.args.form).toLowerCase()).not.toContain("secret");
  });

  it("keeps output that arrives while the shell is still coming up", async () => {
    // A login banner can arrive before the call resolves and before any panel exists.
    const pending = openSsh(form);
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    channel.onmessage(frame(72));
    const opened = await pending;

    expect(opened.early.map((e) => [...e.bytes])).toEqual([[72]]);
  });

  it("hands over once and then goes live, so none is shown twice", async () => {
    const live: number[][] = [];
    const pending = openSsh(form);
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    channel.onmessage(frame(1));
    const opened = await pending;

    opened.takeOver((b) => live.push([...b]));
    channel.onmessage(frame(2));

    expect(opened.early.map((e) => [...e.bytes])).toEqual([[1]]);
    expect(live).toEqual([[2]]);
  });

  it("rejects with a typed failure the dialog can switch on", async () => {
    state.reject = { kind: "authFailed", message: "refused" };

    await expect(openSsh(form)).rejects.toMatchObject({ kind: "authFailed" });
  });

  it("silences its channel when the open fails", async () => {
    state.reject = { kind: "hostKeyRejected", message: "no" };
    const strays: number[][] = [];

    await openSsh(form, (b) => strays.push([...b])).catch(() => undefined);
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    channel.onmessage(frame(9));

    expect(strays).toEqual([]);
  });
});
