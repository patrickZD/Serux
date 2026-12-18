import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { UpdateApi, UpdateInfo, UpdateProgress } from "./updateApi";
import { useUpdateCheck } from "./useUpdateCheck";

const INFO: UpdateInfo = { version: "0.3.2", currentVersion: "0.3.1", date: "2026-12-09", notes: null };

function makeApi(startup: () => Promise<UpdateInfo | null> = async () => INFO) {
  let progress: ((p: UpdateProgress) => void) | null = null;
  let ready: ((info: UpdateInfo) => void) | null = null;
  let failed: (() => void) | null = null;
  const api: UpdateApi = {
    checkStartup: vi.fn(startup),
    checkManual: vi.fn(async () => ({ status: "failed" as const })),
    download: vi.fn(async () => {}),
    install: vi.fn(async () => {}),
    skip: vi.fn(async () => {}),
    clearSkip: vi.fn(async () => {}),
    status: vi.fn(async () => ({ skippedVersion: null, lastCheck: null })),
    onProgress: vi.fn(async (handler: (p: UpdateProgress) => void) => {
      progress = handler;
      return () => {};
    }),
    onReady: vi.fn(async (handler: (info: UpdateInfo) => void) => {
      ready = handler;
      return () => {};
    }),
    onFailed: vi.fn(async (handler: () => void) => {
      failed = handler;
      return () => {};
    }),
  };
  return {
    api,
    emitProgress: (p: UpdateProgress) => act(() => progress?.(p)),
    emitReady: (info: UpdateInfo) => act(() => ready?.(info)),
    emitFailed: () => act(() => failed?.()),
  };
}

describe("useUpdateCheck (DESIGN.md 4.18.3, ADR-0073 D4, D6, D7)", () => {
  it("checks once when the window is ready and shows the offer", async () => {
    const { api } = makeApi();

    const { result, rerender } = renderHook(
      ({ ready }) => useUpdateCheck({ api, ready }),
      { initialProps: { ready: false } },
    );
    expect(api.checkStartup).not.toHaveBeenCalled();

    rerender({ ready: true });
    await waitFor(() => expect(result.current.phase).toEqual({ kind: "offer", info: INFO }));
    rerender({ ready: true });
    expect(api.checkStartup).toHaveBeenCalledTimes(1);
  });

  it("shows nothing when there is no new version or the check fails", async () => {
    const none = makeApi(async () => null);
    const a = renderHook(() => useUpdateCheck({ api: none.api, ready: true }));
    await waitFor(() => expect(none.api.checkStartup).toHaveBeenCalled());
    expect(a.result.current.phase).toBeNull();

    const failing = makeApi(async () => {
      throw new Error("offline");
    });
    const b = renderHook(() => useUpdateCheck({ api: failing.api, ready: true }));
    await waitFor(() => expect(failing.api.checkStartup).toHaveBeenCalled());
    expect(b.result.current.phase).toBeNull();
  });

  it("download goes to downloading, progress and ready arrive by event", async () => {
    const { api, emitProgress, emitReady } = makeApi();
    const { result } = renderHook(() => useUpdateCheck({ api, ready: true }));
    await waitFor(() => expect(result.current.phase?.kind).toBe("offer"));

    act(() => result.current.download());
    expect(api.download).toHaveBeenCalledTimes(1);
    expect(result.current.phase).toEqual({
      kind: "downloading",
      info: INFO,
      progress: { downloaded: 0, total: null },
    });

    emitProgress({ downloaded: 500, total: 1000 });
    expect(result.current.phase).toEqual({
      kind: "downloading",
      info: INFO,
      progress: { downloaded: 500, total: 1000 },
    });

    emitReady(INFO);
    expect(result.current.phase).toEqual({ kind: "ready", info: INFO });
  });

  it("a failed download goes back to the offer so it can be retried", async () => {
    const { api, emitFailed } = makeApi();
    const { result } = renderHook(() => useUpdateCheck({ api, ready: true }));
    await waitFor(() => expect(result.current.phase?.kind).toBe("offer"));

    act(() => result.current.download());
    emitFailed();
    expect(result.current.phase).toEqual({ kind: "offer", info: INFO });
  });

  it("a download refused before starting stays on the offer", async () => {
    const { api } = makeApi();
    vi.mocked(api.download).mockRejectedValueOnce(new Error("refused"));
    const { result } = renderHook(() => useUpdateCheck({ api, ready: true }));
    await waitFor(() => expect(result.current.phase?.kind).toBe("offer"));

    act(() => result.current.download());
    await waitFor(() => expect(result.current.phase).toEqual({ kind: "offer", info: INFO }));
  });

  it("skip stores the version and hides the chip", async () => {
    const { api } = makeApi();
    const { result } = renderHook(() => useUpdateCheck({ api, ready: true }));
    await waitFor(() => expect(result.current.phase?.kind).toBe("offer"));

    act(() => result.current.skip());
    expect(api.skip).toHaveBeenCalledWith("0.3.2");
    expect(result.current.phase).toBeNull();
  });

  it("show opens the offer for a version found by the manual check", () => {
    const { api } = makeApi(async () => null);
    const { result } = renderHook(() => useUpdateCheck({ api, ready: false }));

    act(() => result.current.show(INFO));

    expect(result.current.phase).toEqual({ kind: "offer", info: INFO });
  });

  it("restartNow installs and keeps the ready state when the installer cannot start", async () => {
    const { api, emitReady } = makeApi();
    vi.mocked(api.install).mockRejectedValueOnce(new Error("failed"));
    const { result } = renderHook(() => useUpdateCheck({ api, ready: true }));
    await waitFor(() => expect(result.current.phase?.kind).toBe("offer"));
    emitReady(INFO);

    await act(async () => {
      await result.current.restartNow();
    });
    expect(api.install).toHaveBeenCalledTimes(1);
    expect(result.current.phase).toEqual({ kind: "ready", info: INFO });
  });
});
