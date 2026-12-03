// How an `ask_user` card ended, read from the result text (DESIGN.md 4.9.16).
// Pure. The backend's result is the record, so a resumed conversation shows the
// same row. The questions and the answers are text only (RL-04, RL-15).

/** Longest typed answer, in characters (DESIGN.md 3.6.3). */
export const ANSWER_TEXT_MAX = 500;

/** One question on the card, as the tool call carries it. */
export interface CardQuestion {
  question: string;
  kind: "single" | "multi" | "text";
  options: string[];
}

/** The answer to one question: options by position, or the line typed. */
export interface CardAnswer {
  choices: number[];
  text: string;
}

/** What the person did. `supersede` is the model-switch path (T166). */
export type QuestionReply =
  | { action: "submit"; answers: CardAnswer[] }
  | { action: "skip" }
  | { action: "supersede" };

export type QuestionEnd = "answered" | "skipped" | "stopped" | "superseded";

/** How the card ended, and how many questions got an answer. */
export interface QuestionOutcome {
  state: QuestionEnd;
  answered: number;
}

const STATUS = "状态：";
const NOT_ANSWERED = "未回答";
const LINE = /^第 \d+ 题：(.*)$/;

const ENDS: readonly QuestionEnd[] = ["answered", "skipped", "stopped", "superseded"];

function isEnd(value: string): value is QuestionEnd {
  return (ENDS as readonly string[]).includes(value);
}

/** The ending read out of the result, or null when the result is not one. */
export function questionOutcome(result: string | undefined): QuestionOutcome | null {
  if (result === undefined || !result.startsWith(STATUS)) {
    return null;
  }
  const head = result.slice(STATUS.length).split("\n")[0]?.trim() ?? "";
  if (!isEnd(head)) {
    return null;
  }
  if (head !== "answered") {
    return { state: head, answered: 0 };
  }
  const answered = result.split("\n").filter((line) => {
    const text = LINE.exec(line)?.[1];
    return text !== undefined && text !== NOT_ANSWERED;
  }).length;
  return { state: "answered", answered };
}
