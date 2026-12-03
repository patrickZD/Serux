// The "current task" row above the box (DESIGN.md 3.6.4, AC-207). Pure: everything is read
// from the items of the turn that is running, nothing comes from the backend.
import { actionDetail, isAction } from "./actionStatus";
import type { Item } from "./api";
import { loadedRowOfNotice, loadedRowOfResult } from "./skills";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

export interface CurrentAction {
  callId: string;
  /** What was sent, as text (RL-15). A login has none: its credential reference is never shown. */
  command: string;
  /** `R0`, `R1`, `R2` or `U` once a card or a decision line has said it; `null` before that. */
  risk: string | null;
}

export interface CurrentTask {
  /** The Skill loaded in this turn, if any. */
  skill: string | null;
  /** The action in flight; `null` between two actions. */
  action: CurrentAction | null;
}

/** Risk of each call, as far as an approval card has said it. */
export type RiskByCall = Readonly<Record<string, string>>;

const IN_FLIGHT: ReadonlySet<ToolItem["state"]> = new Set(["generating", "running", "asking"]);

/** The items after the last message of the person: the turn that is running. */
function thisTurn(items: readonly Item[]): readonly Item[] {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (items[i]?.kind === "user") {
      return items.slice(i + 1);
    }
  }
  return items;
}

/** The Skill a notice or a `load_skill` result names; `null` for any other item. */
export function skillOf(item: Item): string | null {
  if (item.kind === "notice" && item.notice === "skill_loaded") {
    return loadedRowOfNotice(item.text)?.name ?? null;
  }
  if (item.kind === "tool_call" && item.name === "load_skill") {
    return loadedRowOfResult(item.result)?.name ?? null;
  }
  return null;
}

function riskOf(item: ToolItem, known: RiskByCall): string | null {
  return known[item.callId] ?? actionDetail(item).risk;
}

export function currentTaskOf(items: readonly Item[], known: RiskByCall): CurrentTask {
  const turn = thisTurn(items);
  let skill: string | null = null;
  let action: CurrentAction | null = null;
  for (const item of turn) {
    skill = skillOf(item) ?? skill;
    if (item.kind === "tool_call" && isAction(item.name) && IN_FLIGHT.has(item.state)) {
      action = { callId: item.callId, command: actionDetail(item).command, risk: riskOf(item, known) };
    }
  }
  return { skill, action };
}

/**
 * Adds the level of every open card to the table. A card closes when it is answered, but the
 * action goes on running, so the level has to outlive the card. Returns the same object when
 * nothing is new, so a render with no change does not start another one.
 */
export function rememberRisks(
  known: RiskByCall,
  cards: readonly { callId: string; risk: string }[],
): RiskByCall {
  const fresh = cards.filter((c) => known[c.callId] !== c.risk);
  if (fresh.length === 0) {
    return known;
  }
  return { ...known, ...Object.fromEntries(fresh.map((c) => [c.callId, c.risk])) };
}
