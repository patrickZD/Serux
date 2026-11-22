import { describe, expect, it, vi } from "vitest";

import type { LastSerial, PortView, SerialSessionForm } from "../serial/api";
import { reopenSerial, type ReopenDeps } from "./reopenSerial";

const t = (key: string) => key;

const tab = { connectionId: "com:n60-com", deviceId: "n60", name: "n60-com", target: "COM5" };
const port = (name: string): PortView => ({ kind: "usb", name, description: "", vidPid: null, serialNumber: null });
const last = (over: Partial<LastSerial> = {}): LastSerial => ({
  port: "COM5",
  baudRate: 9600,
  dataBits: 7,
  parity: "even",
  stopBits: 2,
  flowControl: "rtsCts",
  ...over,
});

function deps(over: Partial<ReopenDeps> = {}) {
  const calls: string[] = [];
  const opened: SerialSessionForm[] = [];
  const d: ReopenDeps = {
    listPorts: async () => {
      calls.push("list");
      return [port("COM5")];
    },
    lastSerial: async () => {
      calls.push("last");
      return last();
    },
    closeSession: async () => {
      calls.push("close");
    },
    open: async (form) => {
      calls.push("open");
      opened.push(form);
    },
    ...over,
  };
  return { d, calls, opened };
}

describe("reopenSerial (DESIGN.md 3.1.18, AC-88)", () => {
  it("closes the old connection, then opens the same name on the same port with the saved line", async () => {
    const { d, calls, opened } = deps();

    const failure = await reopenSerial(tab, d, t);

    expect(failure).toBeNull();
    expect(calls).toEqual(["list", "last", "close", "open"]);
    expect(opened).toHaveLength(1);
    expect(opened[0]).toMatchObject({
      deviceId: "n60",
      connectionName: "n60-com",
      port: "COM5",
      line: { baudRate: 9600, dataBits: 7, parity: "even", stopBits: 2, flowControl: "rtsCts" },
    });
  });

  it("says the port is gone and closes nothing when it is not listed, ignoring case", async () => {
    const gone = deps({ listPorts: async () => [port("COM9")] });
    expect(await reopenSerial(tab, gone.d, t)).toBe("serial.failure.portGone");
    expect(gone.calls).not.toContain("close");
    expect(gone.calls).not.toContain("open");

    const cased = deps({ listPorts: async () => [port("com5")] });
    expect(await reopenSerial(tab, cased.d, t)).toBeNull();
  });

  it("does not guess the line when the latest record belongs to another port, or there is none", async () => {
    const other = deps({ lastSerial: async () => last({ port: "COM7" }) });
    expect(await reopenSerial(tab, other.d, t)).toBe("shell.ended.fail.paramsUnknown");
    expect(other.calls).not.toContain("close");

    const none = deps({ lastSerial: async () => null });
    expect(await reopenSerial(tab, none.d, t)).toBe("shell.ended.fail.paramsUnknown");

    const broken = deps({ lastSerial: async () => Promise.reject(new Error("x")) });
    expect(await reopenSerial(tab, broken.d, t)).toBe("shell.ended.fail.paramsUnknown");
  });

  it("gives the generic line when the ports cannot be listed", async () => {
    const { d, calls } = deps({ listPorts: async () => Promise.reject(new Error("x")) });

    expect(await reopenSerial(tab, d, t)).toBe("serial.failure.other");
    expect(calls).not.toContain("open");
  });

  it("does not open when the old connection will not close", async () => {
    const { d, calls } = deps({ closeSession: async () => Promise.reject(new Error("x")) });

    expect(await reopenSerial(tab, d, t)).toBe("serial.failure.other");
    expect(calls).not.toContain("open");
  });

  it("words an open failure by its kind and never by the backend message", async () => {
    const open = vi.fn(async () =>
      Promise.reject({ kind: "portInUse", message: "the port is in use by another program", blockedBy: null }),
    );
    const { d } = deps({ open });

    expect(await reopenSerial(tab, d, t)).toBe("serial.failure.portInUse");
  });
});
