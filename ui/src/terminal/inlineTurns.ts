import type { Item, ItemId } from "../ai/api";
import type { ToolItem } from "../ai/steps";

/** One line, or one question card, of the inline chat (T149). Text only (RL-15). */
export type InlineTurn =
  | { kind: "question"; id: ItemId; text: string }
  | { kind: "reply"; id: ItemId; text: string }
  /** A tool call as one quiet line, labelled as the side panel labels its steps. */
  | { kind: "step"; id: ItemId; item: ToolItem }
  /** A web call that waits for the person's answer. */
  | { kind: "ask"; id: ItemId; item: ToolItem };

/**
 * What the inline box shows of the conversation: the questions, the replies and a
 * line per tool call. The box has a few lines, so the thinking and the notices the
 * side panel shows are left out; they are all still in the conversation.
 */
export function inlineTurns(items: readonly Item[]): InlineTurn[] {
  const out: InlineTurn[] = [];
  for (const item of items) {
    if (item.kind === "user") {
      out.push({ kind: "question", id: item.itemId, text: item.text });
    } else if (item.kind === "assistant" && item.text !== "") {
      out.push({ kind: "reply", id: item.itemId, text: item.text });
    } else if (item.kind === "tool_call") {
      out.push(
        item.state === "asking" && item.ask !== undefined
          ? { kind: "ask", id: item.itemId, item }
          : { kind: "step", id: item.itemId, item },
      );
    }
  }
  return out;
}
