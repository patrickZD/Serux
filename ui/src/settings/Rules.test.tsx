import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Rules } from "./Rules";
import type { RuleRow, RulesApi, RulesView } from "./rulesApi";

// DESIGN.md 4.8.3, F-PERM-07, T143: the rules of the user, device and session
// layers are listed and can be deleted. Nothing can be added here.

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

const row = (over: Partial<RuleRow> = {}): RuleRow => ({
  id: "user-allow-ls",
  layer: "user",
  decision: "allow",
  console: "linux_shell",
  pattern: "ls *",
  note: null,
  device: null,
  deviceName: null,
  ...over,
});

const view = (rows: RuleRow[], over: Partial<RulesView> = {}): RulesView => ({
  rows,
  builtin: 112,
  problem: null,
  ...over,
});

function api(first: RulesView): RulesApi & { removed: Array<[string, string | null, string]> } {
  let now = first;
  const removed: Array<[string, string | null, string]> = [];
  return {
    removed,
    list: async () => now,
    remove: async (layer, device, id) => {
      removed.push([layer, device, id]);
      now = view(now.rows.filter((r) => r.id !== id), { builtin: now.builtin });
      return now;
    },
  };
}

describe("Rules", () => {
  it("lists the rules by layer, each with its decision and pattern", async () => {
    const a = api(
      view([
        row(),
        row({ id: "dev-ask-df", layer: "device", decision: "ask", pattern: "df *", device: "thor-a", deviceName: "Thor A" }),
        row({ id: "session-allow-mkdir", layer: "session", pattern: "mkdir *" }),
      ]),
    );
    render(<Rules api={a} />);
    expect(await screen.findByText("ls *")).toBeTruthy();
    expect(screen.getByText("df *")).toBeTruthy();
    expect(screen.getByText("mkdir *")).toBeTruthy();
    for (const layer of ["用户", "设备", "会话", "内置"]) {
      expect(screen.getByText(new RegExp(`^${layer}`))).toBeTruthy();
    }
    expect(screen.getByText("Thor A")).toBeTruthy();
    expect(screen.getByText("询问")).toBeTruthy();
  });

  it("counts the built-in rules and has no delete for them", async () => {
    render(<Rules api={api(view([]))} />);
    expect(await screen.findByText(/内置/)).toBeTruthy();
    expect(screen.getByText(/112/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /删除/ })).toBeNull();
  });

  it("has no way to add a rule", async () => {
    render(<Rules api={api(view([row()]))} />);
    await screen.findByText("ls *");
    expect(screen.queryByRole("button", { name: /新增|添加|新建/ })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("deletes after a second click, with the layer and device of the row", async () => {
    const a = api(
      view([row({ id: "dev-ask-df", layer: "device", decision: "ask", pattern: "df *", device: "thor-a", deviceName: "Thor A" })]),
    );
    render(<Rules api={a} />);
    fireEvent.click(await screen.findByRole("button", { name: "删除 df *" }));
    expect(a.removed).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "确认删除 df *" }));
    await waitFor(() => expect(a.removed).toEqual([["device", "thor-a", "dev-ask-df"]]));
    await waitFor(() => expect(screen.queryByText("df *")).toBeNull());
  });

  it("the second step can be cancelled", async () => {
    const a = api(view([row()]));
    render(<Rules api={a} />);
    fireEvent.click(await screen.findByRole("button", { name: "删除 ls *" }));
    fireEvent.click(screen.getByRole("button", { name: "取消" }));
    expect(screen.getByRole("button", { name: "删除 ls *" })).toBeTruthy();
    expect(a.removed).toEqual([]);
  });

  it("says why a deletion failed and keeps the row", async () => {
    const a: RulesApi = {
      list: async () => view([row()]),
      remove: async () => {
        throw { kind: "audit" };
      },
    };
    render(<Rules api={a} />);
    fireEvent.click(await screen.findByRole("button", { name: "删除 ls *" }));
    fireEvent.click(screen.getByRole("button", { name: "确认删除 ls *" }));
    const alert = await screen.findByRole("alert");
    expect(within(alert).getByText(/审计/)).toBeTruthy();
    expect(screen.getByText("ls *")).toBeTruthy();
  });

  it("shows a problem with the rules file", async () => {
    render(<Rules api={api(view([], { problem: "not toml" }))} />);
    expect(await screen.findByRole("alert")).toBeTruthy();
  });

  it("reads the list once on mount", async () => {
    const list = vi.fn(async () => view([row()]));
    render(<Rules api={{ list, remove: async () => view([]) }} />);
    await screen.findByText("ls *");
    expect(list).toHaveBeenCalledTimes(1);
  });
});
