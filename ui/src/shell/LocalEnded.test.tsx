import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { LocalEnded } from "./LocalEnded";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

function setup(over: Partial<Parameters<typeof LocalEnded>[0]> = {}) {
  const props = {
    exitCode: 3 as number | null,
    busy: false,
    failure: null as string | null,
    onRestart: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  render(<LocalEnded {...props} />);
  return props;
}

const card = () => screen.getByRole("alert");

describe("LocalEnded (DESIGN.md 3.1.18, AC-151)", () => {
  it("says the shell exited and with which code", () => {
    setup({ exitCode: 3 });

    expect(card().textContent).toContain("Exited, exit code 3");
  });

  it("shows an exit code of 0 as 0", () => {
    setup({ exitCode: 0 });

    expect(card().textContent).toContain("Exited, exit code 0");
  });

  it("only says it exited when the system gave no code, and never a code of 0", () => {
    setup({ exitCode: null });

    expect(card().textContent).toContain("Exited");
    expect(card().textContent).not.toMatch(/exit code/i);
    expect(card().textContent).not.toContain("0");
  });

  it("words it in Chinese too", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    cleanup();
    setup({ exitCode: 3 });

    expect(card().textContent).toContain("已退出，退出码 3");
  });

  it("offers R to start again and Enter to close, and nothing to save", () => {
    setup();

    const keys = Array.from(card().querySelectorAll("kbd")).map((k) => k.textContent);
    expect(keys).toEqual(["R", "Enter"]);
    expect(screen.queryByText(/save/i)).toBeNull();
    expect(screen.queryByRole("button", { name: /save/i })).toBeNull();
  });

  it("starts again from the primary button, and closes from the other", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Restart" }));
    fireEvent.click(screen.getByRole("button", { name: "Close tab" }));

    expect(p.onRestart).toHaveBeenCalledTimes(1);
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it("disables the restart button while it starts, and says so", () => {
    const p = setup({ busy: true });

    const button = screen.getByRole("button", { name: "Restarting" }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    fireEvent.click(button);
    expect(p.onRestart).not.toHaveBeenCalled();
  });

  it("shows why the last restart did not work, and keeps the tab", () => {
    setup({ failure: "Could not start the shell. It may have been moved or removed." });

    expect(card().textContent).toContain("Could not start the shell. It may have been moved or removed.");
    expect(screen.getByRole("button", { name: "Restart" })).toBeTruthy();
  });

  it("does not take the focus, so the keys reach the terminal's own handler", () => {
    const before = document.activeElement;
    setup();
    expect(document.activeElement).toBe(before);
  });
});
