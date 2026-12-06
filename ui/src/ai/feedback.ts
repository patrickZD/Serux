import type { Item } from "./api";

// What a person can say about an answer (DESIGN.md 3.6.5, F-AI-19). The rules of the choices are
// here, away from the component, so they are tested without a window.

/** Whether the answer solved the problem. */
export type ResultState =
  | "resolved_full"
  | "resolved_partial"
  | "not_resolved"
  | "off_topic"
  | "none";

/** Reason an answer did not fully work (shown for partial / not_resolved only). */
export type ReasonTag =
  | "inaccurate"
  | "incomplete"
  | "too_vague"
  | "not_actionable"
  | "unclear_logic"
  | "hard_to_read"
  | "tone_or_safety"
  | "other";

/** The eight reasons, in the order the bar shows them. */
export const TAGS: readonly ReasonTag[] = [
  "inaccurate",
  "incomplete",
  "too_vague",
  "not_actionable",
  "unclear_logic",
  "hard_to_read",
  "tone_or_safety",
  "other",
];

/** The results that come with reasons. */
const WITH_REASONS: ReadonlySet<string> = new Set(["resolved_partial", "not_resolved"]);

/** `<FEEDBACK_NOTE_MAX>`: the longest note, in characters. */
export const NOTE_MAX = 200;

/** What the person chose for one answer. `none` is no result. */
export interface Choice {
  state: ResultState;
  tags: string[];
  keyStep: boolean;
  note: string;
}

/** The rating of one answer as the backend keeps it. */
export interface Rating extends Choice {
  itemId: number;
}

export const NO_CHOICE: Choice = { state: "none", tags: [], keyStep: false, note: "" };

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

/** A click on a result button: it selects, moves to another, or (clicked again) takes it back.
 *  Taking the result back clears tags and note but leaves keyStep alone. */
export function toggleResult(current: Choice, clicked: Exclude<ResultState, "none">): Choice {
  if (current.state === clicked) {
    return { ...NO_CHOICE, keyStep: current.keyStep };
  }
  // Moving away from a reason-eligible state clears the tags.
  const keepTags = WITH_REASONS.has(clicked);
  return { ...current, state: clicked, tags: keepTags ? current.tags : [] };
}

/** Toggle the key-step flag independently. */
export function toggleKeyStep(current: Choice): Choice {
  return { ...current, keyStep: !current.keyStep };
}

/** A click on a reason tag. The tags keep the order of `TAGS`. */
export function toggleTag(current: Choice, tag: ReasonTag): Choice {
  const has = current.tags.includes(tag);
  const next = TAGS.filter((t) => (t === tag ? !has : current.tags.includes(t)));
  return { ...current, tags: next };
}

/** Whether reason tags should be shown for the given result. */
export function showsReasons(state: ResultState): boolean {
  return WITH_REASONS.has(state);
}

/** One line of at most `NOTE_MAX` characters. */
export function clampNote(raw: string): string {
  return Array.from(raw.replace(/[\r\n\t]+/g, " "))
    .slice(0, NOTE_MAX)
    .join("");
}

// Keep old name as a type alias so scattered imports don't all break at once.
// TODO: remove after all callers are updated.
/** @deprecated Use ResultState. */
export type RatingState = ResultState;
/** @deprecated Use ReasonTag. */
export type RatingTag = ReasonTag;
