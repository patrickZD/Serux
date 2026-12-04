import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { SecureInput } from "./SecureInput";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

// The one input in the dialog. Found by structure, not by label text, because
// the title and the label both say "password".
function field(): HTMLInputElement {
  const input = document.querySelector("input");
  if (input === null) {
    throw new Error("no input in the dialog");
  }
  return input;
}

describe("SecureInput for a sudo password", () => {
  // ADR-0058 D3: the device asked for the password of the account the command runs as.
  // The dialog says so, and its button does not say "Connect": nothing is being connected.
  it("names the sudo password and does not offer to connect", () => {
    render(<SecureInput label="sudo" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getAllByText(/sudo/i).length).toBeGreaterThan(0);
    expect(screen.queryByRole("button", { name: "Connect" })).toBeNull();
    expect(screen.getByRole("button", { name: "OK" })).toBeTruthy();
  });

  it("still hands the text over once, masked", async () => {
    const onSubmit = vi.fn(() => Promise.resolve());
    render(<SecureInput label="sudo" onSubmit={onSubmit} onCancel={vi.fn()} />);

    expect(field().type).toBe("password");
    fireEvent.change(field(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "OK" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledWith("hunter2"));
  });
});

describe("SecureInput", () => {
  it("masks what is typed", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(field().type).toBe("password");
  });

  it("does not let the browser remember or suggest the value", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(field().getAttribute("autocomplete")).toBe("off");
  });

  it("hands the typed text to onSubmit once and clears the field first", async () => {
    let seenInField = "unset";
    const onSubmit = vi.fn(() => {
      // By the time the callback runs the field must already be empty.
      seenInField = field().value;
      return Promise.resolve();
    });
    render(<SecureInput label="password" onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(field(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith("hunter2");
    expect(seenInField).toBe("");
    expect(field().value).toBe("");
  });

  it("stays cleared when the call fails, so a failed attempt does not keep the secret", async () => {
    const onSubmit = vi.fn(() => Promise.reject(new Error("refused")));
    render(<SecureInput label="password" onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(field(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(field().value).toBe("");
  });

  it("does not submit twice when the button is pressed again while waiting", async () => {
    let release: () => void = () => {};
    const onSubmit = vi.fn(() => new Promise<void>((done) => (release = done)));
    render(<SecureInput label="password" onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(field(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    release();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  });

  it("ignores a second form submit while the first is still running, even with the button out of the way", async () => {
    // Enter in the field submits the form without going through the button, so
    // the disabled button is not what stops the second one.
    let release: () => void = () => {};
    const onSubmit = vi.fn(() => new Promise<void>((done) => (release = done)));
    render(<SecureInput label="password" onSubmit={onSubmit} onCancel={vi.fn()} />);
    const form = field().closest("form") as HTMLFormElement;

    fireEvent.change(field(), { target: { value: "hunter2" } });
    fireEvent.submit(form);
    fireEvent.change(field(), { target: { value: "second" } });
    fireEvent.submit(form);
    release();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith("hunter2");
  });

  it("submits on Enter", async () => {
    const onSubmit = vi.fn(() => Promise.resolve());
    render(<SecureInput label="password" onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(field(), { target: { value: "abc" } });
    fireEvent.submit(field().closest("form") as HTMLFormElement);

    await waitFor(() => expect(onSubmit).toHaveBeenCalledWith("abc"));
  });

  it("cancels on Escape and on the Cancel button, and clears the field", () => {
    const onCancel = vi.fn();
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={onCancel} />);
    fireEvent.change(field(), { target: { value: "abc" } });

    fireEvent.keyDown(field(), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(field().value).toBe("");
  });

  it("puts the focus in the field when it opens", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(document.activeElement).toBe(field());
  });

  it("never writes the typed text into the page outside the field", () => {
    const { container } = render(
      <SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />,
    );

    fireEvent.change(field(), { target: { value: "canary-9f31" } });

    expect(container.textContent ?? "").not.toContain("canary-9f31");
  });

  it("names what is asked in words for each kind", () => {
    const { rerender } = render(
      <SecureInput label="passphrase" onSubmit={vi.fn()} onCancel={vi.fn()} />,
    );
    // The form is named by the title, which says the same words; ask for the input.
    expect(screen.getByLabelText("Key passphrase", { selector: "input" })).toBeTruthy();

    rerender(<SecureInput label="keyboard-interactive" onSubmit={vi.fn()} onCancel={vi.fn()} />);
    expect(screen.getByLabelText("Password", { selector: "input" })).toBeTruthy();
  });

  it("titles the dialog with the thing asked for, nothing more", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByRole("heading").textContent).toBe("Password");
  });

  it("shows and hides the text with an eye button inside the field, not a text link", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);

    const reveal = screen.getByRole("button", { name: "Show" });
    expect(reveal.textContent).toBe("");
    expect(reveal.querySelector("[data-icon='eye']")).not.toBeNull();
    expect(reveal.closest(".srx-ssh__field")).toBe(field().closest(".srx-ssh__field"));

    fireEvent.click(reveal);

    expect(field().type).toBe("text");
    const conceal = screen.getByRole("button", { name: "Hide" });
    expect(conceal.getAttribute("aria-pressed")).toBe("true");
    expect(conceal.querySelector("[data-icon='eyeOff']")).not.toBeNull();

    fireEvent.click(conceal);

    expect(field().type).toBe("password");
  });

  it("keeps what was typed when the text is shown and hidden", () => {
    render(<SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />);
    fireEvent.change(field(), { target: { value: "hunter2" } });

    fireEvent.click(screen.getByRole("button", { name: "Show" }));

    expect(field().value).toBe("hunter2");
  });

  it("sits above any dialog that is already open, because it answers a question the backend asked", () => {
    const { container } = render(
      <SecureInput label="password" onSubmit={vi.fn()} onCancel={vi.fn()} />,
    );

    expect(container.querySelector(".srx-dialog-backdrop.srx-dialog-backdrop--top.srx-dialog-backdrop--center")).not.toBeNull();
  });
});
