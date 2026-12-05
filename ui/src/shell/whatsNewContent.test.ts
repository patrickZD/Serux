import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { describe, expect, it } from "vitest";

import { PAGE_MS, pageTextKeys, shouldShowWhatsNew, whatsNewFor } from "./whatsNewContent";

// DESIGN.md 3.1.13: what the carousel shows for a version, and when it opens.

const read = (file: string): Record<string, unknown> =>
  JSON.parse(readFileSync(resolve(__dirname, "..", "i18n", file), "utf8")) as Record<string, unknown>;

/** Looks a dotted key up as i18next does: nested first, then the flat remainder. */
function lookup(tree: Record<string, unknown>, key: string): unknown {
  if (key in tree) {
    return tree[key];
  }
  const dot = key.indexOf(".");
  while (dot >= 0) {
    const head = key.slice(0, dot);
    const child = tree[head];
    if (typeof child === "object" && child !== null) {
      return lookup(child as Record<string, unknown>, key.slice(dot + 1));
    }
    return undefined;
  }
  return undefined;
}

describe("whatsNewFor", () => {
  it("has four pages for 0.2.0, each with its own picture", () => {
    const release = whatsNewFor("0.2.0");

    expect(release?.pages.map((p) => p.id)).toEqual(["ai", "ask", "history", "redact"]);
    expect(new Set(release?.pages.map((p) => p.art)).size).toBe(4);
  });

  it("has two pages for 0.2.1, each with its own picture, and sends the last page to web search", () => {
    const release = whatsNewFor("0.2.1");

    expect(release?.pages.map((p) => p.id)).toEqual(["web", "choose"]);
    expect(new Set(release?.pages.map((p) => p.art)).size).toBe(2);
    expect(release?.entry).toBe("search");
    expect(whatsNewFor("0.2.0")?.entry).toBe("endpoints");
  });

  it("has one page for 0.2.5 about the local terminal, and no settings button on it", () => {
    const release = whatsNewFor("0.2.5");

    expect(release?.pages.map((p) => p.id)).toEqual(["local"]);
    expect(release?.pages[0]?.art).toBe("local");
    expect(release?.entry).toBeUndefined();
  });

  it("has three pages for 0.3.0, each with its own picture, and sends the last page to web search", () => {
    const release = whatsNewFor("0.3.0");

    expect(release?.pages.map((p) => p.id)).toEqual(["run", "stop", "proxy"]);
    expect(release?.pages.map((p) => p.art)).toEqual(["run", "stop", "proxy"]);
    expect(release?.entry).toBe("search");
  });

  it("has three pages for 0.3.1, each with its own picture, and no settings button", () => {
    const release = whatsNewFor("0.3.1");

    expect(release?.pages.map((p) => p.id)).toEqual(["chats", "question", "skill"]);
    expect(release?.pages.map((p) => p.art)).toEqual(["chats", "question", "skill"]);
    expect(release?.entry).toBeUndefined();
  });

  it("has nothing for a version that has no prepared content", () => {
    expect(whatsNewFor("0.1.0")).toBeUndefined();
    expect(whatsNewFor("0.2.2")).toBeUndefined();
    expect(whatsNewFor("0.2.6")).toBeUndefined();
    expect(whatsNewFor("")).toBeUndefined();
  });

  it("keeps every release to two to five pages (DESIGN.md 3.1.13)", () => {
    const release = whatsNewFor("0.2.0");

    expect(release?.pages.length).toBeGreaterThanOrEqual(2);
    expect(release?.pages.length).toBeLessThanOrEqual(5);
  });

  it.each(["zh.json", "en.json"])("has a title and a body in %s for every page", (file) => {
    const tree = read(file);
    for (const version of ["0.2.0", "0.2.1", "0.2.5", "0.3.0", "0.3.1"]) {
      for (const page of whatsNewFor(version)?.pages ?? []) {
        const { title, body } = pageTextKeys(version, page.id);

        expect(typeof lookup(tree, title), title).toBe("string");
        expect((lookup(tree, title) as string).length, title).toBeGreaterThan(0);
        expect((lookup(tree, body) as string).length, body).toBeGreaterThan(0);
      }
    }
  });

  it.each(["zh.json", "en.json"])("has words in %s for the button each release ends with", (file) => {
    const tree = read(file);
    for (const entry of ["endpoints", "search"]) {
      expect((lookup(tree, `whatsNew.entry.${entry}`) as string).length, entry).toBeGreaterThan(0);
    }
  });
});

describe("shouldShowWhatsNew", () => {
  it.each([
    ["0.2.0", null, true],
    ["0.2.0", undefined, true],
    ["0.2.0", "0.1.0", true],
    ["0.2.0", "0.2.0", false],
    ["0.2.1", "0.2.0", true],
    ["0.2.1", "0.2.1", false],
    ["0.2.5", "0.2.1", true],
    ["0.2.5", "0.2.5", false],
    ["0.1.0", null, false],
    ["0.3.0", "0.2.5", true],
    ["0.3.0", "0.3.0", false],
    ["0.3.1", "0.3.0", true],
    ["0.3.1", "0.3.1", false],
  ])("for version %s with %s recorded gives %s", (version, seen, expected) => {
    expect(shouldShowWhatsNew(version, seen)).toBe(expected);
  });
});

describe("timing", () => {
  it("pages turn every 8 seconds", () => {
    expect(PAGE_MS).toBe(8000);
  });
});
