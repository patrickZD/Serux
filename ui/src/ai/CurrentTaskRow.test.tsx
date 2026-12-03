import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { CurrentTaskRow } from "./CurrentTaskRow";
import type { CurrentTask as Task } from "./currentTask";

// DESIGN.md 3.6.4, AC-207: one row above the box while a turn runs. The command is text (RL-15);
// the stop button is the same `ai.stop` as the one under the box (RL-05).

const HTML = "<img src=x onerror=alert(1)>";

const running = (over: Partial<Task> = {}): Task => ({
  skill: null,
  action: { callId: "c1", command: "ls /", risk: "R1" },
  ...over,
});

beforeEach(async () => {
  vi.useFakeTimers();
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("CurrentTaskRow", () => {
  it("shows the command, the target and the risk level of the action", () => {
    render(<CurrentTaskRow task={running()} target="Thor" onStop={() => undefined} />);
    const row = screen.getByRole("region", { name: "当前任务" });
    expect(row.textContent).toContain("ls /");
    expect(row.textContent).toContain("Thor");
    expect(row.textContent).toContain("R1");
  });

  it("shows the Skill name when one was loaded", () => {
    render(<CurrentTaskRow task={running({ skill: "triage" })} target={null} onStop={() => undefined} />);
    expect(screen.getByRole("region", { name: "当前任务" }).textContent).toContain("triage");
  });

  it("between two actions shows the Skill, the time and the stop button only", () => {
    render(<CurrentTaskRow task={{ skill: "triage", action: null }} target="Thor" onStop={() => undefined} />);
    const row = screen.getByRole("region", { name: "当前任务" });
    expect(row.textContent).toContain("triage");
    expect(row.textContent).not.toContain("Thor");
    expect(screen.getByRole("button", { name: "停止当前任务" })).toBeTruthy();
  });

  it("leaves the risk out while nobody has said it", () => {
    const task = running({ action: { callId: "c1", command: "ls /", risk: null } });
    render(<CurrentTaskRow task={task} target="Thor" onStop={() => undefined} />);
    expect(screen.getByRole("region", { name: "当前任务" }).textContent).not.toContain("R0");
  });

  it("counts the elapsed seconds in the window", () => {
    render(<CurrentTaskRow task={running()} target={null} onStop={() => undefined} />);
    expect(screen.getByRole("timer").textContent).toBe("0:00");
    act(() => {
      vi.advanceTimersByTime(65_000);
    });
    expect(screen.getByRole("timer").textContent).toBe("1:05");
  });

  it("the stop button calls the one stop action", () => {
    const onStop = vi.fn();
    render(<CurrentTaskRow task={running()} target={null} onStop={onStop} />);
    fireEvent.click(screen.getByRole("button", { name: "停止当前任务" }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it("draws a command with HTML in it as text", () => {
    const task = running({ action: { callId: "c1", command: HTML, risk: "R0" } });
    const { container } = render(<CurrentTaskRow task={task} target={null} onStop={() => undefined} />);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByRole("region", { name: "当前任务" }).textContent).toContain(HTML);
  });
});
