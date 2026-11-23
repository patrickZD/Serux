/**
 * What the card says about a finished call. The backend's one-line summary is
 * "<count> <unit>" with an optional "已截断" tail (DESIGN.md 4.9.3). It is read
 * here into numbers so the card's words come from the language files (RL-19);
 * a summary in any other shape (an error text) shows no count.
 */
export interface ToolCount {
  unit: "lines" | "hits" | "connections";
  count: number;
  cut: boolean;
}

const UNITS: Record<string, ToolCount["unit"]> = {
  行: "lines",
  条命中: "hits",
  个连接: "connections",
};

export function parseToolSummary(summary: string): ToolCount | null {
  const m = /^(\d+) (行|条命中|个连接)/.exec(summary);
  if (m === null) {
    return null;
  }
  const unit = UNITS[m[2] ?? ""];
  if (unit === undefined) {
    return null;
  }
  return { unit, count: Number(m[1]), cut: summary.includes("已截断") };
}

/** The `connection` the model asked for, when its arguments are readable JSON. */
export function toolConnection(input: string): string | null {
  try {
    const parsed: unknown = JSON.parse(input);
    if (typeof parsed === "object" && parsed !== null && "connection" in parsed) {
      const value = (parsed as { connection: unknown }).connection;
      return typeof value === "string" && value !== "" ? value : null;
    }
  } catch {
    // Still streaming in, or not JSON: no connection to show.
  }
  return null;
}
