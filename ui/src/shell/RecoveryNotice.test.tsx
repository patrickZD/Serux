import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { RecoveryNotice } from "./RecoveryNotice";

// The Tauri bridge is a fake that returns what the test sets. These tests check
// what the user sees, not the command itself.
const { control } = vi.hoisted(() => ({
  control: {
    notice: { interrupted: [], unrecoverable: [] } as {
      interrupted: Array<{ name: string; device: string }>;
      unrecoverable: string[];
    },
    fail: false,
    calls: 0,
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string): Promise<unknown> => {
    control.calls += 1;
    if (cmd !== "take_recovery_notice") {
      return Promise.reject(new Error(`unexpected command ${cmd}`));
    }
    return control.fail ? Promise.reject(new Error("backend gone")) : Promise.resolve(control.notice);
  },
}));

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => {
  // No `globals` in the vitest config, so testing-library does not unmount for us.
  cleanup();
  control.notice = { interrupted: [], unrecoverable: [] };
  control.fail = false;
  control.calls = 0;
});

const crashed = {
  interrupted: [
    { name: "20261117-130405-thor-a-k3x9q2", device: "thor-a" },
    { name: "20261116-080000-orin-b7m2p1", device: "orin-b" },
  ],
  unrecoverable: [] as string[],
};

describe("RecoveryNotice", () => {
  it("shows nothing after a clean start", async () => {
    render(<RecoveryNotice />);

    await waitFor(() => expect(control.calls).toBe(1));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("lists every session that was cut short, by device", async () => {
    control.notice = crashed;
    render(<RecoveryNotice />);

    const alert = await screen.findByRole("alert");

    expect(alert.textContent).toContain("thor-a");
    expect(alert.textContent).toContain("orin-b");
  });

  it("tells the user that unrecoverable sessions need attention", async () => {
    control.notice = { interrupted: [], unrecoverable: ["20261115-100000-thor-a-zzzzzz"] };
    render(<RecoveryNotice />);

    const alert = await screen.findByRole("alert");

    expect(alert.textContent).toContain("20261115-100000-thor-a-zzzzzz");
  });

  it("goes away when the user dismisses it", async () => {
    control.notice = crashed;
    render(<RecoveryNotice />);
    await screen.findByRole("alert");

    fireEvent.click(screen.getByRole("button"));

    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("asks the backend only once, so a re-render does not bring it back", async () => {
    control.notice = crashed;
    const { rerender } = render(<RecoveryNotice />);
    await screen.findByRole("alert");

    rerender(<RecoveryNotice />);

    expect(control.calls).toBe(1);
  });

  it("stays quiet when the backend cannot be asked", async () => {
    control.fail = true;
    render(<RecoveryNotice />);

    await waitFor(() => expect(control.calls).toBe(1));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("uses the chosen language for its own text", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    control.notice = crashed;
    render(<RecoveryNotice />);

    const alert = await screen.findByRole("alert");

    expect(alert.textContent).toMatch(/[一-鿿]/);
  });
});
