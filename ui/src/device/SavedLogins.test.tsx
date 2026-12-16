import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { SavedLoginView } from "./api";
import { SavedLogins } from "./SavedLogins";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const row = (over: Partial<SavedLoginView> = {}): SavedLoginView => ({
  user: "root",
  stored: true,
  ...over,
});

function setup(rows: SavedLoginView[] | Error, remove: (user: string) => Promise<void> = async () => {}) {
  const api = {
    list: vi.fn(async () => {
      if (rows instanceof Error) {
        throw rows;
      }
      return rows;
    }),
    remove: vi.fn(async (_device: string, user: string) => remove(user)),
  };
  render(<SavedLogins deviceId="thor-a" api={api} />);
  return api;
}

const section = () => screen.getByRole("group", { name: "Saved serial login passwords" });

describe("SavedLogins (ADR-0051, DESIGN.md 3.7)", () => {
  it("asks for this device's list and shows the user names, never a password", async () => {
    const api = setup([row(), row({ user: "admin" })]);

    await screen.findByText("root");
    expect(screen.getByText("admin")).toBeTruthy();
    expect(api.list).toHaveBeenCalledWith("thor-a");
    expect(section().querySelector("input[type='password']")).toBeNull();
  });

  it("shows no placeholder text when nothing was saved", async () => {
    setup([]);
    // Wait for the loading to finish — the section renders but has no rows and no placeholder.
    await waitFor(() => expect(within(section()).queryByText("No saved serial login passwords")).toBeNull());
    expect(section().querySelectorAll("li")).toHaveLength(0);
  });

  it("marks an entry the store no longer has, and still lets it be deleted", async () => {
    setup([row({ stored: false })]);

    await screen.findByText("root");

    expect(screen.getByText("Not saved")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Delete the saved login password of root" })).toBeTruthy();
  });

  it("deletes one entry and takes it off the list, asking nothing", async () => {
    const api = setup([row(), row({ user: "admin" })]);
    await screen.findByText("root");

    fireEvent.click(screen.getByRole("button", { name: "Delete the saved login password of root" }));

    await waitFor(() => expect(screen.queryByText("root")).toBeNull());
    expect(api.remove).toHaveBeenCalledWith("thor-a", "root");
    expect(screen.getByText("admin")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps the entry and says so when the store will not delete it", async () => {
    setup([row()], () => Promise.reject(new Error("locked")));
    await screen.findByText("root");

    fireEvent.click(screen.getByRole("button", { name: "Delete the saved login password of root" }));

    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByText("root")).toBeTruthy();
  });

  it("says so when the list cannot be read", async () => {
    setup(new Error("locked"));
    expect(await screen.findByRole("alert")).toBeTruthy();
  });
});
