import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Prompt } from "./api";
import { SavePasswordPrompt } from "./SavePasswordPrompt";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const offer = (over: Partial<Extract<Prompt, { kind: "savePassword" }>> = {}) =>
  ({
    kind: "savePassword",
    promptId: "p3",
    connectionId: "ssh:thor",
    user: "root",
    host: "192.168.1.10",
    port: 22,
    ...over,
  }) as Extract<Prompt, { kind: "savePassword" }>;

function setup(prompt = offer()) {
  const onDecide = vi.fn();
  render(<SavePasswordPrompt prompt={prompt} onDecide={onDecide} />);
  return { onDecide };
}

const dialog = () => screen.getByRole("dialog");

describe("SavePasswordPrompt (DESIGN.md 4.14.2, AC-154)", () => {
  it("asks about user@host, and adds the port only when it is not 22", () => {
    setup();
    expect(screen.getByRole("dialog", { name: "Save the password for root@192.168.1.10?" })).toBeTruthy();
    cleanup();

    setup(offer({ port: 2222 }));
    expect(screen.getByRole("dialog", { name: "Save the password for root@192.168.1.10:2222?" })).toBeTruthy();
  });

  it("says where the password goes and shows no password", () => {
    setup();
    expect(dialog().textContent).toContain(
      "The password is kept in the system credential store. Serux keeps no copy of its own.",
    );
    expect(dialog().querySelector("input[type='password']")).toBeNull();
  });

  it("puts the focus on Do not save, so a stray Enter saves nothing", () => {
    setup();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Do not save" }));
  });

  it("saves on Save and not on Do not save", () => {
    const first = setup();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(first.onDecide).toHaveBeenCalledWith(true, false);
    cleanup();

    const second = setup();
    fireEvent.click(screen.getByRole("button", { name: "Do not save" }));
    expect(second.onDecide).toHaveBeenCalledWith(false, false);
  });

  it("takes Escape as Do not save", () => {
    const { onDecide } = setup();
    fireEvent.keyDown(dialog(), { key: "Escape" });
    expect(onDecide).toHaveBeenCalledWith(false, false);
  });

  it("passes on Do not ask again with either button", () => {
    for (const button of ["Save", "Do not save"]) {
      const { onDecide } = setup();
      fireEvent.click(screen.getByRole("checkbox", { name: "Do not ask again" }));
      fireEvent.click(screen.getByRole("button", { name: button }));
      expect(onDecide).toHaveBeenCalledWith(button === "Save", true);
      cleanup();
    }
  });

  it("decides once: a second click or Escape after a click does nothing", () => {
    const { onDecide } = setup();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(screen.getByRole("button", { name: "Do not save" }));
    fireEvent.keyDown(dialog(), { key: "Escape" });
    expect(onDecide).toHaveBeenCalledTimes(1);
  });

  it("shows a host name as text, never as markup", () => {
    setup(offer({ host: "<img src=x onerror=alert(1)>" }));
    expect(dialog().querySelector("img")).toBeNull();
  });

  it("words it in Chinese", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    setup();
    expect(screen.getByRole("dialog", { name: "要保存 root@192.168.1.10 的口令吗？" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "不保存" })).toBeTruthy();
  });
});
