import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Markdown } from "./Markdown";
import { parseMarkdown, type Block, type Inline } from "./markdownParse";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

function md(text: string) {
  return render(<Markdown text={text} />).container;
}

describe("addresses an answer writes without link syntax", () => {
  const links = (c: HTMLElement) => [...c.querySelectorAll("a[role=link]")].map((a) => a.textContent);

  it("a bare address in a sentence is a link, without the full stop that ends the sentence", () => {
    const c = md("See https://docs.example.org/guide/start. Then reboot.");
    expect(links(c)).toEqual(["https://docs.example.org/guide/start"]);
    expect(c.textContent).toContain("start. Then reboot.");
  });

  it("an address alone in backticks is a link and keeps the look of code", () => {
    const c = md("Open `https://docs.example.org/a` first.");
    expect(links(c)).toEqual(["https://docs.example.org/a"]);
    expect(c.querySelector("a code")).not.toBeNull();
  });

  it("code that is more than an address stays code", () => {
    const c = md("Run `curl https://docs.example.org/a` now.");
    expect(links(c)).toEqual([]);
    expect(c.querySelector("code")?.textContent).toBe("curl https://docs.example.org/a");
  });

  it("an address that may not be opened stays text with its address visible", () => {
    const c = md("Try http://127.0.0.1:8080/ and `file:///etc/passwd` and https://user:pw@example.org/x");
    expect(links(c)).toEqual([]);
    expect(c.textContent).toContain("127.0.0.1:8080");
  });

  it("an address inside a link keeps the link's own text", () => {
    const c = md("[the guide](https://docs.example.org/guide)");
    // The host is added after text that does not name it (DESIGN.md 4.9.15).
    expect(links(c)).toEqual(["the guide (docs.example.org)"]);
  });

  it("keeps the added host outside the underlined text of the link", () => {
    // An underline set on the anchor runs under everything inside it, so the host
    // sat inside the link text visually. Only the text carries the underline now;
    // the host stays inside the anchor, so a click on it still asks to open.
    const c = md("[the guide](https://docs.example.org/guide)");
    const anchor = c.querySelector("a");
    const text = anchor?.querySelector(".srx-md__linktext");
    const host = anchor?.querySelector(".srx-md__url");
    expect(text?.textContent).toBe("the guide");
    expect(host?.textContent?.trim()).toBe("(docs.example.org)");
    expect(text?.contains(host ?? null)).toBe(false);
    expect(anchor?.getAttribute("title")).toBe("https://docs.example.org/guide");
  });

  it("adds no host after link text that already names it", () => {
    const c = md("[docs.example.org](https://docs.example.org/guide)");
    expect(c.querySelector("a .srx-md__url")).toBeNull();
    expect(c.querySelector("a .srx-md__linktext")?.textContent).toBe("docs.example.org");
  });

  it("an address in the text of a link does not make a second link inside it", () => {
    const c = md("[see https://docs.example.org/a](https://docs.example.org/a)");
    expect(c.querySelectorAll("a a")).toHaveLength(0);
    expect(links(c)).toHaveLength(1);
  });

  it("an address inside a fenced block is not a link", () => {
    const c = md("```\nhttps://docs.example.org/a\n```");
    expect(links(c)).toEqual([]);
  });
});

describe("Markdown blocks", () => {
  it("makes paragraphs and keeps single line breaks", () => {
    const c = md("one\ntwo\n\nthree");
    const paragraphs = c.querySelectorAll("p");
    expect(paragraphs).toHaveLength(2);
    expect(paragraphs[0]?.querySelectorAll("br")).toHaveLength(1);
    expect(paragraphs[0]?.textContent).toBe("onetwo");
  });

  it("maps headings 1 to 4 to compact levels and leaves #five as text", () => {
    const c = md("# a\n## b\n### c\n#### d\n##### e");
    expect(c.querySelectorAll("[role=heading]")).toHaveLength(4);
    expect(c.querySelector(".srx-md__h1")?.textContent).toBe("a");
    expect(c.querySelector(".srx-md__h4")?.textContent).toBe("d");
    expect(c.querySelector("p")?.textContent).toBe("##### e");
  });

  it("renders unordered and ordered lists", () => {
    const c = md("- a\n- **b**\n\n1. x\n2. y");
    expect(c.querySelectorAll("ul > li")).toHaveLength(2);
    expect(c.querySelectorAll("ol > li")).toHaveLength(2);
    expect(c.querySelector("ul strong")?.textContent).toBe("b");
  });

  it("starts an ordered list at its own number", () => {
    expect(md("3. a\n4. b").querySelector("ol")?.getAttribute("start")).toBe("3");
  });

  it("renders blockquote and horizontal rule", () => {
    const c = md("> quoted **x**\n\n---\n\nafter");
    expect(c.querySelector("blockquote strong")?.textContent).toBe("x");
    expect(c.querySelector("hr")).not.toBeNull();
  });

});

/** Every cell of a table block as plain text, header row first. */
function tableCells(block: Block | undefined): string[][] {
  if (block?.t !== "table") {
    throw new Error(`not a table: ${block?.t ?? "nothing"}`);
  }
  const flat = (c: readonly Inline[]): string =>
    c.map((n) => (n.t === "text" || n.t === "code" ? n.s : n.t === "br" || n.t === "image" ? "" : flat(n.c))).join("");
  return [block.head, ...block.rows].map((row) => row.map(flat));
}

describe("Markdown tables: parsing", () => {
  it("reads the alignment of each column from the delimiter row", () => {
    const [block] = parseMarkdown("| a | b | c | d |\n|:--|:-:|--:|---|\n| 1 | 2 | 3 | 4 |");
    expect(block?.t === "table" && block.align).toEqual(["left", "center", "right", "none"]);
    expect(tableCells(block)).toEqual([
      ["a", "b", "c", "d"],
      ["1", "2", "3", "4"],
    ]);
  });

  it("keeps an escaped pipe in its cell, inside code too", () => {
    const [block] = parseMarkdown("| a | b |\n|---|---|\n| x \\| y | `p\\|q` |");
    expect(tableCells(block)[1]).toEqual(["x | y", "p|q"]);
  });

  it("does not split a cell on a pipe inside a code span", () => {
    const [block] = parseMarkdown("| cmd | note |\n|---|---|\n| `dmesg | tail` | last lines |");
    expect(tableCells(block)[1]).toEqual(["dmesg | tail", "last lines"]);
    expect(block?.t === "table" && block.rows[0]?.[0]).toEqual([{ t: "code", s: "dmesg | tail" }]);
  });

  it("pads a short row with empty cells and drops extra cells", () => {
    const [block] = parseMarkdown("| a | b |\n|---|---|\n| 1 |\n| 1 | 2 | 3 |");
    expect(tableCells(block)).toEqual([
      ["a", "b"],
      ["1", ""],
      ["1", "2"],
    ]);
  });

  it("needs no leading or trailing pipes", () => {
    const [block] = parseMarkdown("a | b\n--- | ---\n1 | 2");
    expect(tableCells(block)).toEqual([
      ["a", "b"],
      ["1", "2"],
    ]);
  });

  it("ends at a blank line and at a line without a pipe", () => {
    const blank = parseMarkdown("| a | b |\n|---|---|\n| 1 | 2 |\n\n| c | d |");
    expect(blank.map((b) => b.t)).toEqual(["table", "p"]);
    expect(tableCells(blank[0])).toHaveLength(2);
    const plain = parseMarkdown("| a | b |\n|---|---|\n| 1 | 2 |\nafter");
    expect(plain.map((b) => b.t)).toEqual(["table", "p"]);
    expect(plain[1]?.raw).toBe("after");
  });

  it("may follow a paragraph line directly", () => {
    const blocks = parseMarkdown("The checks:\n| a | b |\n|---|---|\n| 1 | 2 |");
    expect(blocks.map((b) => b.t)).toEqual(["p", "table"]);
    expect(blocks[0]?.raw).toBe("The checks:");
  });

  it.each([
    ["a line with a pipe alone", "a | b"],
    ["two rows without a delimiter row", "| a | b |\n| c | d |"],
    ["a delimiter row with fewer cells than the header", "| a | b |\n|---|"],
    ["a delimiter row with other text", "| a | b |\n|---|x--|"],
  ])("is not a table: %s", (_name, text) => {
    expect(parseMarkdown(text).map((b) => b.t)).toEqual(["p"]);
  });
});
describe("Markdown tables: rendering", () => {
  const answer = [
    "| 判断 | 板上证据 |",
    "|---|:--:|",
    "| **磁盘上有 `mac80211.ko`** | 模块元数据中的 `filename` |",
    "| **`vermagic` 匹配** | 它的 `vermagic` 是 `5.15.148-rt-ms` |",
  ].join("\n");

  it("draws a table with a header row and body rows, not raw pipes", () => {
    const c = md(answer);
    expect(c.querySelectorAll("table thead th[scope=col]")).toHaveLength(2);
    expect(c.querySelectorAll("table tbody tr")).toHaveLength(2);
    expect(c.querySelector("pre")).toBeNull();
    expect(c.textContent).not.toContain("|");
    expect(c.textContent).not.toContain("**");
  });

  it("parses bold and code inside cells", () => {
    const c = md(answer);
    expect(c.querySelector("tbody td strong")?.textContent).toBe("磁盘上有 mac80211.ko");
    expect(c.querySelector("tbody td strong code")?.textContent).toBe("mac80211.ko");
    expect([...c.querySelectorAll("tbody tr:last-child td:last-child code")].map((e) => e.textContent)).toEqual([
      "vermagic",
      "5.15.148-rt-ms",
    ]);
  });

  it("puts the alignment of a column on its cells as a class", () => {
    const c = md(answer);
    expect(c.querySelector("thead th:last-child")?.className).toBe("srx-md__cell--center");
    expect(c.querySelector("tbody td:last-child")?.className).toBe("srx-md__cell--center");
    expect(c.querySelector("tbody td:first-child")?.getAttribute("class")).toBeNull();
  });

  it("wraps the table in its own labelled box that scrolls sideways", () => {
    const box = md(answer).querySelector(".srx-md__tablewrap");
    expect(box?.getAttribute("role")).toBe("region");
    expect(box?.getAttribute("aria-label")).toBe("Table");
    expect(box?.getAttribute("tabindex")).toBe("0");
    expect(box?.firstElementChild?.tagName).toBe("TABLE");
  });

  it("gives a link in a cell the usual link check and host rule", () => {
    const c = md("| doc |\n|---|\n| [the guide](https://docs.example.org/g) |\n| [bad](javascript:alert(1)) |");
    expect(c.querySelector("td a[role=link]")?.textContent).toBe("the guide (docs.example.org)");
    expect(c.querySelectorAll("a")).toHaveLength(1);
    expect(c.querySelector("[href]")).toBeNull();
  });

  it("shows markup in a cell as text, not as an element", () => {
    const c = md("| a |\n|---|\n| <b>x</b> |");
    expect(c.querySelector("td")?.textContent).toBe("<b>x</b>");
    expect(c.querySelector("td b")).toBeNull();
  });

  it("has a header and no body when only the delimiter row has arrived", () => {
    const c = md("| a | b |\n|---|---|");
    expect(c.querySelectorAll("th")).toHaveLength(2);
    expect(c.querySelector("tbody")).toBeNull();
  });
});

describe("Markdown tables while streaming", () => {
  const rows = "| a | b |\n|---|---|\n| 1 | 2 |\n";

  it("is text until the delimiter row has ended", () => {
    const c = render(<Markdown text={"| a | b |\n|---|---|"} growing />).container;
    expect(c.querySelector("table")).toBeNull();
    expect(c.textContent).toBe("| a | b ||---|---|");
  });

  it("shows the finished rows and keeps the line being written as text below the table", () => {
    const c = render(<Markdown text={`${rows}| 3 | **x`} growing />).container;
    expect(c.querySelectorAll("tbody tr")).toHaveLength(1);
    expect(c.querySelector(".srx-md__tablewrap + p")?.textContent).toBe("| 3 | **x");
  });

  it("takes the last row into the table once its line ends or the answer ends", () => {
    const ended = render(<Markdown text={`${rows}| 3 | 4 |\n`} growing />).container;
    expect(ended.querySelectorAll("tbody tr")).toHaveLength(2);
    cleanup();
    const view = render(<Markdown text={`${rows}| 3 | **4**`} growing />);
    view.rerender(<Markdown text={`${rows}| 3 | **4**`} growing={false} />);
    expect(view.container.querySelectorAll("tbody tr")).toHaveLength(2);
    expect(view.container.querySelector("tbody tr:last-child strong")?.textContent).toBe("4");
    expect(view.container.querySelector("p")).toBeNull();
  });

  it("turns the same text into a table when the answer ends on the delimiter row", () => {
    const view = render(<Markdown text={"| a | b |\n|---|---|"} growing />);
    view.rerender(<Markdown text={"| a | b |\n|---|---|"} growing={false} />);
    expect(view.container.querySelector("table")).not.toBeNull();
    expect(view.container.querySelector("p")).toBeNull();
  });
});

describe("Markdown inline", () => {
  it("renders bold, italic and inline code", () => {
    const c = md("a **b** and *c* and _d_ and `e*f*`");
    expect(c.querySelector("strong")?.textContent).toBe("b");
    expect(c.querySelectorAll("em")).toHaveLength(2);
    expect(c.querySelector("code")?.textContent).toBe("e*f*");
  });

  it("does not turn snake_case or a spaced star into emphasis", () => {
    const c = md("set max_retry_count to 2 * 3 * 4");
    expect(c.querySelector("em")).toBeNull();
  });

  it("keeps an unclosed emphasis or code span as plain text", () => {
    const c = md("start **not closed and `open");
    expect(c.querySelector("strong, code")).toBeNull();
    expect(c.textContent).toBe("start **not closed and `open");
  });

  it("honours a backslash escape", () => {
    expect(md("\\*lit\\*").querySelector("em")).toBeNull();
    expect(md("\\*lit\\*").textContent).toBe("*lit*");
  });
});

describe("Markdown code blocks", () => {
  it("shows the language and a copy button, and copies the raw text", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const c = md("```bash\nls -la\n<b>x</b>\n```");
    expect(c.querySelector(".srx-md__lang")?.textContent).toBe("bash");
    expect(c.querySelector("pre code")?.textContent).toBe("ls -la\n<b>x</b>");
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("ls -la\n<b>x</b>"));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copied" })).toBeTruthy());
  });

  it("has copy, paste into terminal and download, and no button that runs anything", () => {
    md("```\nreboot\n```");
    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(names).toHaveLength(3);
    expect(names[0]).toBe("Copy");
    expect(names[1]).toMatch(/^Paste into terminal/);
    expect(names[2]).toBe("Download");
    // Without a serial or SSH tab behind the answer there is nowhere to paste.
    expect((screen.getByRole("button", { name: /Paste into terminal/ }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("keeps an unclosed fence as plain text until it closes", () => {
    const open = md("before\n\n```python\nprint(1)\nprint(2)");
    expect(open.querySelector("pre code")).toBeNull();
    expect(open.querySelector(".srx-md__raw")?.textContent).toBe("```python\nprint(1)\nprint(2)");
    cleanup();
    const closed = md("before\n\n```python\nprint(1)\nprint(2)\n```");
    expect(closed.querySelector("pre code")?.textContent).toBe("print(1)\nprint(2)");
  });

  it("does not close a fence on a shorter fence line inside it", () => {
    const c = md("````\n```\ninner\n```\n````");
    expect(c.querySelector("pre code")?.textContent).toBe("```\ninner\n```");
  });
});

describe("Markdown safety (RL-15)", () => {
  const hostile = [
    '<img src=x onerror="alert(1)">',
    "<script>alert(1)</script>",
    "![x](https://a/b)",
    "[click](javascript:alert(1))",
    "[ok](https://example.test/path)",
    "<a href='javascript:alert(1)'>x</a>",
  ].join("\n\n");

  it("makes no img, script, anchor or event attribute", () => {
    const c = md(hostile);
    expect(c.querySelector("img, script, [onerror], [href], [src]")).toBeNull();
  });

  it("shows angle brackets as text", () => {
    expect(md("<script>alert(1)</script>").textContent).toBe("<script>alert(1)</script>");
  });

  it("shows a refused link as its text with the URL visible, and an image as alt text and URL", () => {
    const c = md("[click](ftp://example.test/p) and ![logo](https://a/b.png)");
    expect(c.textContent).toBe("click (ftp://example.test/p) and logo (https://a/b.png)");
    expect(c.querySelector(".srx-md__url")?.textContent?.trim()).toBe("(ftp://example.test/p)");
    expect(c.querySelector("a")).toBeNull();
  });

  it("does not use dangerouslySetInnerHTML", async () => {
    const { readFileSync } = await import("node:fs");
    const source = readFileSync(`${process.cwd()}/ui/src/ai/Markdown.tsx`, "utf8");
    expect(source).not.toContain("dangerouslySetInnerHTML");
  });
});

describe("Markdown while streaming", () => {
  const sample = "# T\n\nA **bold** and `code` [l](http://x/y)\n\n- a\n- b\n\n```sh\nls\n```\n\n> q\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

  it("renders every prefix without throwing and without an image element or href", () => {
    for (let n = 0; n <= sample.length; n += 1) {
      const c = render(<Markdown text={sample.slice(0, n)} />).container;
      expect(c.querySelector("img, script, [href]")).toBeNull();
      cleanup();
    }
    // One render per character of the sample: it runs in a second alone and several
    // times that when the whole suite runs at once, so it gets more than the default 5 s.
  }, 60_000);

  it("changes only the last block when text is appended to it", () => {
    const before = parseMarkdown("one\n\ntwo\n\nthr");
    const after = parseMarkdown("one\n\ntwo\n\nthree");
    expect(after.map((b) => b.raw).slice(0, 2)).toEqual(before.map((b) => b.raw).slice(0, 2));
    expect(after[2]?.raw).not.toBe(before[2]?.raw);
  });

  it("parses and renders a 50 KB message within a loose time limit", () => {
    const unit = "Paragraph with **bold**, `code`, _em_ and [link](https://x.test/a).\n\n- item one\n- item two\n\n```c\nint a = 1;\n```\n\n";
    const text = unit.repeat(Math.ceil(50_000 / unit.length));
    const start = performance.now();
    const view = render(<Markdown text={text} />);
    const grown = performance.now();
    view.rerender(<Markdown text={`${text}tail`} />);
    const end = performance.now();
    expect(text.length).toBeGreaterThanOrEqual(50_000);
    // About 0.3 s alone. The bound is wide because the suite runs in parallel on a busy
    // machine; it still fails for a parser that goes quadratic on a long message.
    expect(grown - start).toBeLessThan(10_000);
    expect(end - grown).toBeLessThan(10_000);
  }, 60_000);
});
