import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TaskTimelineList } from "./TaskTimelineList";
import type { Timeline, TimelineRow } from "./taskTimeline";

// DESIGN.md 3.6.4, AC-208: a list of summaries. Commands are text (RL-15); nothing here shows
// an output.

const HTML = "<img src=x onerror=alert(1)>";

const action = (over: Partial<Extract<TimelineRow, { kind: "action" }>> = {}): TimelineRow => ({
  kind: "action",
  itemId: 5,
  callId: "c5",
  command: "uptime",
  risk: "R0",
  decision: "规则 r1",
  state: "succeeded",
  exitCode: 0,
  durationMs: 12,
  connection: "Thor A",
  viaExec: false,
  ...over,
});

const timeline = (rows: TimelineRow[], skills: string[] = []): Timeline => ({ skills, rows });

beforeEach(async () => {
  localStorage.clear();
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const noop = () => undefined;
const list = () => screen.getByRole("list", { name: /Task timeline/ });

describe("TaskTimelineList", () => {
  it("titles the list with the Skills of the turn, or says only Task timeline", () => {
    const { rerender } = render(<TaskTimelineList timeline={timeline([], [])} onJumpChat={noop} />);
    expect(screen.getByText("Task timeline")).toBeTruthy();
    rerender(<TaskTimelineList timeline={timeline([], ["triage", "boot"])} onJumpChat={noop} />);
    expect(screen.getByText("Task timeline · triage, boot")).toBeTruthy();
  });

  it("shows an action with its command, level, state, exit code and time", () => {
    render(<TaskTimelineList timeline={timeline([action()])} onJumpChat={noop} />);
    const text = list().textContent ?? "";
    expect(text).toContain("uptime");
    expect(text).toContain("R0");
    expect(text).toContain("0.01 s");
    expect(text).toContain("exit 0");
  });

  it("does not show an exit code that is not there as 0 (RL-09)", () => {
    render(<TaskTimelineList timeline={timeline([action({ exitCode: null, state: "completed" })])} onJumpChat={noop} />);
    expect(list().textContent).not.toContain("exit");
  });

  it("draws a command with HTML in it as text", () => {
    const { container } = render(
      <TaskTimelineList timeline={timeline([action({ command: HTML })])} onJumpChat={noop} />,
    );
    expect(container.querySelector("img")).toBeNull();
    expect(list().textContent).toContain(HTML);
  });

  it("lists the other event kinds by what they are", () => {
    const rows: TimelineRow[] = [
      { kind: "skill", itemId: 2, name: "triage" },
      { kind: "reference", itemId: 1, source: "file" },
      { kind: "user_action", itemId: 3, state: "waiting" },
      { kind: "question", itemId: 4, state: "skipped" },
    ];
    render(<TaskTimelineList timeline={timeline(rows)} onJumpChat={noop} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(4);
    const text = list().textContent ?? "";
    expect(text).toContain("Skill triage");
    expect(text).toContain("File");
    expect(text).toContain("Waiting for you");
    expect(text).toContain("Skipped");
  });

  it("jumps to the step row of the item", () => {
    const onJumpChat = vi.fn();
    render(<TaskTimelineList timeline={timeline([action()])} onJumpChat={onJumpChat} />);
    fireEvent.click(screen.getByRole("button", { name: "Go to conversation" }));
    expect(onJumpChat).toHaveBeenCalledWith(5);
  });

  it("copies the command of an action", () => {
    const onCopy = vi.fn();
    render(<TaskTimelineList timeline={timeline([action()])} onJumpChat={noop} onCopy={onCopy} />);
    fireEvent.click(screen.getByRole("button", { name: "Copy command" }));
    expect(onCopy).toHaveBeenCalledWith("uptime");
  });

  it("offers the terminal jump only when the panel can do it, and only for an action with a command", () => {
    const { rerender } = render(<TaskTimelineList timeline={timeline([action()])} onJumpChat={noop} />);
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
    const onJumpTerminal = vi.fn();
    rerender(<TaskTimelineList timeline={timeline([action()])} onJumpChat={noop} onJumpTerminal={onJumpTerminal} />);
    fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));
    expect(onJumpTerminal).toHaveBeenCalledWith("uptime");
    rerender(
      <TaskTimelineList timeline={timeline([action({ command: "" })])} onJumpChat={noop} onJumpTerminal={onJumpTerminal} />,
    );
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
  });

  it("has no copy button on a row that is not an action", () => {
    render(<TaskTimelineList timeline={timeline([{ kind: "skill", itemId: 2, name: "triage" }])} onJumpChat={noop} onCopy={noop} />);
    expect(screen.queryByRole("button", { name: "Copy command" })).toBeNull();
  });

  it("labels a command the person ran themselves and shows its code and time", () => {
    const row: TimelineRow = { kind: "person_run", itemId: 7, command: "uname -a", exitCode: 0, durationMs: 1500 };
    render(<TaskTimelineList timeline={timeline([row])} onJumpChat={noop} />);
    const text = list().textContent ?? "";
    expect(text).toContain("You ran");
    expect(text).toContain("uname -a");
    expect(text).toContain("exit 0");
    expect(text).toContain("1.50 s");
  });

  it("shows no exit code for a run that had none", () => {
    const row: TimelineRow = { kind: "person_run", itemId: 7, command: "ls", exitCode: null, durationMs: 20 };
    render(<TaskTimelineList timeline={timeline([row])} onJumpChat={noop} />);
    expect(list().textContent ?? "").not.toContain("exit");
  });
});

// DESIGN.md 3.6.4 (2026-12-09(c)): target and decision are drawn; the jump depends on the channel.
describe("TaskTimelineList: target, decision and channel", () => {
  it("draws the target and the decision of an action", () => {
    render(<TaskTimelineList timeline={timeline([action()])} onJumpChat={noop} />);
    const text = list().textContent ?? "";
    expect(text).toContain("Thor A");
    expect(text).toContain("规则 r1");
  });

  it("draws neither when the row has none", () => {
    render(<TaskTimelineList timeline={timeline([action({ connection: null, decision: null })])} onJumpChat={noop} />);
    expect(list().querySelector(".srx-ai__tl-target")).toBeNull();
    expect(list().querySelector(".srx-ai__tl-decision")).toBeNull();
  });

  it("offers View on the Agent page, not Go to terminal, for an exec action", () => {
    const onViewMirror = vi.fn();
    render(
      <TaskTimelineList
        timeline={timeline([action({ viaExec: true })])}
        onJumpChat={noop}
        onJumpTerminal={noop}
        onViewMirror={onViewMirror}
      />,
    );
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "View on the Agent page" }));
    expect(onViewMirror).toHaveBeenCalledWith("c5");
  });

  it("offers Go to terminal, not the mirror bar, for a terminal action", () => {
    render(
      <TaskTimelineList
        timeline={timeline([action({ viaExec: false })])}
        onJumpChat={noop}
        onJumpTerminal={noop}
        onViewMirror={noop}
      />,
    );
    expect(screen.getByRole("button", { name: "Go to terminal" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "View on the Agent page" })).toBeNull();
  });

  it("falls back to Go to terminal for a no-channel action when the tab has no mirror bar (serial)", () => {
    render(
      <TaskTimelineList timeline={timeline([action({ viaExec: true })])} onJumpChat={noop} onJumpTerminal={noop} />,
    );
    expect(screen.getByRole("button", { name: "Go to terminal" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "View on the Agent page" })).toBeNull();
  });

  it("shows the name of the target, not its id, when the panel can name it", () => {
    render(
      <TaskTimelineList
        timeline={timeline([action({ connection: "ssh:10-0-0-1" })])}
        onJumpChat={noop}
        connectionName={(id) => (id === "ssh:10-0-0-1" ? "Thor A" : null)}
      />,
    );
    expect(list().querySelector(".srx-ai__tl-target")?.textContent).toBe("Thor A");
  });
});
