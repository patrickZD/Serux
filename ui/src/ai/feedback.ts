import type { Item } from "./api";

// What a person can say about an answer (DESIGN.md 3.6.5, F-AI-19). The rules of the choices are
// here, away from the component, so they are tested without a window.

export type RatingState = "helpful" | "not_helpful" | "key_step" | "none";

export type RatingTag =
  | "root_cause_right"
  | "steps_right"
  | "skill_reusable"
  | "model_wrong"
  | "skill_not_applicable";

/** The five tags, in the order the bar shows them. */
export const TAGS: readonly RatingTag[] = [
  "root_cause_right",
  "steps_right",
  "skill_reusable",
  "model_wrong",
  "skill_not_applicable",
];

/** `<FEEDBACK_NOTE_MAX>`: the longest note, in characters. */
export const NOTE_MAX = 200;

/** What the person chose for one answer. `none` is no rating. */
export interface Choice {
  state: RatingState;
  tags: string[];
  note: string;
}

/** The rating of one answer as the backend keeps it. */
export interface Rating extends Choice {
  itemId: number;
}

export const NO_CHOICE: Choice = { state: "none", tags: [], note: "" };

/**
 * The items that are final answers: the last text of a turn, with no tool call after it before
 * the next user message. A text still growing or cut off is not one. While a turn runs the last
 * text may still be followed by a call, so it counts only once the turn is idle or a later user
 * message shows it was the end.
 */
export function finalAnswerIds(items: readonly Item[], idle: boolean, growing: number | null): Set<number> {
  const found = new Set<number>();
  items.forEach((item, at) => {
    if (item.kind !== "assistant" || item.interrupted || item.itemId === growing) {
      return;
    }
    const rest = items.slice(at + 1);
    const next = rest.findIndex((i) => i.kind === "user");
    const after = next === -1 ? rest : rest.slice(0, next);
    const ended = idle || next !== -1;
    if (ended && !after.some((i) => i.kind === "tool_call")) {
      found.add(item.itemId);
    }
  });
  return found;
}

/** A click on a state button: it selects, moves to another, or (clicked again) takes the rating back. */
export function toggleState(current: Choice, clicked: Exclude<RatingState, "none">): Choice {
  if (current.state === clicked) {
    return NO_CHOICE;
  }
  return { ...current, state: clicked };
}

/** A click on a tag. The tags keep the order of `TAGS`. */
export function toggleTag(current: Choice, tag: RatingTag): Choice {
  const has = current.tags.includes(tag);
  const next = TAGS.filter((t) => (t === tag ? !has : current.tags.includes(t)));
  return { ...current, tags: next };
}

/** One line of at most `NOTE_MAX` characters. */
export function clampNote(raw: string): string {
  return Array.from(raw.replace(/[\r\n\t]+/g, " "))
    .slice(0, NOTE_MAX)
    .join("");
}
