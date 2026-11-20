// Matching for the command palette (DESIGN.md 3.1.5). Plain character matching,
// not a regular expression: what the person types is never read as a pattern.

export type EntryKind = "command" | "connection" | "recent" | "device";

export interface Entry {
  id: string;
  kind: EntryKind;
  /** The name shown. A match here counts for more than one in the other fields. */
  label: string;
  /** Model, kind of connection and so on, shown beside the name. */
  detail: string;
  /** Customer tags of a device. */
  tags: readonly string[];
}

// Ties keep this order: commands, open connections, recent sessions, devices.
const KIND_ORDER: Record<EntryKind, number> = { command: 0, connection: 1, recent: 2, device: 3 };

const NAME_BONUS = 1000;

/**
 * How well `word` matches `text`, or `null` if its characters do not appear in
 * order. A whole word scores above a prefix above characters merely in order;
 * earlier and more contiguous is better. Case does not matter.
 */
export function matchScore(word: string, text: string): number | null {
  const w = word.toLowerCase();
  const t = text.toLowerCase();
  if (w === "") {
    return 0;
  }
  const at = t.indexOf(w);
  if (at >= 0) {
    // The word is in the text as it is. A start of a word is better than the middle.
    const atWordStart = at === 0 || /[^\p{L}\p{N}]/u.test(t.charAt(at - 1));
    const wholeWord = atWordStart && (at + w.length === t.length || /[^\p{L}\p{N}]/u.test(t.charAt(at + w.length)));
    const kind = wholeWord ? 300 : atWordStart ? 200 : 100;
    return kind + 50 - Math.min(at, 50);
  }
  // Characters in order, not touching. Fewer gaps is better, earlier is better.
  let from = 0;
  let first = -1;
  let gaps = 0;
  let previous = -1;
  for (const ch of w) {
    const found = t.indexOf(ch, from);
    if (found < 0) {
      return null;
    }
    if (first < 0) {
      first = found;
    }
    if (previous >= 0 && found !== previous + 1) {
      gaps += 1;
    }
    previous = found;
    from = found + 1;
  }
  return Math.max(1, 60 - gaps * 8 - Math.min(first, 20));
}

/** The best score of one word on one entry, with a bonus for the name. */
function wordScore(word: string, entry: Entry): number | null {
  let best: number | null = null;
  const take = (score: number | null, bonus: number) => {
    if (score !== null && (best === null || score + bonus > best)) {
      best = score + bonus;
    }
  };
  take(matchScore(word, entry.label), NAME_BONUS);
  take(matchScore(word, entry.detail), 0);
  for (const tag of entry.tags) {
    take(matchScore(word, tag), 0);
  }
  return best;
}

/**
 * The entries that match every word of `query`, best first. An empty query
 * lists the commands and the open connections and no devices, so a long device
 * list does not fill the screen before anything is typed. Does not change `entries`.
 */
export function search(entries: readonly Entry[], query: string): Entry[] {
  const words = query.split(/\s+/).filter((w) => w !== "");
  if (words.length === 0) {
    return entries.filter((e) => e.kind !== "device");
  }
  const scored: Array<{ entry: Entry; score: number; index: number }> = [];
  entries.forEach((entry, index) => {
    let total = 0;
    for (const word of words) {
      const s = wordScore(word, entry);
      if (s === null) {
        return;
      }
      total += s;
    }
    scored.push({ entry, score: total, index });
  });
  scored.sort(
    (a, b) =>
      b.score - a.score || KIND_ORDER[a.entry.kind] - KIND_ORDER[b.entry.kind] || a.index - b.index,
  );
  return scored.map((s) => s.entry);
}
