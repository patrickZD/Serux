import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { LeaseBanner } from "./LeaseBanner";
import type { LeaseApi, LeaseEvent, LeaseView } from "./lease";

const USER: LeaseView = { holder: "user", actionId: null, command: null, elapsedMs: null, reason: null };
const AI: LeaseView = {
  holder: "ai_action",
  actionId: "act-1",
  command: "uname -a",
  elapsedMs: 4000,
  reason: null,
};

/** A lease API that tests drive: what the backend would push, and what the buttons call. */
function fakeApi(initial: LeaseView | null) {
  const changed: Array<(e: LeaseEvent) => void> = [];
  const rejected: Array<(e: LeaseEvent) => void> = [];
  const api: LeaseApi = {
    get: vi.fn(async () => initial),
    takeover: vi.fn(async () => true),
    onChanged: vi.fn(async (cb) => {
      changed.push(cb);
      return () => undefined;
    }),
    onRejected: vi.fn(async (cb) => {
      rejected.push(cb);
      return () => undefined;
    }),
  };
  return {
    api,
    push: (lease: LeaseView, connectionId = "com:thor") =>
      act(() => changed.forEach((cb) => cb({ connectionId, lease }))),
    reject: (connectionId = "com:thor") =>
      act(() => rejected.forEach((cb) => cb({ connectionId, lease: AI }))),
  };
}

beforeEach(async () => {
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("LeaseBanner", () => {
  it("shows nothing while the person holds the connection", async () => {
    const f = fakeApi(USER);
    const { container } = render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    await waitFor(() => expect(f.api.get).toHaveBeenCalledWith("com:thor"));
    expect(container.textContent).toBe("");
  });

  it("names the command and the time while an AI action holds it", async () => {
    const f = fakeApi(AI);
    render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    const banner = await screen.findByRole("status");
    expect(banner.textContent).toContain("AI 正在执行");
    expect(banner.textContent).toContain("uname -a");
    expect(banner.textContent).toContain("已用 4 秒");
  });

  it("appears when the backend says an action took the connection, and goes when it ends", async () => {
    const f = fakeApi(USER);
    const { container } = render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    await waitFor(() => expect(f.api.onChanged).toHaveBeenCalled());
    f.push(AI);
    expect(await screen.findByText(/uname -a/)).not.toBeNull();
    f.push(USER);
    await waitFor(() => expect(container.textContent).toBe(""));
  });

  it("ignores what another connection says", async () => {
    const f = fakeApi(USER);
    const { container } = render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    await waitFor(() => expect(f.api.onChanged).toHaveBeenCalled());
    f.push(AI, "com:other");
    expect(container.textContent).toBe("");
  });

  it("takes over with one button, and with the interrupt with the other", async () => {
    const f = fakeApi(AI);
    render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    fireEvent.click(await screen.findByRole("button", { name: "接管" }));
    expect(f.api.takeover).toHaveBeenLastCalledWith("com:thor", false);
    fireEvent.click(screen.getByRole("button", { name: "接管并中断" }));
    expect(f.api.takeover).toHaveBeenLastCalledWith("com:thor", true);
  });

  it("says a key was not sent, for a few seconds, and does not stay", async () => {
    vi.useFakeTimers();
    const f = fakeApi(AI);
    render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    f.reject();
    expect(screen.queryByText("AI 正在使用此连接，按键没有发送。")).not.toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3500);
    });
    expect(screen.queryByText("AI 正在使用此连接，按键没有发送。")).toBeNull();
  });

  it("says the system is stopping the command when the system holds it", async () => {
    const f = fakeApi({ ...USER, holder: "system", reason: "stop" });
    render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    expect((await screen.findByRole("status")).textContent).toContain("正在停止");
    expect(screen.queryByRole("button", { name: "接管" })).toBeNull();
  });

  it("shows the strings in English too", async () => {
    await initI18n({ navigatorLanguages: ["en-US"] });
    const f = fakeApi(AI);
    render(<LeaseBanner connectionId="com:thor" api={f.api} />);
    expect(await screen.findByRole("button", { name: "Take over" })).not.toBeNull();
    expect(screen.getByRole("button", { name: "Take over and interrupt" })).not.toBeNull();
  });
});
