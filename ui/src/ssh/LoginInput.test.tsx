import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { LoginInput } from "./LoginInput";
import { SaveLoginPrompt } from "./SaveLoginPrompt";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

// The two inputs are found by their type: the user name is text, the password is masked.
function user(): HTMLInputElement {
  return document.querySelector("input[type=text]") as HTMLInputElement;
}
function password(): HTMLInputElement {
  return document.querySelector("input[type=password]") as HTMLInputElement;
}

describe("LoginInput", () => {
  it("asks for a user name and a masked password", () => {
    render(<LoginInput onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(user()).not.toBeNull();
    expect(password().type).toBe("password");
    expect(password().getAttribute("autocomplete")).toBe("off");
    expect(user().getAttribute("autocomplete")).toBe("off");
  });

  it("hands over the user and the password once, with the password field already cleared", async () => {
    let seenInField = "unset";
    const onSubmit = vi.fn(() => {
      seenInField = password().value;
      return Promise.resolve();
    });
    render(<LoginInput onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(user(), { target: { value: "root" } });
    fireEvent.change(password(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith("root", "hunter2");
    expect(seenInField).toBe("");
    expect(password().value).toBe("");
  });

  it("does not submit without a user name, and says so", async () => {
    const onSubmit = vi.fn(() => Promise.resolve());
    render(<LoginInput onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(password(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(await screen.findByRole("alert")).not.toBeNull();
    expect(password().value).toBe("hunter2");
  });

  it("keeps the password out of the page after a failed call", async () => {
    const onSubmit = vi.fn(() => Promise.reject(new Error("refused")));
    render(<LoginInput onSubmit={onSubmit} onCancel={vi.fn()} />);

    fireEvent.change(user(), { target: { value: "root" } });
    fireEvent.change(password(), { target: { value: "hunter2" } });
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(password().value).toBe("");
    expect(document.body.innerHTML).not.toContain("hunter2");
  });

  it("cancels with the button and with Escape, and clears the password", () => {
    const onCancel = vi.fn();
    render(<LoginInput onSubmit={vi.fn()} onCancel={onCancel} />);

    fireEvent.change(password(), { target: { value: "hunter2" } });
    fireEvent.keyDown(password(), { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(password().value).toBe("");

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledTimes(2);
  });

  it("can show and hide the password", () => {
    render(<LoginInput onSubmit={vi.fn()} onCancel={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(password()).toBeNull();
    expect((document.querySelectorAll("input[type=text]")[1] as HTMLInputElement).type).toBe("text");
  });
});

describe("SaveLoginPrompt", () => {
  it("names the user and offers to save, with Do not save focused", () => {
    render(<SaveLoginPrompt user="root" onDecide={vi.fn()} />);

    expect(screen.getByRole("heading").textContent).toContain("root");
    expect(document.activeElement?.textContent).toBe("Do not save");
  });

  it("decides once, and Escape means do not save", () => {
    const onDecide = vi.fn();
    render(<SaveLoginPrompt user="root" onDecide={onDecide} />);

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(onDecide).toHaveBeenCalledTimes(1);
    expect(onDecide).toHaveBeenCalledWith(true);

    cleanup();
    const again = vi.fn();
    render(<SaveLoginPrompt user="root" onDecide={again} />);
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(again).toHaveBeenCalledWith(false);
  });
});
