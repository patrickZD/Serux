import { useState } from "react";

import { asPreviewFailure, type PreviewFailure } from "./api";
import { CONTEXT_CONFIRM_BYTES, estimateBytes } from "./mention";
import { toRefs, type ReferenceCard } from "./references";
import type { Conversation } from "./useConversation";

interface Pending {
  bytes: number;
  text: string;
  cards: readonly ReferenceCard[];
  /** The image tokens the person confirmed for this message. */
  images: string[];
  /** The Skill the person chose with `/<name>`, if any. */
  skill?: string;
}

/**
 * Sending with the size check of F-CTX-04. A message that is small by a quick
 * count goes at once. A big one is sized by the backend (after redaction, as it
 * would be sent); only if that is still over `CONTEXT_CONFIRM_BYTES` does the
 * person get the question, and nothing is sent until they answer. When the size
 * cannot be had because redaction failed, nothing is sent either (RL-08).
 */
export function useGuardedSend(conv: Conversation) {
  const [pending, setPending] = useState<Pending | null>(null);
  const [problem, setProblem] = useState<PreviewFailure["kind"] | null>(null);

  /** `true` when the backend took the message. */
  const request = async (
    text: string,
    cards: readonly ReferenceCard[],
    images: string[] = [],
    skill?: string,
  ): Promise<boolean> => {
    setProblem(null);
    const refs = toRefs(cards);
    if (estimateBytes(text, cards) <= CONTEXT_CONFIRM_BYTES) {
      return conv.send(text, refs, false, images, skill);
    }
    try {
      const { bytes } = await conv.preview(text, refs);
      if (bytes <= CONTEXT_CONFIRM_BYTES) {
        return await conv.send(text, refs, false, images, skill);
      }
      setPending({ bytes, text, cards, images, skill });
    } catch (reason) {
      setProblem(asPreviewFailure(reason).kind);
    }
    return false;
  };

  /** The person said yes. `true` when the backend took the message. */
  const confirm = async (): Promise<boolean> => {
    const ask = pending;
    setPending(null);
    return ask === null ? false : conv.send(ask.text, toRefs(ask.cards), true, ask.images, ask.skill);
  };

  const cancel = () => setPending(null);
  return { pending, problem, request, confirm, cancel, clearProblem: () => setProblem(null) };
}
