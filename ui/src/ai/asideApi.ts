// The commands of `/aside` (T186, DESIGN.md 4.9.17 (f)): one read-only side question
// about the open conversation. It has an event stream of its own that lives for one question.
import { Channel, invoke } from "@tauri-apps/api/core";

import type { AiEvent, ConvKey, Snapshot, WebAnswer } from "./api";

/** Why a side question did not start (`AsideError` in `aside_chat.rs`). */
export type AsideFailure = "busy" | "no_conversation" | "refused";

export class AsideRefused extends Error {
  constructor(readonly failure: AsideFailure) {
    super(failure);
  }
}

export interface AsideApi {
  /** Ask `question` about the conversation of `key`. Events go to `onEvent`. */
  ask: (
    key: ConvKey,
    question: string,
    confirmLarge: boolean,
    onEvent: (event: AiEvent) => void,
  ) => Promise<Snapshot>;
  stop: () => Promise<void>;
  answerWeb: (callId: string, answer: WebAnswer) => Promise<void>;
  /** The question is discarded: stopped, and nothing of it is kept. */
  close: () => Promise<void>;
}

function failureOf(reason: unknown): AsideFailure {
  const kind = (reason as { kind?: unknown } | null)?.kind;
  return kind === "busy" || kind === "no_conversation" ? kind : "refused";
}

export const liveAsideApi: AsideApi = {
  ask: async (key, question, confirmLarge, onEvent) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    try {
      return await invoke<Snapshot>("aside_ask", {
        ...(key === null ? {} : { key }),
        question,
        confirmLarge,
        onEvent: channel,
      });
    } catch (reason) {
      throw new AsideRefused(failureOf(reason));
    }
  },
  stop: () => invoke<void>("aside_stop"),
  answerWeb: (callId, answer) => invoke<void>("aside_answer_web", { callId, answer }),
  close: () => invoke<void>("aside_close"),
};
