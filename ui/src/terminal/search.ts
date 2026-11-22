// Search over terminal lines (F-TERM-03, T27). Pure: it takes the text of the
// lines and returns where the query was found, so it is tested without xterm.

export interface SearchOptions {
  /** Treat the query as a regular expression. */
  regex: boolean;
  caseSensitive?: boolean;
  /** Match only where the text is not part of a longer word (letters, digits, underscore). */
  wholeWord?: boolean;
  /** Most matches to return. Keeps a huge buffer from freezing the page. */
  limit?: number;
}

export interface Match {
  /** Index into the lines that were searched. */
  line: number;
  /** Column range in that line, end exclusive, in UTF-16 units. */
  start: number;
  end: number;
}

export type SearchResult = { ok: true; matches: Match[] } | { ok: false; reason: string };

export const DEFAULT_MATCH_LIMIT = 1000;

function escapeRegex(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function findMatches(lines: readonly string[], query: string, options: SearchOptions): SearchResult {
  if (query === "") {
    return { ok: true, matches: [] };
  }
  const limit = options.limit ?? DEFAULT_MATCH_LIMIT;
  const flags = options.caseSensitive === true ? "g" : "gi";
  let pattern: RegExp;
  try {
    const source = options.regex ? query : escapeRegex(query);
    // The look-arounds wrap the whole pattern, so an alternation is a word too.
    pattern = new RegExp(options.wholeWord === true ? `(?<!\\w)(?:${source})(?!\\w)` : source, flags);
  } catch (error) {
    return { ok: false, reason: error instanceof Error ? error.message : String(error) };
  }

  const matches: Match[] = [];
  for (let line = 0; line < lines.length; line += 1) {
    const text = lines[line] ?? "";
    pattern.lastIndex = 0;
    for (let hit = pattern.exec(text); hit !== null; hit = pattern.exec(text)) {
      if (hit[0] === "") {
        // An empty match would repeat at the same spot forever.
        pattern.lastIndex += 1;
        continue;
      }
      matches.push({ line, start: hit.index, end: hit.index + hit[0].length });
      if (matches.length >= limit) {
        return { ok: true, matches };
      }
    }
  }
  return { ok: true, matches };
}

/** The next match to show, wrapping around. -1 when there is nothing to show. */
export function nextIndex(current: number, count: number, step: 1 | -1): number {
  if (count === 0) {
    return -1;
  }
  return (current + step + count) % count;
}
