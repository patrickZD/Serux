import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from "react";

import {
  asOpError,
  type AiApi,
  type ConvKey,
  type EndpointBrief,
  type OpErrorCode,
  type Reference,
  type SendPreview,
  type StopItem,
  type WebAnswer,
} from "./api";
import type { ApprovalAnswer, ApprovalCardData } from "./approval";
import { emptyChat, isRunning, type ChatState } from "./chatState";
import { createConversationStore, type ConversationStore } from "./conversationStore";
import type { Choice } from "./feedback";
import type { QuestionReply } from "./question";
import type { ReferenceCard } from "./references";

/** What `useConversation` gives the panel. */
export interface Conversation {
  /** The key of the conversation drawn: the selected tab's connection id, or `null` (ADR-0062). */
  convKey: ConvKey;
  /** `null` until the first snapshot arrives. */
  chat: ChatState | null;
  /** The device has an open connection. Only what touches a device needs one (DESIGN.md 3.6). */
  hasConnection: boolean;
  /** Reference cards and "send to chat" read a terminal, so they need a connection. */
  canRefer: boolean;
  running: boolean;
  /** The endpoint of the conversation, else the one a first message would use. */
  endpoint: EndpointBrief | null;
  /** No endpoint is configured: the panel shows the empty state. */
  noEndpoint: boolean;
  /** Why the last operation was refused; cleared by the next one. */
  opError: OpErrorCode | null;
  /** `confirmLarge` is the person's second yes to a big message (T61). */
  /** `skill` is the Skill chosen with `/<name>`; a message with one may have no words. */
  send: (
    text: string,
    refs?: Reference[],
    confirmLarge?: boolean,
    confirmedImages?: string[],
    skill?: string,
  ) => Promise<boolean>;
  /** The person takes a queued message back; its text returns to the box. */
  unqueue: (id: number) => Promise<void>;
  /** What `send` would carry, redacted; rejects with `PreviewFailure`. Sends nothing. */
  preview: (text: string, refs?: Reference[]) => Promise<SendPreview>;
  /** With `interrupt` the running command also gets Ctrl-C. */
  stop: (interrupt?: boolean) => Promise<void>;
  /** What the turn did, from the last Stop; `null` until a Stop, and again after the next message. */
  stopList: StopItem[] | null;
  retry: () => Promise<void>;
  continueSteps: () => Promise<void>;
  newChat: () => Promise<void>;
  /** The answer to the question on a web call's card. */
  answerWeb: (callId: string, answer: WebAnswer) => Promise<void>;
  /** The password for a PDF card; `null` cancels. */
  answerPdfPassword: (callId: string, password: string | null) => Promise<void>;
  /** The reply to a `request_user_action` card. */
  answerUserAction: (callId: string, done: boolean, text: string) => Promise<void>;
  /** The reply to an `ask_user` card. `false` when the backend did not take it. */
  answerQuestion: (callId: string, reply: QuestionReply) => Promise<boolean>;
  /** `true` when the backend took the switch. */
  switchEndpoint: (endpointId: string) => Promise<boolean>;
  /** The text in the box. Each key has its own, so a switch of tabs and back keeps it. */
  draft: string;
  setDraft: (text: string) => void;
  /** The cards waiting for the next message, each key its own. */
  references: readonly ReferenceCard[];
  setReferences: (cards: ReferenceCard[]) => void;
  /** The approval cards of this conversation's tab that wait for the person (ADR-0062 B7). */
  approvals: readonly ApprovalCardData[];
  /** The answer to one of them; it goes with this conversation's key. */
  answerApproval: (actionId: string, answer: ApprovalAnswer) => void;
  /** How the person rated the answers of this conversation, by item id (T160). */
  ratings: Readonly<Record<number, Choice>>;
  /** Rate one answer; `false` when the backend did not store it. */
  rate: (itemId: number, choice: Choice) => Promise<boolean>;
}

/** Which of the window's conversations to draw: its store and the key of the selected tab. */
export interface ConversationBinding {
  store: ConversationStore;
  key: ConvKey;
}

/** The default endpoint, read again whenever `version` changes. */
function useDefaultEndpoint(api: AiApi, version: number) {
  const [state, setState] = useState<{ loaded: boolean; endpoint: EndpointBrief | null }>({
    loaded: false,
    endpoint: null,
  });
  useEffect(() => {
    let alive = true;
    api
      .defaultEndpoint()
      .then((endpoint) => alive && setState({ loaded: true, endpoint }))
      // Without the list the panel assumes there is one and lets the backend answer.
      .catch(() => alive && setState({ loaded: true, endpoint: null }));
    return () => {
      alive = false;
    };
  }, [api, version]);
  return state;
}

/**
 * The store and key to draw. Without a binding the hook keeps a store of its own with the one
 * key `null`, as the inline chat does, and releases it when it goes. A bound store belongs to
 * the window: the hook shows a key (attaching it the first time) and never releases it.
 */
function useBoundView(api: AiApi, binding: ConversationBinding | undefined) {
  const own = useMemo(() => createConversationStore(api), [api]);
  useEffect(() => () => own.dispose(), [own]);
  const store = binding?.store ?? own;
  const key = binding === undefined ? null : binding.key;
  useEffect(() => store.ensure(key), [store, key]);
  // A reloaded window knows one chat per tab; the backend may hold more (see `syncChats`).
  useEffect(() => {
    void store.syncChats(key);
  }, [store, key]);
  const view = useSyncExternalStore(store.subscribe, () => store.get(key));
  // The tab row is drawn from the group, not from the shown view: closing a tab that is not
  // current leaves the shown view as it was, so the group is part of what makes the panel redraw.
  useSyncExternalStore(store.subscribe, () => `${store.chatHandles(key).join(",")}|${store.currentChat(key)}`);
  return { store, key, view };
}

/** Runs one operation of `key`; its refusal is kept with that key, not with the one shown later. */
type Run = (key: ConvKey, act: () => Promise<void>) => Promise<boolean>;

type Operations =
  | "preview"
  | "send"
  | "unqueue"
  | "stop"
  | "retry"
  | "continueSteps"
  | "newChat"
  | "answerWeb"
  | "answerPdfPassword"
  | "answerUserAction"
  | "answerQuestion"
  | "switchEndpoint"
  | "setDraft"
  | "setReferences"
  | "answerApproval"
  | "rate";

/**
 * Queues a message typed while a turn runs. `"ended"` means the turn ended before the backend
 * took it: the caller sends the message as usual. Any other refusal is the person's to see.
 */
async function queue(
  store: ConversationStore,
  key: ConvKey,
  run: Run,
  enqueue: () => Promise<void>,
): Promise<boolean | "ended"> {
  let ended = false;
  const taken = await run(key, async () => {
    try {
      await enqueue();
    } catch (reason) {
      if (asOpError(reason).code === "not_running") {
        ended = true;
        return;
      }
      throw reason;
    }
  });
  store.patch(key, {});
  return ended ? "ended" : taken;
}

/** What the panel can do with the conversation of `key`, through the store's commands. */
function operations(store: ConversationStore, key: ConvKey, device: string | null, run: Run): Pick<Conversation, Operations> {
  const api = store.api;
  const clearStop = () => store.patch(key, { stopList: null });
  return {
    preview: (text, refs = []) => api.preview(key, device, text, refs),
    // Each message goes with the device of the selected tab at send time (DESIGN.md 3.6).
    send: async (text, refs = [], confirmLarge = false, confirmedImages = [], skill) => {
      if (text.trim() === "" && skill === undefined) {
        return false;
      }
      const running = isRunning(store.get(key).chat ?? emptyChat());
      // Plain text typed while a turn runs waits in the queue (DESIGN.md 4.9.17 (d)). A Skill
      // message and a turn that ended meanwhile go the ordinary way.
      if (running && skill === undefined) {
        const queued = await queue(store, key, run, async () => {
          const id = await api.enqueue(key, text, refs, confirmLarge, confirmedImages);
          // The window clears the cards once the send is taken; they wait here in case the
          // message comes back unsent.
          store.keepCards(key, id, store.get(key).references);
        });
        if (queued !== "ended") {
          return queued;
        }
      }
      clearStop();
      return run(key, () =>
        // The Skill is the last argument and only given when there is one.
        skill === undefined
          ? api.send(key, device, text, refs, confirmLarge, confirmedImages)
          : api.send(key, device, text, refs, confirmLarge, confirmedImages, skill),
      );
    },
    unqueue: async (id) => void (await run(key, () => api.unqueue(key, id))),
    stop: async (interrupt = false) => {
      await run(key, async () => {
        const list = await api.stop(key, interrupt);
        store.patch(key, { stopList: list.length > 0 ? list : null });
      });
    },
    retry: async () => {
      clearStop();
      await run(key, () => api.retry(key));
    },
    continueSteps: async () => void (await run(key, () => api.continueSteps(key))),
    newChat: async () => {
      clearStop();
      await run(key, () => api.newChat(key));
    },
    answerWeb: async (callId, answer) => void (await run(key, () => api.answerWeb(key, callId, answer))),
    answerPdfPassword: async (callId, password) =>
      void (await run(key, () => api.answerPdfPassword(key, callId, password))),
    answerUserAction: async (callId, done, text) =>
      void (await run(key, () => api.answerUserAction(key, callId, done, text))),
    answerQuestion: (callId, reply) => run(key, () => api.answerQuestion(key, callId, reply)),
    switchEndpoint: (id) => run(key, () => api.switchEndpoint(key, id)),
    setDraft: (draft) => store.patch(key, { draft }),
    setReferences: (references) => store.patch(key, { references }),
    answerApproval: (actionId, answer) => store.answerApproval(key, actionId, answer),
    rate: (itemId, choice) => store.rate(key, itemId, choice),
  };
}

/**
 * A conversation of the window (DESIGN.md 3.6, 4.9.9, 4.9.13), held as chat items fed by its
 * event stream. With a binding it is the selected tab's conversation in the window's store
 * (ADR-0062); without one, a single conversation of its own. It does not depend on the
 * connection: only `hasConnection` changes what the panel offers. Terminal bytes never come here.
 */
export function useConversation(
  api: AiApi,
  /** The device of the selected tab, sent with a message; `null` when there is no tab. */
  device: string | null,
  connectionOpen: boolean,
  endpointsVersion: number,
  binding?: ConversationBinding,
): Conversation {
  const { store, key, view } = useBoundView(api, binding);
  const [refusedNoEndpoint, setRefusedNoEndpoint] = useState(false);
  const fallback = useDefaultEndpoint(api, endpointsVersion);

  useEffect(() => setRefusedNoEndpoint(false), [endpointsVersion]);

  const run = useCallback<Run>(
    async (at, act) => {
      store.patch(at, { opError: null });
      try {
        await act();
        return true;
      } catch (reason) {
        const code = asOpError(reason).code;
        store.patch(at, { opError: code });
        // No endpoint is the window's state, not one conversation's.
        setRefusedNoEndpoint(code === "no_endpoint");
        return false;
      }
    },
    [store],
  );

  const chat = view.chat;
  return {
    convKey: key,
    chat,
    hasConnection: connectionOpen,
    canRefer: connectionOpen,
    running: chat !== null && isRunning(chat),
    endpoint: chat?.endpoint ?? fallback.endpoint,
    noEndpoint: refusedNoEndpoint || (fallback.loaded && fallback.endpoint === null),
    opError: view.opError,
    stopList: view.stopList,
    draft: view.draft,
    references: view.references,
    approvals: view.approvals,
    ratings: view.ratings,
    ...operations(store, key, device, run),
  };
}
