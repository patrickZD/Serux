import { afterEach, describe, expect, it, vi } from "vitest";

import { asOpenFailure, failureWords, openSerial, portWords, type SerialSessionForm } from "./api";

const { calls, state } = vi.hoisted(() => ({
  calls: [] as Array<{ cmd: string; args: Record<string, unknown> }>,
  state: { reject: null as unknown, token: 7 },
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
    return Promise.resolve({ connectionId: "com:n60-com", token: state.token });
  },
}));

afterEach(() => {
  calls.length = 0;
  state.reject = null;
});

const form: SerialSessionForm = {
  deviceId: "n60",
  connectionName: "n60-com",
  port: "COM5",
  line: {
    baudRate: 115200,
    dataBits: 8,
    parity: "none",
    stopBits: 1,
    flowControl: "none",
    dtrOnOpen: false,
    rtsOnOpen: false,
  },
  display: { mode: "text", charset: "utf8", perLineTimestamp: true },
  send: { newline: "crlf", localEcho: false, charDelayMs: 0, lineDelayMs: 0 },
};

describe("openSerial", () => {
  it("sends the fields the backend reads and leaves out display, which only the window uses", async () => {
    await openSerial(form);

    const sent = calls[0]?.args.form as Record<string, unknown>;
    expect(calls[0]?.cmd).toBe("session_open_serial");
    expect(Object.keys(sent).sort()).toEqual(["connectionName", "deviceId", "line", "port", "send"]);
    expect(sent.display).toBeUndefined();
  });

  it("gives the backend a channel and returns the connection and its channel", async () => {
    const opened = await openSerial(form);

    expect(calls[0]?.args.onData).toBe(opened.bytes.channel);
    expect(opened.connectionId).toBe("com:n60-com");
  });

  it("delivers frames from that channel to whoever took over", async () => {
    const got: number[][] = [];
    const opened = await openSerial(form);
    opened.takeOver((bytes) => got.push([...bytes]));
    const frame = new Uint8Array(9);
    frame[8] = 65;

    opened.bytes.channel.onmessage(frame.buffer);

    expect(got).toEqual([[65]]);
  });

  it("keeps bytes that arrive before the call returns, so the first output is not lost", async () => {
    // A serial port can speak the moment it opens, before the open call resolves.
    // The tab and the panel do not exist yet, so the bytes wait here.
    let early: Uint8Array | null = null;
    const pending = openSerial(form);
    // The channel was handed to the backend synchronously inside the call.
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    const frame = new Uint8Array(9);
    frame[8] = 66;
    channel.onmessage(frame.buffer);

    const opened = await pending;
    early = opened.early[0]?.bytes ?? null;

    expect(early === null ? [] : [...early]).toEqual([66]);
  });

  it("hands the early bytes over once and then goes live, so none is shown twice", async () => {
    const live: number[][] = [];
    const pending = openSerial(form);
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    const frame = (b: number) => {
      const f = new Uint8Array(9);
      f[8] = b;
      return f.buffer;
    };
    channel.onmessage(frame(1));
    const opened = await pending;

    opened.takeOver((bytes) => live.push([...bytes]));
    channel.onmessage(frame(2));

    expect(opened.early.map((e) => [...e.bytes])).toEqual([[1]]);
    expect(live).toEqual([[2]]);
  });

  it("rejects with a typed failure the dialog can switch on", async () => {
    state.reject = { kind: "nameTaken", message: "busy", blockedBy: "n60-com" };

    await expect(openSerial(form)).rejects.toMatchObject({
      kind: "nameTaken",
      blockedBy: "n60-com",
    });
  });

  it("silences its channel when the open fails: a stray frame reaches nobody", async () => {
    state.reject = { kind: "error", message: "no such port" };
    const strays: number[][] = [];

    await openSerial(form, (b) => strays.push([...b])).catch(() => undefined);
    // The backend may already have started sending before it reported the error.
    const channel = calls[0]?.args.onData as { onmessage: (d: unknown) => void };
    const frame = new Uint8Array(9);
    frame[8] = 7;
    channel.onmessage(frame.buffer);

    expect(strays).toEqual([]);
  });
});

describe("asOpenFailure", () => {
  it("keeps the kind, the message and the blocker the backend sent", () => {
    expect(asOpenFailure({ kind: "nameTaken", message: "m", blockedBy: "x" })).toEqual({
      kind: "nameTaken",
      message: "m",
      blockedBy: "x",
    });
  });

  it("turns an Error into a plain failure", () => {
    expect(asOpenFailure(new Error("boom"))).toEqual({
      kind: "error",
      message: "boom",
      blockedBy: null,
    });
  });

  it("turns anything else into a plain failure with its text", () => {
    expect(asOpenFailure("oops")).toEqual({ kind: "error", message: "oops", blockedBy: null });
  });

  it("treats a missing blocker as none", () => {
    expect(asOpenFailure({ kind: "error", message: "m" }).blockedBy).toBeNull();
  });
});

describe("portWords (DESIGN.md 4.4.1)", () => {
  const t = (key: string) => `<${key}>`;

  it("words a Bluetooth port as one, then the paired device when known", () => {
    expect(portWords({ kind: "bluetooth", description: "HC-05" }, t)).toBe("<serial.kind.bluetooth> · HC-05");
    expect(portWords({ kind: "bluetooth", description: "" }, t)).toBe("<serial.kind.bluetooth>");
  });

  it("uses what the adapter calls itself, or its kind when it says nothing", () => {
    expect(portWords({ kind: "usb", description: "USB-SERIAL CH340" }, t)).toBe("USB-SERIAL CH340");
    expect(portWords({ kind: "other", description: "" }, t)).toBe("<serial.kind.other>");
    expect(portWords({ kind: "pci", description: "" }, t)).toBe("<serial.kind.pci>");
  });
});

describe("failureWords", () => {
  const t = (key: string) => `<${key}>`;

  it("maps each kind the backend sends to its own sentence", () => {
    for (const kind of ["portInUse", "accessDenied", "portGone", "portUnavailable", "invalidSetting", "invalidName", "recordFailed"]) {
      expect(failureWords(kind, t)).toBe(`<serial.failure.${kind}>`);
    }
    expect(failureWords("nameTaken", t)).toBe("<serial.name.taken>");
  });

  it("falls back to a generic sentence for a kind it does not know", () => {
    expect(failureWords("whatever", t)).toBe("<serial.failure.other>");
    expect(failureWords("error", t)).toBe("<serial.failure.other>");
  });
});
