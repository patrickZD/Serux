import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { FeedbackBar } from "./FeedbackBar";
import type { Choice } from "./feedback";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const helpful: Choice = { state: "helpful", tags: [], note: "" };

function bar(choice: Choice | undefined, onChange = vi.fn(async () => true)) {
  render(<FeedbackBar choice={choice} onChange={onChange} />);
  return onChange;
}

const button = (name: RegExp | string) => screen.getByRole("button", { name });

describe("the feedback row under an answer", () => {
  it("shows three buttons and nothing else until a state is chosen", () => {
    bar(undefined);

    expect(screen.getAllByRole("button")).toHaveLength(3);
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByText(/\/200/)).toBeNull();
    for (const b of screen.getAllByRole("button")) {
      expect(b.getAttribute("aria-pressed")).toBe("false");
    }
  });

  it("a click chooses one state, and the same state again takes it back", () => {
    const onChange = bar(undefined);

    fireEvent.click(button("Helpful"));
    expect(onChange).toHaveBeenLastCalledWith({ state: "helpful", tags: [], note: "" });
    cleanup();
    const again = bar(helpful);
    fireEvent.click(button("Helpful"));

    expect(again).toHaveBeenLastCalledWith({ state: "none", tags: [], note: "" });
  });

  it("moving to another state keeps the tags and the note", () => {
    const onChange = bar({ state: "helpful", tags: ["steps_right"], note: "ok" });

    fireEvent.click(button("Key step"));

    expect(onChange).toHaveBeenLastCalledWith({ state: "key_step", tags: ["steps_right"], note: "ok" });
  });

  it("with a state chosen it shows the five tags and the note with its count of 200", () => {
    bar({ state: "helpful", tags: ["steps_right"], note: "abc" });

    expect(screen.getAllByRole("button")).toHaveLength(8);
    expect(button("Steps right").getAttribute("aria-pressed")).toBe("true");
    expect(button("Root cause right").getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByText("3/200")).not.toBeNull();
  });

  it("a tag click sends the tags in the fixed order", () => {
    const onChange = bar({ state: "helpful", tags: ["steps_right"], note: "" });

    fireEvent.click(button("Root cause right"));

    expect(onChange).toHaveBeenLastCalledWith({ state: "helpful", tags: ["root_cause_right", "steps_right"], note: "" });
  });

  it("the note stops at 200 characters and is sent when the person leaves the box", () => {
    const onChange = bar(helpful);
    const box = screen.getByRole("textbox") as HTMLInputElement;

    fireEvent.change(box, { target: { value: "好".repeat(250) } });
    expect(Array.from(box.value)).toHaveLength(200);
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.blur(box);

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenLastCalledWith({ state: "helpful", tags: [], note: "好".repeat(200) });
  });

  it("Enter sends the note once, and a note that did not change sends nothing", () => {
    const onChange = bar(helpful);
    const box = screen.getByRole("textbox");

    fireEvent.blur(box);
    fireEvent.change(box, { target: { value: "x" } });
    fireEvent.keyDown(box, { key: "Enter" });

    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("says so in one line when the choice was not stored", async () => {
    bar(undefined, vi.fn(async () => false));

    fireEvent.click(button("Helpful"));

    expect((await screen.findByRole("alert")).textContent).toBe("Could not save");
    await waitFor(() => expect(screen.getAllByRole("button")).toHaveLength(3));
  });
});
