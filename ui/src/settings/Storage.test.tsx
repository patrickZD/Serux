import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { CleanedView, UsageView } from "./storageApi";
import { formatBytes, Storage } from "./Storage";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const usage = (over: Partial<UsageView> = {}): UsageView => ({
  sessions: 12,
  bytes: 1_288_490_189,
  expiredSessions: 5,
  expiredBytes: 524_288_000,
  conversations: 3,
  conversationBytes: 20_480,
  expiredConversations: 0,
  expiredConversationBytes: 0,
  ...over,
});

const cleaned = (over: Partial<CleanedView> = {}): CleanedView => ({
  removed: 5,
  freedBytes: 524_288_000,
  failed: [],
  removedConversations: 0,
  freedConversationBytes: 0,
  ...over,
});

const setup = (over: Partial<Parameters<typeof Storage>[0]> = {}) => {
  const props = {
    retention: "30d" as const,
    conversationRetention: "30d" as const,
    readUsage: vi.fn(async () => usage()),
    clean: vi.fn(async () => cleaned()),
    ...over,
  };
  render(<Storage {...props} />);
  return props;
};

describe("formatBytes", () => {
  it.each([
    [0, "0 B"],
    [1, "1 B"],
    [1023, "1023 B"],
    [1024, "1.0 KB"],
    [1536, "1.5 KB"],
    [1_048_576, "1.0 MB"],
    [1_288_490_189, "1.2 GB"],
    [5_497_558_138_880, "5.0 TB"],
  ])("writes %d as %s", (bytes, text) => {
    expect(formatBytes(bytes)).toBe(text);
  });

  it("does not show a fraction for whole bytes, and rounds down so it never claims more than there is", () => {
    expect(formatBytes(1_048_575)).toBe("1023.9 KB");
  });
});

describe("Storage usage", () => {
  it("shows how many sessions are stored and how much room they take", async () => {
    setup();

    expect(await screen.findByText("1.2 GB")).toBeTruthy();
    expect(screen.getByText("12 sessions")).toBeTruthy();
  });

  it("says one session in the singular", async () => {
    setup({ readUsage: vi.fn(async () => usage({ sessions: 1, bytes: 10 })) });

    expect(await screen.findByText("1 session")).toBeTruthy();
  });

  it("shows nothing but a wait mark while it is being counted", () => {
    setup({ readUsage: vi.fn(() => new Promise<UsageView>(() => {})) });

    expect(screen.getByText("Counting…")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Clean up now" })).toBeNull();
  });

  it("says it could not be counted, and keeps the rest of the page, when the count fails", async () => {
    setup({ readUsage: vi.fn(async () => Promise.reject(new Error("could not read or clean the stored sessions"))) });

    expect(await screen.findByText("could not read or clean the stored sessions")).toBeTruthy();
  });

  it("counts once when it opens, not on every redraw", async () => {
    const p = setup();
    await screen.findByText("1.2 GB");

    expect(p.readUsage).toHaveBeenCalledTimes(1);
  });

  it("counts again when the retention is changed, since what is old changed", async () => {
    const readUsage = vi.fn(async () => usage());
    const view = render(<Storage retention="30d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);
    await screen.findByText("1.2 GB");

    view.rerender(<Storage retention="7d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);

    await waitFor(() => expect(readUsage).toHaveBeenCalledTimes(2));
  });

  it("ignores an answer that arrives after it was closed", async () => {
    let answer: (u: UsageView) => void = () => {};
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = render(
      <Storage retention="30d" conversationRetention="30d" readUsage={() => new Promise<UsageView>((r) => (answer = r))} clean={vi.fn()} />,
    );
    view.unmount();

    answer(usage());
    await Promise.resolve();

    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });

  it("does not show an answer for a retention that is no longer the one chosen", async () => {
    const answers: Array<(u: UsageView) => void> = [];
    const readUsage = vi.fn(() => new Promise<UsageView>((r) => answers.push(r)));
    const view = render(<Storage retention="30d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);
    view.rerender(<Storage retention="7d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);

    // The first count finishes last, after the second one.
    answers[1]?.(usage({ sessions: 2, expiredSessions: 2 }));
    await screen.findByText("2 sessions");
    await act(async () => answers[0]?.(usage({ sessions: 99, expiredSessions: 99 })));

    expect(screen.getByText("2 sessions")).toBeTruthy();
    expect(screen.queryByText("99 sessions")).toBeNull();
  });

  it("does not show a failure for a count that is no longer the newest", async () => {
    const settle: Array<{ ok: (u: UsageView) => void; fail: (e: Error) => void }> = [];
    const readUsage = vi.fn(() => new Promise<UsageView>((ok, fail) => settle.push({ ok, fail })));
    const view = render(<Storage retention="30d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);
    view.rerender(<Storage retention="7d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />);

    settle[1]?.ok(usage({ sessions: 4 }));
    await screen.findByText("4 sessions");
    await act(async () => settle[0]?.fail(new Error("an old failure")));

    expect(screen.queryByText("an old failure")).toBeNull();
    expect(screen.getByText("4 sessions")).toBeTruthy();
  });
});

describe("Storage clean-up", () => {
  const button = () => screen.getByRole("button", { name: "Clean up now" }) as HTMLButtonElement;

  it("is available when some sessions are past the retention", async () => {
    setup();
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(false);
  });

  it("is off when nothing is past the retention", async () => {
    setup({ readUsage: vi.fn(async () => usage({ expiredSessions: 0, expiredBytes: 0 })) });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(true);
  });

  it("is off when records are kept for good, and says why", async () => {
    setup({
      retention: "never",
      conversationRetention: "never",
      readUsage: vi.fn(async () => usage({ expiredSessions: 0, expiredBytes: 0 })),
    });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(true);
    expect(screen.getByText("Records are kept for good, so there is nothing to clean up.")).toBeTruthy();
  });

  it("asks first, saying how many sessions and how much room, and that it cannot be undone", async () => {
    const p = setup();
    await screen.findByText("1.2 GB");

    fireEvent.click(button());

    const dialog = screen.getByRole("alertdialog");
    // One line per kind says how many and how much; the sentence above says it is final.
    expect(within(dialog).getByText("5 sessions, 500.0 MB")).toBeTruthy();
    expect(within(dialog).getByText(/older than the retention/).textContent).toMatch(/cannot be undone/i);
    expect(p.clean).not.toHaveBeenCalled();
  });

  it("puts the focus on Cancel, so the safe choice is the one a stray Enter makes", async () => {
    setup();
    await screen.findByText("1.2 GB");

    fireEvent.click(button());

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  });

  it("does nothing when it is cancelled, and on Escape", async () => {
    const p = setup();
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    fireEvent.click(button());
    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(p.clean).not.toHaveBeenCalled();
  });

  it("cleans once it is confirmed, then shows what was really removed", async () => {
    const p = setup({ clean: vi.fn(async () => cleaned({ removed: 4, freedBytes: 2048 })) });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(p.clean).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("Removed 4 sessions and freed 2.0 KB.")).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("counts again after cleaning, so the figures on the page are the real ones", async () => {
    const readUsage = vi
      .fn()
      .mockResolvedValueOnce(usage())
      .mockResolvedValue(usage({ sessions: 7, bytes: 1000, expiredSessions: 0, expiredBytes: 0 }));
    setup({ readUsage });
    await screen.findByText("12 sessions");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect(await screen.findByText("7 sessions")).toBeTruthy();
    expect(readUsage).toHaveBeenCalledTimes(2);
  });

  it("does not run a second clean-up on a double click", async () => {
    let finish: (c: CleanedView) => void = () => {};
    const clean = vi.fn(() => new Promise<CleanedView>((r) => (finish = r)));
    setup({ clean });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());
    const confirm = screen.getByRole("button", { name: "Delete" });

    fireEvent.click(confirm);
    fireEvent.click(confirm);
    finish(cleaned());

    await waitFor(() => expect(clean).toHaveBeenCalledTimes(1));
  });

  it("lists the sessions that could not be removed, by name, and says the rest were", async () => {
    setup({ clean: vi.fn(async () => cleaned({ removed: 4, failed: ["20260101-080000-thor-abcdef"] })) });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    const note = await screen.findByRole("alert");
    expect(note.textContent).toContain("1 session could not be removed");
    expect(note.textContent).toContain("20260101-080000-thor-abcdef");
  });

  it("says why when the clean-up itself fails, and keeps the page usable", async () => {
    const clean = vi.fn(async () => Promise.reject(new Error("could not read or clean the stored sessions")));
    setup({ clean });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect((await screen.findByRole("alert")).textContent).toContain("could not read or clean");
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(button().disabled).toBe(false);
  });

  it("shows names as text, never as markup (RL-15)", async () => {
    setup({ clean: vi.fn(async () => cleaned({ failed: ["<img src=x onerror=alert(1)>"] })) });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await screen.findByRole("alert");
    expect(document.querySelector("img")).toBeNull();
  });

  it("asks in the singular for one session", async () => {
    setup({ readUsage: vi.fn(async () => usage({ expiredSessions: 1, expiredBytes: 100 })) });
    await screen.findByText("1.2 GB");

    fireEvent.click(button());

    expect(within(screen.getByRole("alertdialog")).getByText("1 session, 100 B")).toBeTruthy();
  });
});

describe("Storage conversation history (T80, DESIGN.md 4.9.13)", () => {
  const button = () => screen.getByRole("button", { name: "Clean up now" }) as HTMLButtonElement;
  const onlyConversations = (over: Partial<UsageView> = {}) =>
    vi.fn(async () =>
      usage({ expiredSessions: 0, expiredBytes: 0, expiredConversations: 2, expiredConversationBytes: 4096, ...over }),
    );

  it("counts the conversation history on its own line, apart from the sessions", async () => {
    setup();

    expect(await screen.findByText("12 sessions")).toBeTruthy();
    expect(screen.getByText("1.2 GB")).toBeTruthy();
    expect(screen.getByText("3 conversations")).toBeTruthy();
    expect(screen.getByText("20.0 KB")).toBeTruthy();
  });

  it("says one conversation in the singular", async () => {
    setup({ readUsage: vi.fn(async () => usage({ conversations: 1 })) });

    expect(await screen.findByText("1 conversation")).toBeTruthy();
  });

  it("allows a clean-up when only conversations are old, and the question names only them", async () => {
    setup({ readUsage: onlyConversations() });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(false);
    fireEvent.click(button());

    const dialog = screen.getByRole("alertdialog");
    expect(within(dialog).getByText("2 conversations, 4.0 KB")).toBeTruthy();
    expect(within(dialog).queryByText(/session/)).toBeNull();
  });

  it("lists both kinds on separate lines when both have old records", async () => {
    setup({ readUsage: onlyConversations({ expiredSessions: 5, expiredBytes: 524_288_000 }) });
    await screen.findByText("1.2 GB");

    fireEvent.click(button());

    const dialog = screen.getByRole("alertdialog");
    expect(within(dialog).getByText("5 sessions, 500.0 MB")).toBeTruthy();
    expect(within(dialog).getByText("2 conversations, 4.0 KB")).toBeTruthy();
  });

  it("is off when nothing of either kind is old", async () => {
    setup({ readUsage: vi.fn(async () => usage({ expiredSessions: 0, expiredBytes: 0 })) });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(true);
  });

  it("does not allow it when the conversation history is kept for good, whatever the count says", async () => {
    setup({ conversationRetention: "never", readUsage: onlyConversations() });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(true);
  });

  it("says records are kept for good only when both retentions are Never", async () => {
    setup({ retention: "never", readUsage: vi.fn(async () => usage({ expiredSessions: 0 })) });
    await screen.findByText("1.2 GB");
    expect(screen.queryByText("Records are kept for good, so there is nothing to clean up.")).toBeNull();
    cleanup();

    setup({
      retention: "never",
      conversationRetention: "never",
      readUsage: vi.fn(async () => usage({ expiredSessions: 0 })),
    });
    expect(await screen.findByText("Records are kept for good, so there is nothing to clean up.")).toBeTruthy();
  });

  it("reports what was removed of each kind, leaving out the kind that had nothing", async () => {
    setup({
      readUsage: onlyConversations({ expiredSessions: 4, expiredBytes: 2048 }),
      clean: vi.fn(async () =>
        cleaned({ removed: 4, freedBytes: 2048, removedConversations: 2, freedConversationBytes: 4096 }),
      ),
    });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect((await screen.findByRole("status")).textContent).toBe(
      "Removed 4 sessions and freed 2.0 KB. Removed 2 conversations and freed 4.0 KB.",
    );
  });

  it("reports only the conversations when no session was old", async () => {
    setup({
      readUsage: onlyConversations(),
      clean: vi.fn(async () =>
        cleaned({ removed: 0, freedBytes: 0, removedConversations: 1, freedConversationBytes: 1024 }),
      ),
    });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect((await screen.findByRole("status")).textContent).toBe("Removed 1 conversation and freed 1.0 KB.");
  });

  it("counts again when the conversation retention changes", async () => {
    const readUsage = vi.fn(async () => usage());
    const view = render(
      <Storage retention="30d" conversationRetention="30d" readUsage={readUsage} clean={vi.fn()} />,
    );
    await screen.findByText("1.2 GB");

    view.rerender(<Storage retention="30d" conversationRetention="7d" readUsage={readUsage} clean={vi.fn()} />);

    await waitFor(() => expect(readUsage).toHaveBeenCalledTimes(2));
  });
});

describe("Storage gaps found by mutation", () => {
  const button = () => screen.getByRole("button", { name: "Clean up now" }) as HTMLButtonElement;

  it("does not allow a clean-up when records are kept for good, whatever the count says", async () => {
    // The count says some are old, but the retention is for good: nothing may be
    // deleted, so the button stays off even with that count.
    setup({ retention: "never", readUsage: vi.fn(async () => usage({ expiredSessions: 3 })) });
    await screen.findByText("1.2 GB");

    expect(button().disabled).toBe(true);
  });

  it("keeps the clean-up off while one is running, so it cannot be started twice", async () => {
    let finish: (c: CleanedView) => void = () => {};
    setup({ clean: vi.fn(() => new Promise<CleanedView>((r) => (finish = r))) });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect(button().disabled).toBe(true);
    await act(async () => finish(cleaned()));
    await waitFor(() => expect(button().disabled).toBe(false));
  });

  it("closes only the question on Escape, so the window around it stays open", async () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={outer}>
        <Storage retention="30d" conversationRetention="30d" readUsage={async () => usage()} clean={vi.fn()} />
      </div>,
    );
    await screen.findByText("1.2 GB");
    fireEvent.click(button());

    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(outer).not.toHaveBeenCalled();
  });

  it("forgets the earlier result when the next clean-up fails", async () => {
    const clean = vi
      .fn()
      .mockResolvedValueOnce(cleaned({ removed: 2, freedBytes: 2048 }))
      .mockRejectedValueOnce(new Error("could not read or clean the stored sessions"));
    setup({ clean });
    await screen.findByText("1.2 GB");
    fireEvent.click(button());
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await screen.findByText("Removed 2 sessions and freed 2.0 KB.");

    fireEvent.click(button());
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await screen.findByRole("alert");
    expect(screen.queryByText("Removed 2 sessions and freed 2.0 KB.")).toBeNull();
  });
});
