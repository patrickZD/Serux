import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Prompt } from "./api";
import { HostKeyPrompt } from "./HostKeyPrompt";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

type HostKey = Extract<Prompt, { kind: "hostKey" }>;

function prompt(over: Partial<HostKey> = {}): HostKey {
  return {
    kind: "hostKey",
    promptId: "p1",
    connectionId: "ssh:thor",
    change: "unknown",
    host: "192.0.2.10",
    port: 22,
    algorithm: "ssh-ed25519",
    fingerprint: "SHA256:newnewnew",
    recorded: [],
    ...over,
  };
}

describe("HostKeyPrompt, first connection", () => {
  it("shows the host and the fingerprint to compare", () => {
    render(<HostKeyPrompt prompt={prompt()} onDecide={vi.fn()} />);

    expect(screen.getByText("First time connecting to this host")).toBeTruthy();
    expect(screen.getByText("192.0.2.10")).toBeTruthy();
    expect(screen.getByText("SHA256:newnewnew")).toBeTruthy();
    expect(screen.getByText("ssh-ed25519")).toBeTruthy();
  });

  it("does not show the changed-key warning or an old fingerprint", () => {
    render(<HostKeyPrompt prompt={prompt()} onDecide={vi.fn()} />);

    expect(screen.queryByText(/impersonating/i)).toBeNull();
    expect(screen.queryByText("Fingerprint on record")).toBeNull();
  });

  it("trusts only when the person presses trust", () => {
    const onDecide = vi.fn();
    render(<HostKeyPrompt prompt={prompt()} onDecide={onDecide} />);

    expect(onDecide).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Trust and continue" }));

    expect(onDecide).toHaveBeenCalledWith("trust");
  });

  it("rejects on the cancel button", () => {
    const onDecide = vi.fn();
    render(<HostKeyPrompt prompt={prompt()} onDecide={onDecide} />);

    fireEvent.click(screen.getByRole("button", { name: "Cancel connection" }));

    expect(onDecide).toHaveBeenCalledWith("reject");
  });
});

describe("HostKeyPrompt, key changed (RL-07)", () => {
  const changed = () =>
    prompt({ change: "changed", recorded: ["SHA256:oldoldold", "SHA256:older"] });

  it("shows the new and every old fingerprint, with the warning", () => {
    render(<HostKeyPrompt prompt={changed()} onDecide={vi.fn()} />);

    expect(screen.getByText("This host's key changed")).toBeTruthy();
    expect(screen.getByText("SHA256:newnewnew")).toBeTruthy();
    expect(screen.getByText("SHA256:oldoldold")).toBeTruthy();
    expect(screen.getByText("SHA256:older")).toBeTruthy();
    expect(screen.getByText(/impersonating/i)).toBeTruthy();
  });

  it("has a trust button that says the person checked it, not the casual one", () => {
    render(<HostKeyPrompt prompt={changed()} onDecide={vi.fn()} />);

    expect(screen.getByRole("button", { name: "I checked it, trust the new key" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Trust and continue" })).toBeNull();
  });

  it("puts the focus on cancel, so a stray Enter does not trust a changed key", () => {
    render(<HostKeyPrompt prompt={changed()} onDecide={vi.fn()} />);

    const focused = document.activeElement as HTMLElement;
    expect(focused.textContent).toBe("Cancel connection");
  });

  it("rejects on Escape", () => {
    const onDecide = vi.fn();
    render(<HostKeyPrompt prompt={changed()} onDecide={onDecide} />);

    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });

    expect(onDecide).toHaveBeenCalledWith("reject");
  });

  it("decides only once however many times it is pressed", () => {
    const onDecide = vi.fn();
    render(<HostKeyPrompt prompt={changed()} onDecide={onDecide} />);
    const trust = screen.getByRole("button", { name: "I checked it, trust the new key" });

    fireEvent.click(trust);
    fireEvent.click(trust);
    fireEvent.click(screen.getByRole("button", { name: "Cancel connection" }));

    expect(onDecide).toHaveBeenCalledTimes(1);
  });
});

describe("HostKeyPrompt, text safety (RL-15)", () => {
  it("shows markup in a host name as text and never as elements", () => {
    const evil = '<img src=x onerror="alert(1)">';
    const { container } = render(
      <HostKeyPrompt prompt={prompt({ host: evil })} onDecide={vi.fn()} />,
    );

    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain(evil);
  });
});

describe("HostKeyPrompt, first connection focus", () => {
  it("also puts the focus on cancel for a first connection", () => {
    render(<HostKeyPrompt prompt={prompt()} onDecide={vi.fn()} />);

    expect((document.activeElement as HTMLElement).textContent).toBe("Cancel connection");
  });
});

describe("HostKeyPrompt, layering", () => {
  it("sits above any dialog that is already open, because the backend asked it", () => {
    const { container } = render(<HostKeyPrompt prompt={prompt()} onDecide={vi.fn()} />);

    expect(container.querySelector(".srx-dialog-backdrop.srx-dialog-backdrop--top.srx-dialog-backdrop--center")).not.toBeNull();
  });
});
