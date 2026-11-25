/** Longer text is shown as its start and its end. Whoever shows it gives the size of the whole. */
const SHOW_CHARS = 8000;
const EDGE_CHARS = SHOW_CHARS / 2;

/** The start and the end of a long text, and whether anything was left out. */
export function headAndTail(text: string): { shown: string; cut: boolean } {
  if (text.length <= SHOW_CHARS) {
    return { shown: text, cut: false };
  }
  return { shown: `${text.slice(0, EDGE_CHARS)}\n…\n${text.slice(-EDGE_CHARS)}`, cut: true };
}
