import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ReferenceCard } from "../ai/references";
import { initI18n } from "../i18n";
import { InlineChat } from "./InlineChat";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const recordCard: ReferenceCard = {
  id: "k1",
  deviceName: "Thor",
  connection: "serial:COM5",
  fromLine: 10,
  count: 2,
  fromTime: "2026-11-23T10:00:01.000+08:00",
  toTime: "2026-11-23T10:00:02.000+08:00",
  bytes: 20,
  lines: ["<b>first</b>", "second"],
  firstRow: "first",
};

const localCard: ReferenceCard = {
  id: "local#quote#1",
  deviceName: "Local pwsh",
  connection: "local:1",
  fromLine: 0,
  count: 3,
  fromTime: "",
  toTime: "",
  bytes: 12,
  lines: ["a", "b", "c"],
  firstRow: "a",
  quote: { label: "Local pwsh", text: "a\nb\nc" },
};

function mount(over: Partial<React.ComponentProps<typeof InlineChat>> = {}) {
  const onClose = vi.fn();
  const view = render(<InlineChat card={recordCard} onClose={onClose} {...over} />);
  return { onClose, view };
}

describe("InlineChat", () => {
  it("shows the reference card of a record selection at the top, with the same source line", () => {
    mount();
    const dialog = screen.getByRole("dialog");
    const card = dialog.querySelector(".srx-ref");
    expect(card).not.toBeNull();
    expect(card?.textContent).toContain("Thor · serial:COM5");
    expect(dialog.firstElementChild?.contains(card)).toBe(true);
  });

  it("shows the text card of a local terminal selection", () => {
    mount({ card: localCard });
    expect(screen.getByRole("dialog").textContent).toContain("Local pwsh · 3 lines");
  });

  it("shows the quoted lines as text, not markup (RL-15)", () => {
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Show text" }));
    const pre = screen.getByLabelText("Quoted text");
    expect(pre.textContent).toBe("<b>first</b>\nsecond");
    expect(pre.querySelector("b")).toBeNull();
  });

  it("has a text input and no send button", () => {
    mount();
    expect(screen.getByRole("textbox")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /send/i })).toBeNull();
  });

  it("closes on Esc typed in the input, and on the close button", () => {
    const { onClose } = mount();
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("closes when the card is removed", () => {
    const { onClose } = mount();
    fireEvent.click(screen.getByRole("button", { name: "Remove reference" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps keys typed in the input from bubbling to the terminal or the window", () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={outer} onKeyUp={outer} onKeyPress={outer}>
        <InlineChat card={recordCard} onClose={vi.fn()} />
      </div>,
    );
    const input = screen.getByRole("textbox");
    fireEvent.keyDown(input, { key: "r" });
    fireEvent.keyUp(input, { key: "r" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(outer).not.toHaveBeenCalled();
  });

  it("hands the text to onSubmit on Enter and clears it; Shift+Enter and an empty input do not", () => {
    const onSubmit = vi.fn();
    mount({ onSubmit });
    const input = screen.getByRole("textbox") as HTMLTextAreaElement;

    fireEvent.keyDown(input, { key: "Enter" });
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: "why?" } });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(onSubmit).toHaveBeenCalledWith("why?", recordCard);
    expect(input.value).toBe("");
  });

  it("does nothing on Enter while no turn is wired yet, and keeps the text", () => {
    mount();
    const input = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: "why?" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(input.value).toBe("why?");
  });

  it("does not submit while an IME composition is going on", () => {
    const onSubmit = vi.fn();
    mount({ onSubmit });
    const input = screen.getByRole("textbox");
    fireEvent.change(input, { target: { value: "ni" } });
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("takes the focus when it opens", () => {
    mount();
    expect(document.activeElement).toBe(screen.getByRole("textbox"));
  });
});
