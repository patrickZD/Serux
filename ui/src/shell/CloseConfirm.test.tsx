import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { CloseConfirm } from "./CloseConfirm";
import { isRunning, targetLine } from "./closeRules";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const one = [{ name: "n60-com", detail: "COM9 (USB-SERIAL CH340)" }];

const setup = (over: Partial<Parameters<typeof CloseConfirm>[0]> = {}) => {
  const props = {
    scope: "tab" as const,
    items: one,
    onConfirm: vi.fn(),
    onCancel: vi.fn(),
    ...over,
  };
  render(<CloseConfirm {...props} />);
  return props;
};

describe("isRunning (DESIGN.md 3.1.16)", () => {
  it("is true for connected, connecting and reconnecting and false for the rest", () => {
    expect(["connected", "connecting", "reconnecting"].map((s) => isRunning(s as never))).toEqual([true, true, true]);
    expect(["disconnected", "error"].map((s) => isRunning(s as never))).toEqual([false, false]);
  });
});

describe("targetLine", () => {
  it("names the port with its description when one is known", () => {
    expect(targetLine("serial", "COM9", [{ name: "COM9", description: "USB-SERIAL CH340" }])).toBe(
      "COM9 (USB-SERIAL CH340)",
    );
  });

  it("names the port alone when the description is empty or the port is not listed", () => {
    expect(targetLine("serial", "COM9", [{ name: "COM9", description: "" }])).toBe("COM9");
    expect(targetLine("serial", "COM9", [])).toBe("COM9");
  });

  it("gives a local terminal's program as it is, even when a port happens to have that name", () => {
    expect(targetLine("local", "pwsh.exe", [])).toBe("pwsh.exe");
    expect(targetLine("local", "COM9", [{ name: "COM9", description: "USB-SERIAL CH340" }])).toBe("COM9");
  });

  it("gives an SSH target as it is", () => {
    expect(targetLine("ssh", "root@10.0.0.5:22", [])).toBe("root@10.0.0.5:22");
  });
});

describe("CloseConfirm for one tab", () => {
  it("asks whether to close the tab and shows its name and its port line", () => {
    setup();

    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("This session is running. Close this tab anyway?");
    expect(dialog.textContent).toContain("n60-com");
    expect(dialog.textContent).toContain("COM9 (USB-SERIAL CH340)");
  });

  it("has a header with an icon and a close button that cancels", () => {
    const p = setup();

    expect(screen.getByRole("heading", { name: "Close session" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss this question" }));

    expect(p.onCancel).toHaveBeenCalledTimes(1);
    expect(p.onConfirm).not.toHaveBeenCalled();
  });

  it("focuses Cancel, so that Enter cancels", () => {
    setup();

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  });

  it("cancels on Escape", () => {
    const p = setup();

    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });

    expect(p.onCancel).toHaveBeenCalledTimes(1);
    expect(p.onConfirm).not.toHaveBeenCalled();
  });

  it("closes only when the Close button is pressed, without the box ticked", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(p.onConfirm).toHaveBeenCalledWith(false);
    expect(p.onCancel).not.toHaveBeenCalled();
  });

  it("passes on that the person does not want to be asked again", () => {
    const p = setup();

    fireEvent.click(screen.getByLabelText("Don't ask again"));
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(p.onConfirm).toHaveBeenCalledWith(true);
  });

  it("does not take a ticked box with it when cancelled", () => {
    const p = setup();

    fireEvent.click(screen.getByLabelText("Don't ask again"));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(p.onCancel).toHaveBeenCalledTimes(1);
    expect(p.onConfirm).not.toHaveBeenCalled();
  });

  it("does not confirm when Enter is pressed in the box", () => {
    const p = setup();

    fireEvent.keyDown(screen.getByLabelText("Don't ask again"), { key: "Enter" });

    expect(p.onConfirm).not.toHaveBeenCalled();
  });

  it("shows a name as text and never as markup", () => {
    setup({ items: [{ name: "<img src=x onerror=alert(1)>", detail: "COM1" }] });

    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
    expect(document.querySelector("img")).toBeNull();
  });
});

describe("CloseConfirm for the window", () => {
  const two = [
    { name: "n60-com", detail: "COM9" },
    { name: "thor-ssh", detail: "root@10.0.0.5:22" },
  ];

  it("asks once for all running sessions and lists their names", () => {
    setup({ scope: "exit", items: two });

    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("2 sessions are running. Quit anyway?");
    expect(dialog.textContent).toContain("n60-com");
    expect(dialog.textContent).toContain("thor-ssh");
    expect(screen.getByRole("button", { name: "Quit" })).toBeTruthy();
  });

  it("says it in the singular for one session", () => {
    setup({ scope: "exit", items: [two[0] as (typeof two)[0]] });

    expect(screen.getByRole("alertdialog").textContent).toContain("1 session is running. Quit anyway?");
  });

  it("quits only when Quit is pressed", () => {
    const p = setup({ scope: "exit", items: two });

    fireEvent.click(screen.getByRole("button", { name: "Quit" }));

    expect(p.onConfirm).toHaveBeenCalledWith(false);
  });
});

describe("CloseConfirm in Chinese", () => {
  it("words the question as the maintainers asked", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    setup();

    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("此会话正在运行，仍要关闭此标签吗？");
    expect(screen.getByRole("button", { name: "关闭" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "取消" })).toBeTruthy();
    expect(screen.getByLabelText("不再询问")).toBeTruthy();
  });

  it("words the question for the window", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    setup({ scope: "exit", items: [...one, { name: "b", detail: "COM1" }] });

    expect(screen.getByRole("alertdialog").textContent).toContain("2 个会话正在运行，仍要退出吗？");
  });
});
