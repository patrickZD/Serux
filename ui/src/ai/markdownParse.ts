// A small, safe Markdown subset parser (DESIGN.md 3.6.1, RL-15).
//
// It turns text into plain data: no HTML string is ever produced, angle brackets
// are ordinary characters, images and links carry their text and URL as text.
// Input may stop anywhere (a stream): an unclosed construct stays literal text
// until its closing mark arrives, so earlier blocks never change shape.

export type Inline =
  | { t: "text"; s: string }
  | { t: "code"; s: string }
  | { t: "strong"; c: Inline[] }
  | { t: "em"; c: Inline[] }
  | { t: "link"; c: Inline[]; url: string }
  | { t: "image"; alt: string; url: string }
  | { t: "br" };

/** `raw` is the source of the block: two parses of a growing text share the raw of every finished block. */
export type Block = { raw: string } & (
  | { t: "p"; c: Inline[] }
  | { t: "heading"; level: 1 | 2 | 3 | 4; c: Inline[] }
  | { t: "code"; lang: string; text: string }
  | { t: "raw"; text: string }
  | { t: "list"; ordered: boolean; start: number; items: Inline[][] }
  | { t: "quote"; blocks: Block[] }
  | { t: "hr" }
  | { t: "table"; text: string }
);

const MAX_DEPTH = 4;
const FENCE = /^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)[^`]*$/;
const HEADING = /^ {0,3}(#{1,4})\s+(.*?)(?:\s+#+)?\s*$/;
const RULE = /^ {0,3}([-*_])(?: *\1){2,} *$/;
const QUOTE = /^ {0,3}> ?/;
const ITEM = /^ {0,3}([-*+]|\d{1,9}[.)])\s+(.*)$/;
const TABLE_RULE = /^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)+\|?\s*$/;
const LANG = /^[\w+#.-]{1,20}$/;

function startsBlock(line: string): boolean {
  return FENCE.test(line) || HEADING.test(line) || RULE.test(line) || QUOTE.test(line) || ITEM.test(line);
}

function isItemOrdered(line: string): boolean {
  return /^ {0,3}\d/.test(line);
}

function parseFence(lines: string[], at: number): { block: Block; next: number } {
  const open = FENCE.exec(lines[at] ?? "");
  const mark = open?.[1] ?? "```";
  const lang = open?.[2] ?? "";
  const closer = new RegExp(`^ {0,3}${mark[0] === "`" ? "`" : "~"}{${mark.length},}\\s*$`);
  let end = at + 1;
  while (end < lines.length && !closer.test(lines[end] ?? "")) {
    end += 1;
  }
  if (end >= lines.length) {
    const raw = lines.slice(at).join("\n");
    return { block: { t: "raw", text: raw, raw }, next: lines.length };
  }
  const text = lines.slice(at + 1, end).join("\n");
  const raw = lines.slice(at, end + 1).join("\n");
  return { block: { t: "code", lang: LANG.test(lang) ? lang : "", text, raw }, next: end + 1 };
}

function parseList(lines: string[], at: number): { block: Block; next: number } {
  const ordered = isItemOrdered(lines[at] ?? "");
  const start = ordered ? Number.parseInt(/\d+/.exec(lines[at] ?? "")?.[0] ?? "1", 10) : 1;
  const items: string[] = [];
  let i = at;
  while (i < lines.length) {
    const line = lines[i] ?? "";
    const m = ITEM.exec(line);
    if (m !== null && isItemOrdered(line) === ordered && !RULE.test(line)) {
      items.push(m[2] ?? "");
    } else if (line.trim() !== "" && /^\s{2,}\S/.test(line) && items.length > 0) {
      items[items.length - 1] += `\n${line.trim()}`;
    } else if (line.trim() === "" && itemFollows(lines, i + 1, ordered)) {
      i += 1;
      continue;
    } else {
      break;
    }
    i += 1;
  }
  const raw = lines.slice(at, i).join("\n");
  return { block: { t: "list", ordered, start, items: items.map((s) => parseLines(s)), raw }, next: i };
}

function itemFollows(lines: string[], from: number, ordered: boolean): boolean {
  let i = from;
  while (i < lines.length && (lines[i] ?? "").trim() === "") {
    i += 1;
  }
  const line = lines[i] ?? "";
  return ITEM.test(line) && isItemOrdered(line) === ordered && !RULE.test(line);
}

function parseTable(lines: string[], at: number): { block: Block; next: number } {
  let i = at + 2;
  while (i < lines.length && (lines[i] ?? "").includes("|") && (lines[i] ?? "").trim() !== "") {
    i += 1;
  }
  const raw = lines.slice(at, i).join("\n");
  return { block: { t: "table", text: raw, raw }, next: i };
}

function parseQuote(lines: string[], at: number, depth: number): { block: Block; next: number } {
  let i = at;
  const inner: string[] = [];
  while (i < lines.length && QUOTE.test(lines[i] ?? "")) {
    inner.push((lines[i] ?? "").replace(QUOTE, ""));
    i += 1;
  }
  const blocks = depth + 1 >= MAX_DEPTH ? [paragraph(inner)] : parseBlocks(inner, depth + 1);
  return { block: { t: "quote", blocks, raw: lines.slice(at, i).join("\n") }, next: i };
}

function paragraph(lines: string[]): Block {
  return { t: "p", c: parseLines(lines.join("\n")), raw: lines.join("\n") };
}

function parseLines(text: string): Inline[] {
  const out: Inline[] = [];
  text.split("\n").forEach((line, i) => {
    if (i > 0) {
      out.push({ t: "br" });
    }
    out.push(...parseInline(line, 0));
  });
  return out;
}

function parseParagraph(lines: string[], at: number): { block: Block; next: number } {
  let i = at + 1;
  while (i < lines.length && (lines[i] ?? "").trim() !== "" && !startsBlock(lines[i] ?? "")) {
    i += 1;
  }
  return { block: paragraph(lines.slice(at, i)), next: i };
}

function parseBlocks(lines: string[], depth: number): Block[] {
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? "";
    const heading = HEADING.exec(line);
    let step: { block: Block; next: number };
    if (line.trim() === "") {
      i += 1;
      continue;
    } else if (FENCE.test(line)) {
      step = parseFence(lines, i);
    } else if (heading !== null) {
      const level = (heading[1] ?? "#").length as 1 | 2 | 3 | 4;
      step = { block: { t: "heading", level, c: parseInline(heading[2] ?? "", 0), raw: line }, next: i + 1 };
    } else if (RULE.test(line)) {
      step = { block: { t: "hr", raw: line }, next: i + 1 };
    } else if (QUOTE.test(line)) {
      step = parseQuote(lines, i, depth);
    } else if (ITEM.test(line)) {
      step = parseList(lines, i);
    } else if (line.includes("|") && TABLE_RULE.test(lines[i + 1] ?? "")) {
      step = parseTable(lines, i);
    } else {
      step = parseParagraph(lines, i);
    }
    blocks.push(step.block);
    i = step.next;
  }
  return blocks;
}

/** Blocks of `text`. Never throws and never returns markup. */
export function parseMarkdown(text: string): Block[] {
  return parseBlocks(text.replace(/\r\n?/g, "\n").split("\n"), 0);
}

// MARK: inline

const LINK = /\[([^\]\n]+)\]\(([^)\s]*)(?:\s+"[^"]*")?\)/y;
const IMAGE = /!\[([^\]\n]*)\]\(([^)\s]*)(?:\s+"[^"]*")?\)/y;
const PUNCT = /[\\`*_{}[\]()#+\-.!|<>~]/;

function isWord(ch: string | undefined): boolean {
  return ch !== undefined && /[\p{L}\p{N}]/u.test(ch);
}

function matchAt(re: RegExp, s: string, at: number): RegExpExecArray | null {
  re.lastIndex = at;
  return re.exec(s);
}

/** The end of an inline code span opened at `at`, or null while it is unclosed. */
function codeSpan(s: string, at: number): { node: Inline; next: number } | null {
  let n = 1;
  while (s[at + n] === "`") {
    n += 1;
  }
  const mark = "`".repeat(n);
  let close = s.indexOf(mark, at + n);
  while (close >= 0 && s[close + n] === "`") {
    close = s.indexOf(mark, close + n + 1);
  }
  if (close < 0) {
    return null;
  }
  let body = s.slice(at + n, close);
  if (body.length > 2 && body.startsWith(" ") && body.endsWith(" ")) {
    body = body.slice(1, -1);
  }
  return { node: { t: "code", s: body }, next: close + n };
}

function emphasis(s: string, at: number, depth: number): { node: Inline; next: number } | null {
  const ch = s[at] ?? "";
  const double = s[at + 1] === ch;
  const mark = double ? ch + ch : ch;
  const from = at + mark.length;
  if (from >= s.length || /\s/.test(s[from] ?? "") || s[from] === ch) {
    return null;
  }
  if (ch === "_" && isWord(s[at - 1])) {
    return null;
  }
  for (let j = s.indexOf(mark, from); j >= 0; j = s.indexOf(mark, j + 1)) {
    const closes = j > from && !/\s/.test(s[j - 1] ?? "") && (double || s[j + 1] !== ch) && s[j - 1] !== ch;
    if (closes && !(ch === "_" && isWord(s[j + mark.length]))) {
      const c = parseInline(s.slice(from, j), depth + 1);
      return { node: double ? { t: "strong", c } : { t: "em", c }, next: j + mark.length };
    }
  }
  return null;
}

function bracket(s: string, at: number, depth: number): { node: Inline; next: number } | null {
  const image = s[at] === "!" ? matchAt(IMAGE, s, at) : null;
  if (image !== null) {
    return { node: { t: "image", alt: image[1] ?? "", url: image[2] ?? "" }, next: at + image[0].length };
  }
  const link = s[at] === "[" ? matchAt(LINK, s, at) : null;
  if (link !== null) {
    // No second link inside the text of a link.
    const c = parseInlineNodes(link[1] ?? "", depth + 1);
    return { node: { t: "link", c, url: link[2] ?? "" }, next: at + link[0].length };
  }
  return null;
}

function special(s: string, at: number, depth: number): { node: Inline; next: number } | null {
  switch (s[at]) {
    case "`":
      return codeSpan(s, at);
    case "*":
    case "_":
      return emphasis(s, at, depth);
    case "!":
    case "[":
      return bracket(s, at, depth);
    default:
      return null;
  }
}

const BARE_URL = /https?:\/\/[^\s<>"'`()[\]]+/g;
/** What ends a sentence, and is not part of the address in front of it. */
const URL_TAIL = /[.,;:!?，。；：！？、）)]+$/;

/** A whole code span that is only an address. */
function onlyAddress(s: string): boolean {
  return /^https?:\/\/[^\s<>"'`]+$/.test(s);
}

/**
 * The addresses in plain text become links; the rest stays text. A link whose
 * address may not be opened is drawn as text with the address by the renderer
 * (DESIGN.md 4.9.15), so nothing here decides what is safe.
 */
function autolink(nodes: Inline[]): Inline[] {
  const out: Inline[] = [];
  for (const node of nodes) {
    if (node.t === "code" && onlyAddress(node.s)) {
      out.push({ t: "link", c: [node], url: node.s });
    } else if (node.t !== "text") {
      out.push(node);
    } else {
      let from = 0;
      for (const hit of node.s.matchAll(BARE_URL)) {
        const url = hit[0].replace(URL_TAIL, "");
        const at = hit.index ?? 0;
        if (at > from) {
          out.push({ t: "text", s: node.s.slice(from, at) });
        }
        out.push({ t: "link", c: [{ t: "text", s: url }], url });
        from = at + url.length;
      }
      if (from < node.s.length) {
        out.push({ t: "text", s: node.s.slice(from) });
      }
    }
  }
  return out;
}

/** Inline nodes of one line (or of text with newlines kept as characters). */
export function parseInline(s: string, depth: number): Inline[] {
  return autolink(parseInlineNodes(s, depth));
}

function parseInlineNodes(s: string, depth: number): Inline[] {
  const out: Inline[] = [];
  let buf = "";
  const flush = () => {
    if (buf !== "") {
      out.push({ t: "text", s: buf });
      buf = "";
    }
  };
  let i = 0;
  while (i < s.length) {
    const ch = s[i] ?? "";
    if (ch === "\\" && PUNCT.test(s[i + 1] ?? "")) {
      buf += s[i + 1];
      i += 2;
      continue;
    }
    const hit = depth < MAX_DEPTH ? special(s, i, depth) : null;
    if (hit === null) {
      // A run of backticks that did not close stays together, so it is not retried inside.
      const run = ch === "`" ? /^`+/.exec(s.slice(i))?.[0] ?? ch : ch;
      buf += run;
      i += run.length;
      continue;
    }
    flush();
    out.push(hit.node);
    i = hit.next;
  }
  flush();
  return out;
}
