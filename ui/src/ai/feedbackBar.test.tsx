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

const full: Choice = { state: "resolved_full", tags: [], keyStep: false, note: "" };

function bar(choice: Choice | undefined, onChange = vi.fn(async () => true)) {
  render(<FeedbackBar choice={choice} onChange={onChange} />);
  return onChange;
}

const button = (name: RegExp | string) => screen.getByRole("button", { name });

describe("the feedback row under an answer", () => {
  it("shows five buttons (four results plus key step) and nothing else until a result is chosen", () => {
    bar(undefined);

    expect(screen.getAllByRole("button")).toHaveLength(5);
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByText(/\/200/)).toBeNull();
    for (const b of screen.getAllByRole("button")) {
      expect(b.getAttribute("aria-pressed")).toBe("false");
    }
  });

  it("a click chooses one result, and the same result again takes it back", () => {
    const onChange = bar(undefined);

    fireEvent.click(button("Fully resolved"));
    expect(onChange).toHaveBeenLastCalledWith({ state: "resolved_full", tags: [], keyStep: false, note: "" });
    cleanup();
    const again = bar(full);
    fireEvent.click(button("Fully resolved"));

    expect(again).toHaveBeenLastCalledWith({ state: "none", tags: [], keyStep: false, note: "" });
  });

  it("key step is an independent toggle that survives taking the result back", () => {
    const onChange = bar({ state: "resolved_full", tags: [], keyStep: false, note: "" });

    fireEvent.click(button("Key step"));
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ keyStep: true }));
    cleanup();
    const again = bar({ state: "resolved_full", tags: [], keyStep: true, note: "" });
    fireEvent.click(button("Fully resolved"));

    expect(again).toHaveBeenLastCalledWith(expect.objectContaining({ state: "none", keyStep: true }));
  });

  it("reasons appear only for partial and not_resolved, not for resolved_full or off_topic", () => {
    bar({ state: "not_resolved", tags: ["inaccurate"], keyStep: false, note: "abc" });

    // 5 result/key-step + 8 reasons = 13
    expect(screen.getAllByRole("button")).toHaveLength(13);
    expect(button("Inaccurate").getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("3/200")).not.toBeNull();

    cleanup();
    bar({ state: "resolved_full", tags: [], keyStep: false, note: "" });
    // 5 buttons + no reasons, but note still present
    expect(screen.queryByText("Inaccurate")).toBeNull();
  });

  it("the note stops at 200 characters and is sent when the person leaves the box", () => {
    const onChange = bar(full);
    const box = screen.getByRole("textbox") as HTMLInputElement;

    fireEvent.change(box, { target: { value: "好".repeat(250) } });
    expect(Array.from(box.value)).toHaveLength(200);
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.blur(box);

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenLastCalledWith({ state: "resolved_full", tags: [], keyStep: false, note: "好".repeat(200) });
  });

  it("Enter sends the note once, and a note that did not change sends nothing", () => {
    const onChange = bar(full);
    const box = screen.getByRole("textbox");

    fireEvent.blur(box);
    fireEvent.change(box, { target: { value: "x" } });
    fireEvent.keyDown(box, { key: "Enter" });

    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("says so in one line when the choice was not stored", async () => {
    bar(undefined, vi.fn(async () => false));

    fireEvent.click(button("Fully resolved"));

    expect((await screen.findByRole("alert")).textContent).toBe("Could not save");
    await waitFor(() => expect(screen.getAllByRole("button")).toHaveLength(5));
  });
});
