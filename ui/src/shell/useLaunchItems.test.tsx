import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useLaunchItems } from "./useLaunchItems";

const list = vi.hoisted(() => vi.fn());
vi.mock("./localShell", async (orig) => ({
  ...(await orig<typeof import("./localShell")>()),
  listLaunchItems: list,
}));

const pwsh = { id: "pwsh", label: "Local pwsh" };
const cmd = { id: "cmd", label: "Local cmd" };

beforeEach(() => list.mockReset());

describe("useLaunchItems", () => {
  it("asks once when it mounts and starts with an empty list", async () => {
    list.mockResolvedValue([pwsh, cmd]);

    const { result } = renderHook(() => useLaunchItems());

    expect(result.current.items).toEqual([]);
    await waitFor(() => expect(result.current.items).toEqual([pwsh, cmd]));
    expect(list).toHaveBeenCalledTimes(1);
  });

  it("asks again on refresh, so a shell installed meanwhile shows up", async () => {
    list.mockResolvedValueOnce([cmd]).mockResolvedValueOnce([cmd, pwsh]);
    const { result } = renderHook(() => useLaunchItems());
    await waitFor(() => expect(result.current.items).toEqual([cmd]));

    await act(() => result.current.refresh());

    expect(result.current.items).toEqual([cmd, pwsh]);
  });

  it("returns what it found from refresh, for a caller that cannot wait for the next render", async () => {
    list.mockResolvedValue([pwsh]);
    const { result } = renderHook(() => useLaunchItems());

    let found: unknown;
    await act(async () => {
      found = await result.current.refresh();
    });

    expect(found).toEqual([pwsh]);
  });

  it("follows the latest look: a shell that was removed meanwhile is gone from the list", async () => {
    list.mockResolvedValueOnce([cmd]).mockResolvedValueOnce([]);
    const { result } = renderHook(() => useLaunchItems());
    await waitFor(() => expect(result.current.items).toEqual([cmd]));

    await act(() => result.current.refresh());

    expect(result.current.items).toEqual([]);
  });
});
