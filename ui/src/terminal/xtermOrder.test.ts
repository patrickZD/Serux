import { Terminal } from "@xterm/xterm";
import { describe, expect, it } from "vitest";

// Uses the real xterm parser (no window opened) to check the assumption the
// per-line timestamps rest on: a write with a callback runs its callback after
// the writes queued before it were parsed and before the writes queued after it.
// `write` itself is asynchronous, so the cursor cannot be read right after it.

function parsed(term: Terminal, data: string | Uint8Array): Promise<void> {
  return new Promise((resolve) => term.write(data, resolve));
}

describe("xterm write order", () => {
  it("runs an empty write's callback between the writes around it", async () => {
    const term = new Terminal({ cols: 20, rows: 5, allowProposedApi: true });
    const seen: Array<{ baseY: number; cursorY: number }> = [];

    term.write("first\r\nsecond");
    term.write(new Uint8Array(0), () => {
      const b = term.buffer.active;
      seen.push({ baseY: b.baseY, cursorY: b.cursorY });
    });
    term.write("\r\nthird");
    await parsed(term, "");

    // After "first\r\nsecond" and before "\r\nthird": the cursor is on row 1.
    expect(seen).toEqual([{ baseY: 0, cursorY: 1 }]);
    term.dispose();
  });

  it("reads the cursor of the batch before it, not a later one", async () => {
    const term = new Terminal({ cols: 20, rows: 5, allowProposedApi: true });
    const rows: number[] = [];
    const stamp = () => rows.push(term.buffer.active.baseY + term.buffer.active.cursorY);

    term.write(new Uint8Array(0), stamp);
    term.write("a\r\nb\r\nc");
    term.write(new Uint8Array(0), stamp);
    term.write("\r\nd");
    await parsed(term, "");

    expect(rows).toEqual([0, 2]);
    term.dispose();
  });

  it("keeps a marker on its line as the terminal scrolls", async () => {
    const term = new Terminal({ cols: 20, rows: 3, scrollback: 100, allowProposedApi: true });
    let marker: { line: number } | undefined;

    term.write("one\r\ntwo");
    term.write(new Uint8Array(0), () => {
      marker = term.registerMarker(0);
    });
    await parsed(term, "\r\n3\r\n4\r\n5\r\n6");

    // "two" was on line 1 and is still line 1 of the buffer after scrolling.
    expect(marker?.line).toBe(1);
    term.dispose();
  });

  it("reports -1 for a marker whose line left the scrollback", async () => {
    const term = new Terminal({ cols: 20, rows: 2, scrollback: 2, allowProposedApi: true });
    let marker: { line: number } | undefined;

    term.write(new Uint8Array(0), () => {
      marker = term.registerMarker(0);
    });
    await parsed(term, "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng");

    expect(marker?.line).toBe(-1);
    term.dispose();
  });
});
