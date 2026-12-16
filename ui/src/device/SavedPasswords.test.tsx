import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { SavedPasswordView } from "./api";
import { SavedPasswords } from "./SavedPasswords";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const row = (over: Partial<SavedPasswordView> = {}): SavedPasswordView => ({
  user: "root",
  host: "10.0.0.5",
  port: 22,
  stored: true,
  ...over,
});

function setup(rows: SavedPasswordView[] | Error, remove: (target: SavedPasswordView) => Promise<void> = async () => {}) {
  const api = {
    list: vi.fn(async () => {
      if (rows instanceof Error) {
        throw rows;
      }
      return rows;
    }),
    remove: vi.fn(async (_device: string, target: { user: string; host: string; port: number }) =>
      remove(target as SavedPasswordView),
    ),
  };
  render(<SavedPasswords deviceId="thor-a" api={api} />);
  return api;
}

const section = () => screen.getByRole("group", { name: "Saved SSH passwords" });

describe("SavedPasswords (DESIGN.md 3.7, AC-156)", () => {
  it("asks for this device's list and shows user@host:port, never a password", async () => {
    const api = setup([row(), row({ user: "admin", port: 2222 })]);

    await screen.findByText("root@10.0.0.5:22");
    expect(screen.getByText("admin@10.0.0.5:2222")).toBeTruthy();
    expect(api.list).toHaveBeenCalledWith("thor-a");
    expect(section().querySelector("input[type='password']")).toBeNull();
  });

  it("shows no placeholder text when nothing was saved", async () => {
    setup([]);
    // Wait for the loading to finish — the section renders but has no rows and no placeholder.
    await waitFor(() => expect(within(section()).queryByText("No saved passwords")).toBeNull());
    expect(section().querySelectorAll("li")).toHaveLength(0);
  });

  it("marks an entry the store no longer has, and still lets it be deleted", async () => {
    setup([row({ stored: false })]);

    await screen.findByText("root@10.0.0.5:22");
    expect(within(section()).getByText("Not saved")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Delete the saved password for root@10.0.0.5:22" })).toBeTruthy();
  });

  it("deletes one entry and takes it off the list", async () => {
    const api = setup([row(), row({ user: "admin" })]);
    await screen.findByText("root@10.0.0.5:22");

    fireEvent.click(screen.getByRole("button", { name: "Delete the saved password for root@10.0.0.5:22" }));

    await waitFor(() => expect(screen.queryByText("root@10.0.0.5:22")).toBeNull());
    expect(api.remove).toHaveBeenCalledWith("thor-a", { user: "root", host: "10.0.0.5", port: 22 });
    expect(screen.getByText("admin@10.0.0.5:22")).toBeTruthy();
  });

  it("keeps the entry and says why in words when the delete did not work", async () => {
    setup([row()], async () => {
      throw { message: "the store is locked" };
    });
    await screen.findByText("root@10.0.0.5:22");

    fireEvent.click(screen.getByRole("button", { name: "Delete the saved password for root@10.0.0.5:22" }));

    const alert = await within(section()).findByRole("alert");
    expect(alert.textContent).toBe("The password could not be deleted: the system credential store could not be used.");
    expect(screen.getByText("root@10.0.0.5:22")).toBeTruthy();
  });

  it("says why in words when the list cannot be read", async () => {
    setup(new Error("the store is locked"));

    const alert = await within(section()).findByRole("alert");
    expect(alert.textContent).toBe("The saved passwords could not be read: the system credential store could not be used.");
    expect(alert.textContent).not.toContain("locked");
  });

  it("takes host names as text, never as markup", async () => {
    setup([row({ host: "<img src=x onerror=alert(1)>" })]);
    await screen.findByText("root@<img src=x onerror=alert(1)>:22");
    expect(section().querySelector("img")).toBeNull();
  });

  it("words it in Chinese", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    setup([]);
    expect(screen.getByRole("group", { name: "已保存的 SSH 密码" })).toBeTruthy();
    // Empty list shows no placeholder text.
    await waitFor(() => expect(within(screen.getByRole("group", { name: "已保存的 SSH 密码" })).queryByText("没有保存的密码")).toBeNull());
  });
});
