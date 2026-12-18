import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ExportSession } from "../export/api";
import type { MentionApi } from "./mention";
import { useLinks } from "./useLinks";
import { useMention, type LinkInfo } from "./useMention";

const session: ExportSession = {
  sessionName: "s",
  deviceId: "thor-a",
  deviceName: "Thor A",
  startedAt: "2026-11-22T10:00:00+08:00",
  inUse: true,
  connections: [{ id: "ssh:a", kind: "ssh", displayName: "a-ssh", defaultFileName: "a.log" }],
};
const mentions = { list: async () => [session] } as unknown as MentionApi;

function links(over: Partial<LinkInfo> = {}): LinkInfo {
  return {
    candidates: [
      { id: "ssh:a", name: "a-ssh" },
      { id: "com:b", name: "b-com" },
    ],
    linked: [],
    max: 4,
    link: vi.fn(async () => true),
    unlink: vi.fn(async () => true),
    ...over,
  };
}

function menu(info: LinkInfo, onLinked = vi.fn()) {
  return renderHook(() =>
    useMention({ api: mentions, device: "thor-a", draft: "@", cursor: 1, enabled: true, onCard: vi.fn(), links: info, onLinked }),
  );
}

const ids = (r: ReturnType<typeof menu>) => (r.result.current.view.kind === "list" ? r.result.current.view.options.map((o) => o.id) : []);

describe("the @ menu with links (ADR-0069)", () => {
  it("lists a tab of another device next to this device's connections", async () => {
    const r = menu(links());
    await waitFor(() => expect(ids(r)).toEqual(["ssh:a", "com:b"]));
  });

  it("offers only the link row for a tab of another device, and quoting rows for the device's own", async () => {
    const r = menu(links());
    await waitFor(() => expect(ids(r)).toContain("com:b"));

    act(() => r.result.current.pick({ id: "com:b", kind: "connection", name: "b-com" }));
    expect(ids(r)).toEqual(["link"]);

    act(() => r.result.current.pick({ id: "ssh:a", kind: "connection", name: "a-ssh" }));
    expect(ids(r)).toEqual(["recent-50", "recent-200", "range", "link"].filter((id) => ids(r).includes(id)));
    expect(ids(r)).toContain("link");
    expect(ids(r)).toContain("range");
  });

  it("shows unlink for a linked connection and calls it", async () => {
    const info = links({ linked: ["com:b"] });
    const onLinked = vi.fn();
    const r = menu(info, onLinked);
    await waitFor(() => expect(ids(r)).toContain("com:b"));

    act(() => r.result.current.pick({ id: "com:b", kind: "connection", name: "b-com" }));
    expect(ids(r)).toEqual(["unlink"]);
    await act(async () => r.result.current.pick({ id: "unlink", kind: "unlink" }));

    expect(info.unlink).toHaveBeenCalledWith("com:b");
    expect(onLinked).toHaveBeenCalled();
  });

  it("disables the link row at the limit and does not call it", async () => {
    const info = links({ linked: ["w", "x", "y", "z"] });
    const r = menu(info);
    await waitFor(() => expect(ids(r)).toContain("com:b"));
    act(() => r.result.current.pick({ id: "com:b", kind: "connection", name: "b-com" }));

    const row = r.result.current.view.kind === "list" ? r.result.current.view.options[0] : undefined;
    expect(row).toMatchObject({ kind: "link", disabled: true });
    await act(async () => r.result.current.pick(row!));

    expect(info.link).not.toHaveBeenCalled();
  });

  it("keeps the word in the draft when the link failed and says so", async () => {
    const info = links({ link: vi.fn(async () => false) });
    const onLinked = vi.fn();
    const r = menu(info, onLinked);
    await waitFor(() => expect(ids(r)).toContain("com:b"));
    act(() => r.result.current.pick({ id: "com:b", kind: "connection", name: "b-com" }));

    await act(async () => r.result.current.pick({ id: "link", kind: "link" }));

    expect(onLinked).not.toHaveBeenCalled();
    expect(r.result.current.view).toMatchObject({ kind: "list", error: "link_failed" });
  });
});

describe("useLinks", () => {
  const api = () => {
    let set: string[] = [];
    return {
      link: vi.fn(async (_k: string, _c: number, id: string) => {
        if (set.length >= 4) {
          throw new Error("full");
        }
        set = [...set, id];
      }),
      unlink: vi.fn(async (_k: string, _c: number, id: string) => {
        set = set.filter((s) => s !== id);
      }),
      linked: vi.fn(async () => set),
    };
  };
  const tabs = [
    { id: "ssh:b", name: "b" },
    { id: "com:c", name: "c" },
  ];

  it("has nothing to offer for the general conversation", () => {
    const a = api();
    const { result } = renderHook(() => useLinks(a, null, null, tabs));
    expect(result.current).toBeUndefined();
  });

  it("reads the set again after a change and hides a link whose tab is gone", async () => {
    const a = api();
    const { result, rerender } = renderHook(({ t }) => useLinks(a, "ssh:a", 0, t), { initialProps: { t: tabs } });
    await waitFor(() => expect(result.current).toBeDefined());

    await act(async () => void (await result.current?.link("ssh:b")));
    await waitFor(() => expect(result.current?.linked).toEqual(["ssh:b"]));

    rerender({ t: [tabs[1]!] });
    expect(result.current?.linked).toEqual([]);
  });

  it("reports a refused link as false and keeps the set", async () => {
    const a = api();
    a.link.mockRejectedValueOnce(new Error("no"));
    const { result } = renderHook(() => useLinks(a, "ssh:a", 0, tabs));
    await waitFor(() => expect(result.current).toBeDefined());

    let done = true;
    await act(async () => {
      done = (await result.current?.link("ssh:b")) ?? true;
    });

    expect(done).toBe(false);
    expect(result.current?.linked).toEqual([]);
  });
});
