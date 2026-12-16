// The words of an action row (DESIGN.md 3.5, 3.6.1, T140). Pure: the words come
// from the language files (RL-19); the state comes from `actionState`.
import type { TFunction } from "i18next";

import { actionDetail, stateTone, type ActionState, type StateTone } from "./actionStatus";
import type { Item } from "./api";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/** The longest command the label shows; the full text is in the opened row. */
const LABEL_CHARS = 120;

/** The states after which the action is over: a screen reader is told once. */
const FINAL: ReadonlySet<ActionState> = new Set([
  "denied",
  "rejected",
  "succeeded",
  "failed",
  "completed",
  "timed_out",
  "cancelled",
  "unknown",
]);

export function isFinal(state: ActionState): boolean {
  return FINAL.has(state);
}

/** What the row says it is: the command, the keys, or "Log in". Never a credential reference. */
export function actionLabel(t: TFunction, item: ToolItem): string {
  if (item.name === "login") {
    return t("ai.action.login");
  }
  const text = actionDetail(item).command.trim();
  if (text === "") {
    return t("ai.action.bare");
  }
  const shown = text.length > LABEL_CHARS ? `${text.slice(0, LABEL_CHARS)}…` : text;
  return item.name === "send_keys" ? t("ai.action.keys", { keys: shown }) : shown;
}

export interface ActionMeta {
  text: string;
  tone: StateTone;
}

/**
 * The state on the right of the row. A console without exit codes says so (DESIGN.md 3.5).
 * `succeeded` has no words: figure 15 draws a finished step with only its green tick.
 */
export function actionMeta(t: TFunction, state: ActionState, item?: ToolItem): ActionMeta | null {
  if (state === "succeeded") {
    return null;
  }
  const detail = item === undefined ? null : actionDetail(item);
  // A key press has no end signal to wait for: "unknown" there only says nothing came back,
  // which is the normal case, so the row says the keys went out (2026-12-04).
  if (state === "unknown" && detail !== null && !detail.expectsExit && detail.reason === null) {
    return { text: t("ai.action.sent"), tone: "muted" };
  }
  // The device rebooted: the console entered BootLog or Unknown. Show a specific
  // label instead of the generic "unknown" (RL-09: status stays unknown, but the
  // row tells the user what was observed).
  if (state === "unknown" && detail?.reason === "reboot_detected") {
    return { text: t("ai.action.rebootDetected"), tone: "caution" };
  }
  const word = t(`ai.action.state.${state}`);
  if (state === "completed") {
    return { text: `${word} · ${t("ai.action.noExit")}`, tone: stateTone(state) };
  }
  // DESIGN.md 3.5: a non-zero code is a result, not a fault of Serux. The command ran to its
  // end, so the row says so and names the code, in the caution color. Red stays for a `failed`
  // without a code (authentication), which Serux could not carry out.
  if (state === "failed" && detail?.exitCode != null) {
    return { text: `${t("ai.action.ran")} · ${t("ai.action.exitCode", { code: detail.exitCode })}`, tone: "caution" };
  }
  return { text: word, tone: stateTone(state) };
}

/** The one sentence a screen reader hears when the action ends: the same words the row shows. */
export function actionAnnouncement(t: TFunction, item: ToolItem, state: ActionState): string {
  const shown = actionMeta(t, state, item)?.text ?? t(`ai.action.state.${state}`);
  return t("ai.action.said", { what: actionLabel(t, item), state: shown });
}
