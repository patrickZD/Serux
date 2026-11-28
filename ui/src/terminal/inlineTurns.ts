import type { Item, ItemId } from "../ai/api";
import type { ToolItem } from "../ai/steps";

/** One line, or one question card, of the inline chat (T149). Text only (RL-15). */
export type InlineTurn =
  | { kind: "question"; id: ItemId; text: string }
  | { kind: "reply"; id: ItemId; text: string; /** Still being written. */ growing: boolean }
  /** The model thinking, folded like the side panel's block. Text only (RL-15). */
  | { kind: "thinking"; id: ItemId; summary: string; growing: boolean }
  /** A tool call as one quiet line, labelled as the side panel labels its steps. */
  | { kind: "step"; id: ItemId; item: ToolItem }
  /** A web call that waits for the person's answer. */
  | { kind: "ask"; id: ItemId; item: ToolItem };

/**
 * What the inline box shows of the conversation, as the side panel does: the questions,
 * the model thinking, the replies as they are written and a line per tool call. The
 * notices of the side panel are left out; they are all still in the conversation.
 * `growing` is the item being written now, if any.
 */
export function inlineTurns(items: readonly Item[], growing: ItemId | null): InlineTurn[] {
  const out: InlineTurn[] = [];
  for (const item of items) {
    if (item.kind === "user") {
      out.push({ kind: "question", id: item.itemId, text: item.text });
    } else if (item.kind === "reasoning") {
      out.push({ kind: "thinking", id: item.itemId, summary: item.summary, growing: growing === item.itemId });
    } else if (item.kind === "assistant" && (item.text !== "" || growing === item.itemId)) {
      out.push({ kind: "reply", id: item.itemId, text: item.text, growing: growing === item.itemId });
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
