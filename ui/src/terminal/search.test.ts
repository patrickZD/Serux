import { describe, expect, it } from "vitest";

import { findMatches, nextIndex } from "./search";

const lines = ["boot ok", "Error: timeout", "retry error 2", "", "done"];

describe("findMatches", () => {
  it("finds plain text ignoring case by default", () => {
    const found = findMatches(lines, "error", { regex: false });

    expect(found).toEqual({
      ok: true,
      matches: [
        { line: 1, start: 0, end: 5 },
        { line: 2, start: 6, end: 11 },
      ],
    });
  });

  it("can match case exactly", () => {
    const found = findMatches(lines, "error", { regex: false, caseSensitive: true });

    expect(found).toEqual({ ok: true, matches: [{ line: 2, start: 6, end: 11 }] });
  });

  it("treats regex characters as plain text when regex is off", () => {
    const found = findMatches(["a.b", "axb"], "a.b", { regex: false });

    expect(found).toEqual({ ok: true, matches: [{ line: 0, start: 0, end: 3 }] });
  });

  it("uses the pattern when regex is on", () => {
    const found = findMatches(["a.b", "axb"], "a.b", { regex: true });

    expect(found).toEqual({
      ok: true,
      matches: [
        { line: 0, start: 0, end: 3 },
        { line: 1, start: 0, end: 3 },
      ],
    });
  });

  it("reports a broken pattern instead of throwing", () => {
    const found = findMatches(lines, "(", { regex: true });

    expect(found.ok).toBe(false);
  });

  it("finds every occurrence on one line", () => {
    const found = findMatches(["ab ab ab"], "ab", { regex: false });

    expect(found.ok && found.matches.map((m) => m.start)).toEqual([0, 3, 6]);
  });

  it("returns no matches for an empty query", () => {
    expect(findMatches(lines, "", { regex: false })).toEqual({ ok: true, matches: [] });
    expect(findMatches(lines, "", { regex: true })).toEqual({ ok: true, matches: [] });
  });

  it("does not loop forever on a pattern that matches nothing wide", () => {
    const found = findMatches(["abc"], "x*", { regex: true });

    expect(found.ok).toBe(true);
  });

  it("stops at the limit so a huge buffer cannot freeze the page", () => {
    const many = Array.from({ length: 50 }, () => "a a a a a");

    const found = findMatches(many, "a", { regex: false, limit: 100 });

    expect(found.ok && found.matches).toHaveLength(100);
  });

  it("matches Chinese text", () => {
    const found = findMatches(["启动完成"], "完成", { regex: false });

    expect(found).toEqual({ ok: true, matches: [{ line: 0, start: 2, end: 4 }] });
  });
});

describe("nextIndex", () => {
  it("moves forward and wraps around", () => {
    expect(nextIndex(0, 3, 1)).toBe(1);
    expect(nextIndex(2, 3, 1)).toBe(0);
  });

  it("moves backward and wraps around", () => {
    expect(nextIndex(1, 3, -1)).toBe(0);
    expect(nextIndex(0, 3, -1)).toBe(2);
  });

  it("has nowhere to go without matches", () => {
    expect(nextIndex(0, 0, 1)).toBe(-1);
  });
});

describe("findMatches whole word", () => {
  const text = ["foo bar", "foobar", "bar", "bar_x", "(bar)"];

  it("skips matches that sit inside a longer word", () => {
    const found = findMatches(text, "bar", { regex: false, wholeWord: true });

    expect(found).toEqual({
      ok: true,
      matches: [
        { line: 0, start: 4, end: 7 },
        { line: 2, start: 0, end: 3 },
        { line: 4, start: 1, end: 4 },
      ],
    });
  });

  it("applies to a pattern as well, around the whole pattern", () => {
    const found = findMatches(text, "ba.|foo", { regex: true, wholeWord: true });

    expect(found.ok && found.matches.map((m) => m.line)).toEqual([0, 0, 2, 4]);
  });

  it("combines with case matching", () => {
    const found = findMatches(["Bar bar"], "bar", { regex: false, wholeWord: true, caseSensitive: true });

    expect(found).toEqual({ ok: true, matches: [{ line: 0, start: 4, end: 7 }] });
  });

  it("is off by default", () => {
    const found = findMatches(["foobar"], "bar", { regex: false });

    expect(found.ok && found.matches).toHaveLength(1);
  });
});
