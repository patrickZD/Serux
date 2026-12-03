import { describe, expect, it } from "vitest";

import { MIRROR_TAIL_LINES, TailBuffer } from "./tailLines";

// DESIGN.md 3.1.20, AC-212: the strip keeps the newest lines of an action as plain text.
describe("TailBuffer", () => {
  it("keeps whole lines and the line that is still being written", () => {
    const tail = new TailBuffer(5);
    tail.push("one\ntwo\nthr");
    expect(tail.lines()).toEqual(["one", "two", "thr"]);
    tail.push("ee\n");
    expect(tail.lines()).toEqual(["one", "two", "three"]);
  });

  it("keeps only the newest lines", () => {
    const tail = new TailBuffer(3);
    tail.push(Array.from({ length: 10 }, (_, i) => `line ${i}`).join("\n") + "\n");
    expect(tail.lines()).toEqual(["line 7", "line 8", "line 9"]);
  });

  it("holds 20 lines by default", () => {
    expect(MIRROR_TAIL_LINES).toBe(20);
    const tail = new TailBuffer();
    tail.push(Array.from({ length: 50 }, (_, i) => `n${i}`).join("\n"));
    expect(tail.lines()).toHaveLength(20);
    expect(tail.lines().at(-1)).toBe("n49");
  });

  it("drops color and cursor sequences and other control characters", () => {
    const tail = new TailBuffer(5);
    tail.push("\u001b[31mred\u001b[0m \u001b]0;title\u0007ok\u0000\u0008!\n");
    expect(tail.lines()).toEqual(["red ok!"]);
  });

  it("joins a sequence split over two chunks", () => {
    const tail = new TailBuffer(5);
    tail.push("a\u001b[3");
    tail.push("1mb\n");
    expect(tail.lines()).toEqual(["ab"]);
  });

  it("treats CRLF as a line end and a lone CR as a rewrite of the line", () => {
    const tail = new TailBuffer(5);
    tail.push("first\r\nprogress 10%\rprogress 90%\r\n");
    expect(tail.lines()).toEqual(["first", "progress 90%"]);
  });

  it("shows markup as text and never as a tag", () => {
    const tail = new TailBuffer(5);
    tail.push("<img src=x onerror=alert(1)>\n");
    expect(tail.lines()).toEqual(["<img src=x onerror=alert(1)>"]);
  });

  it("does not grow without bound on a very long line", () => {
    const tail = new TailBuffer(3);
    tail.push("x".repeat(500_000));
    expect(tail.lines().join("").length).toBeLessThanOrEqual(64 * 1024);
  });
});
