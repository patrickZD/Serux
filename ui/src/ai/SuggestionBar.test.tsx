import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { SuggestionBar } from "./SuggestionBar";
import type { Conversation } from "./useConversation";

// DESIGN.md 4.9.18, T187: style B (maintainer 2026-12-05): a vertical list of full-width rows
// with a hairline between them and an arrow at the right end. No heading, no leading icon.

beforeAll(async () => {
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const conv = (over: Partial<Conversation> & { suggestions?: string[] }): Conversation =>
  ({
    running: false,
    send: vi.fn(),
    chat: { suggestions: over.suggestions ?? [] },
    ...over,
  }) as unknown as Conversation;

describe("SuggestionBar (style B)", () => {
  it("draws one row per suggestion in a list, each with an arrow, and no heading", () => {
    render(<SuggestionBar conv={conv({ suggestions: ["Check the port", "Capture ARP"] })} />);
    const rows = screen.getAllByRole("button");
    expect(rows.map((r) => r.textContent)).toEqual(["Check the port", "Capture ARP"]);
    for (const row of rows) {
      expect(row.querySelector("[data-icon]")).not.toBeNull();
    }
    expect(screen.getByRole("list")).toBeTruthy();
    expect(document.querySelector(".srx-ai__suggestions-title")).toBeNull();
  });

  it("sends the text of the row that is clicked", () => {
    const send = vi.fn();
    render(<SuggestionBar conv={conv({ suggestions: ["Check the port"], send })} />);
    fireEvent.click(screen.getByRole("button", { name: "Check the port" }));
    expect(send).toHaveBeenCalledWith("Check the port");
  });

  it("draws the text as text, never as markup (RL-15)", () => {
    render(<SuggestionBar conv={conv({ suggestions: ["<img src=x onerror=alert(1)>"] })} />);
    expect(document.querySelector("img")).toBeNull();
  });

  it("draws nothing while a turn runs or when there are no suggestions", () => {
    const { container, rerender } = render(<SuggestionBar conv={conv({ suggestions: [] })} />);
    expect(container.firstChild).toBeNull();
    rerender(<SuggestionBar conv={conv({ suggestions: ["x"], running: true })} />);
    expect(container.firstChild).toBeNull();
  });
});
