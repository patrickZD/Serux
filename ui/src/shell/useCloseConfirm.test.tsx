import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SessionView } from "./api";
import { useCloseConfirm } from "./useCloseConfirm";
import type { CloseGuardApi, WindowApi } from "./windowApi";

const listPorts = vi.hoisted(() => vi.fn(() => Promise.resolve([])));
vi.mock("../serial/api", () => ({ listPorts }));

const device = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

const local = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "pty:local-pwsh-1",
  kind: "local",
  name: "Local pwsh",
  status: "connected",
  reason: null,
  target: "pwsh.exe",
  ...over,
});

function setup(tabs: SessionView[], confirmClose = true) {
  const closeTab = vi.fn(() => Promise.resolve());
  const turnOff = vi.fn(() => Promise.resolve());
  let onClose: ((prevent: () => void) => void) | null = null;
  const windowApi: CloseGuardApi & Pick<WindowApi, "close"> = {
    onCloseRequested: (handler) => {
      onClose = handler;
      return Promise.resolve(() => {});
    },
    close: vi.fn(() => Promise.resolve()),
  };
  const hook = renderHook(() => useCloseConfirm({ tabs, confirmClose, closeTab, turnOff, windowApi }));
  return { hook, closeTab, windowApi, requestExit: () => onClose?.(() => {}) };
}

beforeEach(() => listPorts.mockClear());

describe("closing a local terminal (DESIGN.md 3.1.16, ADR-0049)", () => {
  it("asks first while its shell runs, and names the program on the second line", async () => {
    const { hook, closeTab } = setup([local()]);

    await act(() => hook.result.current.request("pty:local-pwsh-1"));

    expect(closeTab).not.toHaveBeenCalled();
    expect(hook.result.current.pending).toEqual({
      scope: "tab",
      connectionId: "pty:local-pwsh-1",
      items: [{ name: "Local pwsh", detail: "pwsh.exe" }],
    });
  });

  it("does not look up serial ports for it", async () => {
    const { hook } = setup([local()]);
    await act(() => hook.result.current.request("pty:local-pwsh-1"));
    expect(listPorts).not.toHaveBeenCalled();
  });

  it("closes a shell that already ended without a question", async () => {
    const { hook, closeTab } = setup([local({ status: "disconnected" })]);

    await act(() => hook.result.current.request("pty:local-pwsh-1"));

    expect(closeTab).toHaveBeenCalledWith("pty:local-pwsh-1");
    expect(hook.result.current.pending).toBeNull();
  });

  it("closes it after the person confirms", async () => {
    const { hook, closeTab } = setup([local()]);
    await act(() => hook.result.current.request("pty:local-pwsh-1"));

    await act(() => hook.result.current.confirm(false));

    expect(closeTab).toHaveBeenCalledWith("pty:local-pwsh-1");
  });

  it("closes it without a question when the setting is off", async () => {
    const { hook, closeTab } = setup([local()], false);
    await act(() => hook.result.current.request("pty:local-pwsh-1"));
    expect(closeTab).toHaveBeenCalledWith("pty:local-pwsh-1");
  });
});

describe("quitting the window with a local terminal", () => {
  it("lists it with the device connections that run", async () => {
    const { hook, requestExit } = setup([device(), local(), local({ connectionId: "pty:local-cmd-2", name: "Local cmd", status: "error" })]);
    await act(async () => void requestExit());

    expect(hook.result.current.pending).toEqual({
      scope: "exit",
      items: [
        { name: "n60-com", detail: "COM5" },
        { name: "Local pwsh", detail: "pwsh.exe" },
      ],
    });
  });

  it("asks even when only a local terminal runs", async () => {
    const { hook, requestExit } = setup([local()]);
    await act(async () => void requestExit());
    expect(hook.result.current.pending?.scope).toBe("exit");
  });
});
