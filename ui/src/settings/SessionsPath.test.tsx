import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { SessionsPath } from "./SessionsPath";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const setup = (over: Partial<Parameters<typeof SessionsPath>[0]> = {}) => {
  const props = {
    id: "p",
    path: "/h/sessions",
    custom: false,
    pick: vi.fn(async (): Promise<string | null> => "/data/rec"),
    choose: vi.fn<(dir: string | null) => Promise<void>>(async () => {}),
    ...over,
  };
  render(
    <>
      <label htmlFor="p">Save location</label>
      <SessionsPath {...props} />
    </>,
  );
  return props;
};

describe("SessionsPath (DESIGN.md 4.13.1)", () => {
  it("shows the path read-only with a Browse button and no reset while it is the default", () => {
    setup();

    const input = screen.getByLabelText("Save location") as HTMLInputElement;
    expect(input.value).toBe("/h/sessions");
    expect(input.readOnly).toBe(true);
    expect(screen.getByRole("button", { name: "Browse…" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Reset to default" })).toBeNull();
  });

  it("saves the folder the picker returns and then says the old records stay", async () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));

    await waitFor(() => expect(p.choose).toHaveBeenCalledWith("/data/rec"));
    expect(await screen.findByText("Existing records stay where they are and are not moved.")).toBeTruthy();
  });

  it("does nothing when the picker is closed", async () => {
    const p = setup({ pick: vi.fn(async () => null) });

    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));

    await waitFor(() => expect(p.pick).toHaveBeenCalled());
    expect(p.choose).not.toHaveBeenCalled();
    expect(screen.queryByText(/Existing records stay/)).toBeNull();
  });

  it("shows a translated reason when the folder is refused, and no moved note", async () => {
    const p = setup({
      choose: vi.fn(async () => {
        throw { message: "invalid input: sessionsDir.notWritable" };
      }),
    });

    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));

    expect((await screen.findByRole("alert")).textContent).toBe("That folder is not writable.");
    expect(p.choose).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/Existing records stay/)).toBeNull();
  });

  it("shows an unknown failure as it came", async () => {
    setup({
      choose: vi.fn(async () => {
        throw new Error("could not read or save the settings");
      }),
    });

    fireEvent.click(screen.getByRole("button", { name: "Browse…" }));

    expect((await screen.findByRole("alert")).textContent).toBe("could not read or save the settings");
  });

  it("offers Reset to default for a custom folder and resets with null", async () => {
    const p = setup({ custom: true, path: "/data/rec" });

    fireEvent.click(screen.getByRole("button", { name: "Reset to default" }));

    await waitFor(() => expect(p.choose).toHaveBeenCalledWith(null));
    expect(await screen.findByText("Existing records stay where they are and are not moved.")).toBeTruthy();
  });
});
