import { useCallback, useEffect, useRef, useState } from "react";

import {
  asOpError,
  type AiApi,
  type AiEvent,
  type EndpointBrief,
  type OpErrorCode,
  type Reference,
  type SendPreview,
  type StopItem,
  type WebAnswer,
} from "./api";
import { applyEvent, fromSnapshot, isRunning, type ChatState } from "./chatState";

/** What `useConversation` gives the panel. */
export interface Conversation {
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
  send: (text: string, refs?: Reference[], confirmLarge?: boolean) => Promise<boolean>;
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
  /** The reply to a `request_user_action` card. */
  answerUserAction: (callId: string, done: boolean, text: string) => Promise<void>;
  /** `true` when the backend took the switch. */
  switchEndpoint: (endpointId: string) => Promise<boolean>;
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
 * A snapshot has no times or models: those were noted by the window when the items
 * arrived. When it attaches again to the same conversation, what it knew about
 * the items still there is kept. Another conversation may reuse the item numbers,
 * so nothing is carried into it.
 */
function withKnownMeta(fresh: ChatState, known: ChatState | null): ChatState {
  if (known === null || known.conversation === null || known.conversation !== fresh.conversation) {
    return fresh;
  }
  const meta = { ...fresh.meta };
  for (const item of fresh.items) {
    const old = known.meta[item.itemId];
    if (old !== undefined && meta[item.itemId] === undefined) {
      meta[item.itemId] = old;
    }
  }
  return { ...fresh, meta };
}

/**
 * The stream of the app's conversation: attach, buffer what comes before the
 * snapshot, then apply events in order. A gap in `seq` attaches again for a new
 * snapshot. The attach does not depend on a device or a connection; it is
 * released (`ai_detach`) on unmount and before every new attach.
 */
function useStream(api: AiApi, generation: number, resync: () => void) {
  const [chat, setChat] = useState<ChatState | null>(null);
  // The newest state, so an event is applied once and not inside a state updater.
  const latest = useRef<ChatState | null>(null);
  const commit = useCallback((next: ChatState | null) => {
    latest.current = next;
    setChat(next);
  }, []);
  useEffect(() => {
    let live = true;
    let detach: (() => void) | null = null;
    let ready = false;
    const buffered: AiEvent[] = [];
    const take = (e: AiEvent) => {
      const cur = latest.current;
      if (!live) {
        return;
      }
      if (!ready || cur === null) {
        buffered.push(e);
        return;
      }
      const next = applyEvent(cur, e);
      if (next === "resync") {
        resync();
      } else if (next !== cur) {
        commit(next);
      }
    };
    api
      .attach(null, take)
      .then((a) => {
        detach = a.detach;
        if (!live) {
          a.detach();
          return;
        }
        const first = buffered.reduce<ChatState>((s, e) => {
          const next = applyEvent(s, e);
          return next === "resync" ? s : next;
        }, withKnownMeta(fromSnapshot(a.snapshot), latest.current));
        ready = true;
        commit(first);
      })
      .catch(() => {
        // Without a snapshot the panel stays empty; the next attach tries again.
      });
    return () => {
      live = false;
      detach?.();
    };
  }, [api, generation, resync, commit]);
  return { chat };
}

/**
 * The app's conversation (DESIGN.md 3.6, 4.9.9, 4.9.13), held as chat items fed
 * by the event stream. The conversation does not depend on the connection: it
 * goes on when the last one closes and is not replaced when one opens. Only
 * `hasConnection` changes what the panel offers. Terminal bytes never come here.
 */
export function useConversation(
  api: AiApi,
  /** The device of the selected tab, sent with a message; `null` when there is no tab. */
  device: string | null,
  connectionOpen: boolean,
  endpointsVersion: number,
): Conversation {
  const [generation, setGeneration] = useState(0);
  const [opError, setOpError] = useState<OpErrorCode | null>(null);
  const [refusedNoEndpoint, setRefusedNoEndpoint] = useState(false);
  const [stopList, setStopList] = useState<StopItem[] | null>(null);
  const resync = useCallback(() => setGeneration((g) => g + 1), []);
  const { chat } = useStream(api, generation, resync);
  const fallback = useDefaultEndpoint(api, endpointsVersion);

  useEffect(() => setRefusedNoEndpoint(false), [endpointsVersion]);

  const run = useCallback(async (act: () => Promise<void>): Promise<boolean> => {
    setOpError(null);
    try {
      await act();
      return true;
    } catch (reason) {
      const code = asOpError(reason).code;
      setOpError(code);
      setRefusedNoEndpoint(code === "no_endpoint");
      return false;
    }
  }, []);

  return {
    chat,
    hasConnection: connectionOpen,
    canRefer: connectionOpen,
    running: chat !== null && isRunning(chat),
    endpoint: chat?.endpoint ?? fallback.endpoint,
    noEndpoint: refusedNoEndpoint || (fallback.loaded && fallback.endpoint === null),
    opError,
    preview: (text, refs = []) => api.preview(null, device, text, refs),
    // Each message goes with the device of the selected tab at send time (DESIGN.md 3.6).
    send: async (text, refs = [], confirmLarge = false) => {
      if (text.trim() === "") {
        return false;
      }
      setStopList(null);
      return run(() => api.send(null, device, text, refs, confirmLarge));
    },
    stopList,
    stop: async (interrupt = false) => {
      await run(async () => {
        const list = await api.stop(null, interrupt);
        setStopList(list.length > 0 ? list : null);
      });
    },
    retry: async () => {
      setStopList(null);
      await run(() => api.retry(null));
    },
    continueSteps: async () => void (await run(() => api.continueSteps(null))),
    newChat: async () => {
      setStopList(null);
      await run(() => api.newChat(null));
    },
    answerWeb: async (callId, answer) => void (await run(() => api.answerWeb(null, callId, answer))),
    answerUserAction: async (callId, done, text) =>
      void (await run(() => api.answerUserAction(null, callId, done, text))),
    switchEndpoint: (id) => run(() => api.switchEndpoint(null, id)),
  };
}
