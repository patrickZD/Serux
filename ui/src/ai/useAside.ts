import { useCallback, useEffect, useRef, useState } from "react";

import type { AiEvent, ConvKey, WebAnswer } from "./api";
import { applyEvent, emptyChat, fromSnapshot, type ChatState } from "./chatState";
import { AsideRefused, liveAsideApi, type AsideApi, type AsideFailure } from "./asideApi";

/** What the temporary area shows of the side question; `null` chat until the first snapshot. */
export interface AsideView {
  /** The question as typed. */
  question: string;
  chat: ChatState | null;
  /** Why it did not start, in a word; `null` when it did. */
  failure: AsideFailure | null;
}

export interface Aside {
  /** The side question on screen, or `null` when there is none. */
  view: AsideView | null;
  ask: (question: string) => Promise<void>;
  stop: () => void;
  answerWeb: (callId: string, answer: WebAnswer) => void;
  /** Discard it: the answer is not kept anywhere (DESIGN.md 4.9.17 (f)). */
  close: () => void;
}

/**
 * One side question of the conversation `key`, for the box under the chat. It is discarded
 * when the key changes, when the box closes and when the window goes away, so no answer
 * outlives its conversation.
 */
export function useAside(key: ConvKey, api: AsideApi = liveAsideApi): Aside {
  const [view, setView] = useState<AsideView | null>(null);
  // A question that was discarded must not draw events that arrive late.
  const generation = useRef(0);
  const live = useRef(false);

  const close = useCallback(() => {
    generation.current += 1;
    if (live.current) {
      live.current = false;
      void api.close().catch(() => undefined);
    }
    setView(null);
  }, [api]);

  useEffect(() => close, [key, close]);

  const ask = useCallback(
    async (question: string) => {
      generation.current += 1;
      const mine = generation.current;
      live.current = true;
      setView({ question, chat: emptyChat(), failure: null });
      // Events can arrive before the snapshot: they wait, then follow it in order.
      const waiting: AiEvent[] = [];
      let ready = false;
      const show = (chat: ChatState) =>
        setView((now) => (mine === generation.current && now !== null ? { ...now, chat } : now));
      let chat: ChatState = emptyChat();
      const take = (event: AiEvent) => {
        if (!ready) {
          waiting.push(event);
          return;
        }
        const next = applyEvent(chat, event);
        if (next !== "resync") {
          chat = next;
          show(chat);
        }
      };
      try {
        const snapshot = await api.ask(key, question, false, take);
        chat = waiting.reduce<ChatState>((s, e) => {
          const next = applyEvent(s, e);
          return next === "resync" ? s : next;
        }, fromSnapshot(snapshot));
        ready = true;
        show(chat);
      } catch (reason) {
        live.current = false;
        if (mine === generation.current) {
          const failure = reason instanceof AsideRefused ? reason.failure : "refused";
          setView({ question, chat: null, failure });
        }
      }
    },
    [api, key],
  );

  const stop = useCallback(() => void api.stop().catch(() => undefined), [api]);
  const answerWeb = useCallback(
    (callId: string, answer: WebAnswer) => void api.answerWeb(callId, answer).catch(() => undefined),
    [api],
  );
  return { view, ask, stop, answerWeb, close };
}
