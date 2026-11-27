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
  it("shows the selection as one compact chip, as figure 5 draws it, not the sidebar's card", () => {
    mount();
    const dialog = screen.getByRole("dialog");
    const chip = dialog.querySelector(".srx-inline__chip");
    expect(chip).not.toBeNull();
    expect(chip?.textContent).toContain("Thor");
    expect(chip?.textContent).toContain("2 lines");
    expect(chip?.textContent).toContain("first");
    expect(dialog.querySelector(".srx-ref")).toBeNull();
    expect(screen.queryByRole("button", { name: "Show text" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
  });

  it("puts the chip on a row of its own under the header, as figure 5 draws it", () => {
    mount();
    const dialog = screen.getByRole("dialog");
    const head = dialog.querySelector(".srx-inline__head");
    expect(head?.querySelector(".srx-inline__chip")).toBeNull();
    expect(head?.querySelector(".srx-inline__close")).not.toBeNull();
    const chip = dialog.querySelector(".srx-inline__chip");
    expect(head?.nextElementSibling).toBe(chip);
  });

  it("shows the chip of a local terminal selection with its tab name and line count", () => {
    mount({ card: localCard });
    const chip = screen.getByRole("dialog").querySelector(".srx-inline__chip");
    expect(chip?.textContent).toContain("Local pwsh");
    expect(chip?.textContent).toContain("3 lines");
  });

  it("holds the quoted lines as text, not markup, for the hover (RL-15)", () => {
    mount();
    const pre = screen.getByLabelText("Quoted text");
    expect(pre.textContent).toBe("<b>first</b>\nsecond");
    expect(pre.querySelector("b")).toBeNull();
  });

  it("says only how to close it in the footer, and shows the reply as text in a scrolling area", () => {
    mount({ reply: "<b>line</b>\nsecond" });
    const foot = screen.getByRole("dialog").querySelector(".srx-inline__foot");
    expect(foot?.textContent).toContain("Esc");
    expect(foot?.textContent).not.toContain("Covers");
    const reply = screen.getByRole("dialog").querySelector(".srx-inline__reply");
    expect(reply?.textContent).toBe("<b>line</b>\nsecond");
    expect(reply?.querySelector("b")).toBeNull();
  });

  it("has a two-row text box, as the prototype draws it", () => {
    mount();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).rows).toBe(2);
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
