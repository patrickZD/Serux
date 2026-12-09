// Tests for scroll position restore when switching AI chat tabs (DESIGN.md §3.6.2).
// The person scrolls up in chat A, switches to chat B (at bottom), switches back to A,
// and expects to see the same scroll position they left.

import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useStickToBottom } from "./useStickToBottom";

beforeEach(() => {
  vi.stubGlobal("requestAnimationFrame", (cb: () => void) => {
    cb();
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/**
 * A thin probe that exposes the scroll container. The `chatKey` changes when the
 * person switches tabs; `content` changes when a message arrives.
 */
function Probe({ chatKey, content }: { chatKey: string; content: unknown }) {
  const stick = useStickToBottom(content, null, chatKey);
  return (
    <div
      data-testid="scroll"
      ref={(el) => {
        // Assign the ref manually so we can also fake geometry.
        (stick.ref as React.MutableRefObject<HTMLDivElement | null>).current = el;
        if (el !== null) {
          // jsdom does not lay out, so we fake the geometry.
          Object.defineProperty(el, "scrollHeight", { value: 1000, configurable: true });
          Object.defineProperty(el, "clientHeight", { value: 300, configurable: true });
        }
      }}
      onScroll={stick.onScroll}
    >
      <span>{stick.away ? "away" : "bottom"}</span>
    </div>
  );
}

describe("useStickToBottom scroll restore on chat switch", () => {
  it("restores scrollTop when switching back to a previously scrolled chat", () => {
    // Start with chat A.
    const { rerender } = render(<Probe chatKey="A" content={1} />);
    const el = screen.getByTestId("scroll");

    // Scroll chat A up to position 200.
    act(() => {
      el.scrollTop = 200;
      el.dispatchEvent(new Event("scroll"));
    });

    // Switch to chat B — a new chat at the bottom.
    rerender(<Probe chatKey="B" content={2} />);
    // Chat B scrolls to the bottom (simulate: scroll down to end).
    act(() => {
      // distanceFromEnd = 1000 - 700 - 300 = 0, so near is true → following = true.
      el.scrollTop = 700;
      el.dispatchEvent(new Event("scroll"));
    });

    // A new message arrives in chat B while following, pushing scrollTop further.
    rerender(<Probe chatKey="B" content={3} />);

    // Switch back to chat A — without the fix, `following` is true from B
    // and the content layout effect would snap to the bottom.
    rerender(<Probe chatKey="A" content={1} />);

    // The scroll position should be restored to 200.
    expect(el.scrollTop).toBe(200);
  });

  it("defaults to the bottom for a chat with no saved position", () => {
    const { rerender } = render(<Probe chatKey="A" content={1} />);
    const el = screen.getByTestId("scroll");

    // Scroll up in A.
    act(() => {
      el.scrollTop = 200;
      el.dispatchEvent(new Event("scroll"));
    });

    // Switch to chat B (never visited) — should snap to the bottom.
    rerender(<Probe chatKey="B" content={2} />);

    expect(el.scrollTop).toBe(el.scrollHeight);
  });
});
