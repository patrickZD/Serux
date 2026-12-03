import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

import { inlineToPanel, liveInlineApi, type AiApi, type EndpointOption, type MoveFailure } from "../ai/api";
import { toRefs, type ReferenceCard } from "../ai/references";
import { useConversation, type Conversation } from "../ai/useConversation";
import type { InlineSession } from "./InlineChat";
import { inlineTurns } from "./inlineTurns";

export interface InlineChatHost {
  /** The tab whose box is open, or `null`. A box in another tab closes when this is not its own. */
  owner: string | null;
  /** A box opened in tab `connectionId`: a new conversation starts for it. */
  open: (connectionId: string) => void;
  /** The box of `connectionId` closed. What it said stays in the history. */
  close: (connectionId: string) => void;
  /** What the box shows and does, for the selection `card` it was opened on. */
  session: (card: ReferenceCard) => InlineSession;
}

/** What the turn is doing, in words, while it runs; the box shows it under the turns. */
function statusOf(t: TFunction, chat: Conversation["chat"]): string | null {
  return chat === null || chat.phase === "idle" || chat.phase === "closed" ? null : t(`ai.status.${chat.phase}`);
}

/** What went wrong, in words: moving, the last turn, or the last request. */
function errorOf(t: TFunction, conv: Conversation, move: MoveFailure | null): string | null {
  if (move !== null) {
    if (move === "in_use") {
      return t("history.openElsewhere");
    }
    return t(move === "panel_busy" ? "inline.movePanelBusy" : "inline.moveFailed");
  }
  if (conv.opError !== null) {
    return t(`ai.op.${conv.opError}`);
  }
  if (conv.noEndpoint) {
    return t("ai.op.no_endpoint");
  }
  const failed = conv.chat?.error ?? null;
  return failed === null ? null : t(`ai.error.${failed.kind}`);
}

/**
 * The one inline chat of the window (T149, spec Q14, DESIGN.md 4.9.2): a
 * conversation of its own beside the side panel's, through the inline commands.
 * Only one box is open at a time; opening one in another tab closes the first.
 */
export function useInlineChat({
  api = liveInlineApi,
  move = inlineToPanel,
  deviceOf,
  endpointsVersion,
  onMoved,
}: {
  api?: AiApi;
  /** Moves the conversation into the tab it belongs to: the owner of the box. */
  move?: (key: string | null) => Promise<void>;
  /** The device of a tab, sent with each question; `null` for a local terminal. */
  deviceOf: (connectionId: string) => string | null;
  endpointsVersion: number;
  /** After "move to the side panel": show the panel. */
  onMoved: () => void;
}): InlineChatHost {
  const { t } = useTranslation();
  const [owner, setOwner] = useState<string | null>(null);
  const ownerRef = useRef(owner);
  ownerRef.current = owner;
  const [moveError, setMoveError] = useState<MoveFailure | null>(null);
  const [options, setOptions] = useState<EndpointOption[]>([]);
  // The chat is bound to the connection of the box's tab: each question carries it as the key,
  // read when the question is sent. The wrapper keeps its identity, so the store is not rebuilt.
  const bound = useMemo<AiApi>(
    () => ({ ...api, send: (_key, ...rest) => api.send(ownerRef.current, ...rest) }),
    [api],
  );
  const conv = useConversation(bound, owner === null ? null : deviceOf(owner), true, endpointsVersion);

  useEffect(() => {
    let live = true;
    api.endpointOptions().then(
      (list) => live && setOptions(list),
      () => live && setOptions([]),
    );
    return () => {
      live = false;
    };
  }, [api, endpointsVersion]);

  const open = useCallback(
    (connectionId: string) => {
      setOwner(connectionId);
      setMoveError(null);
      void api.newChat(null).catch(() => undefined);
    },
    [api],
  );
  const close = useCallback(
    (connectionId: string) => {
      if (ownerRef.current !== connectionId) {
        return;
      }
      setOwner(null);
      void api.newChat(null).catch(() => undefined);
    },
    [api],
  );

  const session = (card: ReferenceCard): InlineSession => {
    const items = conv.chat?.items ?? [];
    const asked = items.some((i) => i.kind === "user");
    return {
      turns: inlineTurns(items, conv.chat?.growing ?? null),
      status: statusOf(t, conv.chat),
      running: conv.running,
      error: errorOf(t, conv, moveError),
      models: options.map((o) => ({ id: o.id, label: o.model })),
      model: conv.endpoint?.id ?? null,
      canMove: asked && !conv.running,
      // The selection goes with the first question; after that it is in the conversation.
      onAsk: (text) => {
        setMoveError(null);
        void conv.send(text, asked ? [] : toRefs([card]));
      },
      onStop: () => void conv.stop(),
      onModel: (id) => void conv.switchEndpoint(id),
      onMove: async () => {
        try {
          // A local terminal has no device and no conversation of its own: the general one.
          const tab = ownerRef.current;
          await move(tab !== null && deviceOf(tab) !== null ? tab : null);
          setOwner(null);
          onMoved();
        } catch (reason) {
          setMoveError(reason as MoveFailure);
        }
      },
      onAnswerWeb: (callId, answer) => void conv.answerWeb(callId, answer),
    };
  };

  return { owner, open, close, session };
}
