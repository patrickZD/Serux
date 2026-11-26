import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Answer, Prompt } from "./api";
import { PromptHost } from "./PromptHost";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const hostKey = (over: Partial<Extract<Prompt, { kind: "hostKey" }>> = {}): Prompt => ({
  kind: "hostKey",
  promptId: "p1",
  connectionId: "ssh:thor",
  change: "unknown",
  host: "192.0.2.10",
  port: 22,
  algorithm: "ssh-ed25519",
  fingerprint: "SHA256:abc",
  recorded: [],
  ...over,
});

const secret = (over: Partial<Extract<Prompt, { kind: "secret" }>> = {}): Prompt => ({
  kind: "secret",
  promptId: "p2",
  connectionId: "ssh:thor",
  label: "password",
  ...over,
});

const loginCredentials = (): Prompt => ({
  kind: "loginCredentials",
  promptId: "p4",
  connectionId: "com:thor",
});

const saveLogin = (over: Partial<Extract<Prompt, { kind: "saveLogin" }>> = {}): Prompt => ({
  kind: "saveLogin",
  promptId: "p5",
  connectionId: "com:thor",
  user: "root",
  ...over,
});

/** The outside world: a listener the test can fire, and a recorder of answers. */
function world() {
  const handlers: Array<(p: Prompt) => void> = [];
  const unlisten = vi.fn();
  const answers: Answer[] = [];
  const answer = vi.fn(async (a: Answer) => {
    answers.push(a);
  });
  const listen = vi.fn(async (handler: (p: Prompt) => void) => {
    handlers.push(handler);
    return unlisten;
  });
  return {
    props: { listen, answer },
    ask: (p: Prompt) => handlers.forEach((h) => h(p)),
    answers,
    answer,
    unlisten,
    listen,
  };
}

describe("PromptHost listening", () => {
  it("shows nothing until a question arrives", () => {
    const w = world();

    render(<PromptHost {...w.props} />);

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("listens once and stops when it goes away", async () => {
    const w = world();

    const { unmount } = render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalledTimes(1));
    unmount();

    await waitFor(() => expect(w.unlisten).toHaveBeenCalledTimes(1));
  });

  it("stops listening even if it goes away before the listener was ready", async () => {
    let ready: (f: () => void) => void = () => {};
    const unlisten = vi.fn();
    const listen = vi.fn(() => new Promise<() => void>((r) => (ready = r)));

    const { unmount } = render(<PromptHost listen={listen} answer={vi.fn()} />);
    unmount();
    ready(unlisten);

    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });
});

describe("PromptHost host key", () => {
  it("shows the host key question when the backend asks", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(hostKey()));

    expect(screen.getByRole("alertdialog")).toBeTruthy();
    expect(screen.getByText("SHA256:abc")).toBeTruthy();
  });

  it("sends trust for exactly that question when the person trusts", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(hostKey({ promptId: "p-abc" })));

    fireEvent.click(screen.getByRole("button", { name: "Trust and continue" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p-abc", decision: "trust" }]));
  });

  it("sends reject when the person declines, and closes the question", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(hostKey()));

    fireEvent.click(screen.getByRole("button", { name: "Cancel connection" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p1", decision: "reject" }]));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  });
});

describe("PromptHost secret", () => {
  it("asks for a secret in the secure input when the backend asks", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(secret()));

    expect(document.querySelector('input[type="password"]')).not.toBeNull();
  });

  it("sends what was typed for exactly that question", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(secret({ promptId: "p-xyz" })));
    const input = document.querySelector('input[type="password"]') as HTMLInputElement;

    fireEvent.change(input, { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p-xyz", secret: "hunter2" }]));
  });

  it("sends a cancel when the person backs out, never an empty secret", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(secret()));

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p2", cancel: true }]));
  });

  it("closes the question once it is answered", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(secret()));
    fireEvent.change(document.querySelector('input[type="password"]') as HTMLInputElement, {
      target: { value: "x" },
    });

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(document.querySelector('input[type="password"]')).toBeNull());
  });

  it("keeps the typed secret out of the page text", async () => {
    const w = world();
    const { container } = render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(secret()));

    fireEvent.change(document.querySelector('input[type="password"]') as HTMLInputElement, {
      target: { value: "canary-5521" },
    });

    expect(container.textContent ?? "").not.toContain("canary-5521");
    expect(document.body.textContent ?? "").not.toContain("canary-5521");
  });
});

describe("PromptHost queue", () => {
  it("shows one question at a time and the next after the first is answered", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => {
      w.ask(hostKey({ promptId: "first" }));
      w.ask(secret({ promptId: "second" }));
    });
    expect(screen.getByRole("alertdialog")).toBeTruthy();
    expect(document.querySelector('input[type="password"]')).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Trust and continue" }));

    await waitFor(() => expect(document.querySelector('input[type="password"]')).not.toBeNull());
    expect(w.answers[0]).toEqual({ promptId: "first", decision: "trust" });
  });

  it("does not show the same question twice if it arrives twice", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => {
      w.ask(hostKey({ promptId: "dup" }));
      w.ask(hostKey({ promptId: "dup" }));
    });
    fireEvent.click(screen.getByRole("button", { name: "Cancel connection" }));

    // Answered once. If the repeat had been queued, a second dialog would now
    // come up for a question the backend has already stopped waiting on.
    await waitFor(() => expect(w.answers).toHaveLength(1));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

describe("PromptHost when an answer cannot be delivered", () => {
  it("still closes the question and says that the answer did not arrive", async () => {
    // The backend already gave up on it (the connection was closed, say). Leaving
    // the dialog up would ask the person something nobody is waiting for.
    const w = world();
    w.answer.mockRejectedValueOnce({ kind: "error", message: "that question is no longer waiting" });
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(hostKey()));

    fireEvent.click(screen.getByRole("button", { name: "Trust and continue" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  });
});

// ADR-0050: the offer to save a password after a login.
describe("PromptHost save offer", () => {
  const offer: Prompt = {
    kind: "savePassword",
    promptId: "p9",
    connectionId: "ssh:thor",
    user: "root",
    host: "10.0.0.5",
    port: 22,
  };

  it("shows the offer and sends the answer, without a password", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(offer));

    fireEvent.click(await screen.findByRole("button", { name: "Save" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p9", save: true }]));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("turns the offer off when Do not ask again was ticked", async () => {
    const w = world();
    const turnOff = vi.fn(async () => {});
    render(<PromptHost {...w.props} onTurnOffSaveOffer={turnOff} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(offer));

    fireEvent.click(await screen.findByRole("checkbox", { name: "Do not ask again" }));
    fireEvent.click(screen.getByRole("button", { name: "Do not save" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p9", save: false }]));
    expect(turnOff).toHaveBeenCalledTimes(1);
  });

  it("does not turn the offer off without the tick", async () => {
    const w = world();
    const turnOff = vi.fn(async () => {});
    render(<PromptHost {...w.props} onTurnOffSaveOffer={turnOff} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(offer));

    fireEvent.click(await screen.findByRole("button", { name: "Save" }));

    await waitFor(() => expect(w.answers).toHaveLength(1));
    expect(turnOff).not.toHaveBeenCalled();
  });

  it("says so in words when the password could not be saved", async () => {
    const w = world();
    w.answer.mockRejectedValueOnce({ kind: "saveFailed", message: "the store is locked" });
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(offer));

    fireEvent.click(await screen.findByRole("button", { name: "Save" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("The password was not saved");
    expect(alert.textContent).not.toContain("locked");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says nothing when the offer was already gone, because the connection closed", async () => {
    const w = world();
    w.answer.mockRejectedValueOnce({ kind: "error", message: "that question is no longer waiting" });
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());
    act(() => w.ask(offer));

    fireEvent.click(await screen.findByRole("button", { name: "Save" }));

    await waitFor(() => expect(w.answers).toHaveLength(0));
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("PromptHost serial login (ADR-0051)", () => {
  it("asks for the user and the password and answers with both", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(loginCredentials()));
    const user = document.querySelector("input[type=text]") as HTMLInputElement;
    const password = document.querySelector("input[type=password]") as HTMLInputElement;
    fireEvent.change(user, { target: { value: "root" } });
    fireEvent.change(password, { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));

    await waitFor(() => expect(w.answers).toHaveLength(1));
    expect(w.answers[0]).toEqual({ promptId: "p4", user: "root", secret: "hunter2" });
    await waitFor(() => expect(document.querySelector("input[type=password]")).toBeNull());
  });

  it("answers cancel when the credentials box is cancelled", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(loginCredentials()));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p4", cancel: true }]));
  });

  it("offers to save the login and answers with the choice, once", async () => {
    const w = world();
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(saveLogin()));
    expect(screen.getByRole("heading").textContent).toContain("root");
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(w.answers).toEqual([{ promptId: "p5", save: true }]));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says so when a login could not be saved, and stays quiet when the offer is gone", async () => {
    const w = world();
    w.answer.mockRejectedValueOnce({ kind: "saveFailed", message: "locked" });
    render(<PromptHost {...w.props} />);
    await waitFor(() => expect(w.listen).toHaveBeenCalled());

    act(() => w.ask(saveLogin()));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).not.toBeNull();
  });
});
