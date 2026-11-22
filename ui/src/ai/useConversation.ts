import { useCallback, useEffect, useRef, useState } from "react";

import { asOpError, type AiApi, type AiEvent, type EndpointBrief, type OpErrorCode } from "./api";
import { applyEvent, fromSnapshot, isRunning, type ChatState } from "./chatState";

/** What `useConversation` gives the panel. */
export interface Conversation {
  /** `null` until the first snapshot of this device arrives. */
  chat: ChatState | null;
  /** The device has no connection left: shown, not changeable (DESIGN.md 3.6). */
  closed: boolean;
  running: boolean;
  /** The endpoint of the conversation, else the one a first message would use. */
  endpoint: EndpointBrief | null;
  /** No endpoint is configured: the panel shows the empty state. */
  noEndpoint: boolean;
  /** Why the last operation was refused; cleared by the next one. */
  opError: OpErrorCode | null;
  send: (text: string) => Promise<boolean>;
  stop: () => Promise<void>;
  retry: () => Promise<void>;
  continueSteps: () => Promise<void>;
  newChat: () => Promise<void>;
  /** The consent dialog was answered; the backend goes on or ends the turn. */
  consentDone: () => void;
}

interface Owned {
  device: string;
  chat: ChatState;
}

/** The device's default endpoint, read again whenever `version` changes. */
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
 * The stream of one device: attach, buffer what comes before the snapshot, then
 * apply events in order. A gap in `seq` attaches again for a new snapshot.
 */
function useStream(api: AiApi, device: string | null, generation: number, resync: () => void) {
  const [owned, setOwned] = useState<Owned | null>(null);
  // The newest state, so an event is applied once and not inside a state updater.
  const latest = useRef<Owned | null>(null);
  const commit = useCallback((next: Owned | null) => {
    latest.current = next;
    setOwned(next);
  }, []);
  useEffect(() => {
    if (device === null) {
      return;
    }
    let live = true;
    let detach: (() => void) | null = null;
    let ready = false;
    const buffered: AiEvent[] = [];
    const take = (e: AiEvent) => {
      const cur = latest.current;
      if (!live || (ready && (cur === null || cur.device !== device))) {
        return;
      }
      if (!ready) {
        buffered.push(e);
        return;
      }
      const next = applyEvent(cur!.chat, e);
      if (next === "resync") {
        resync();
      } else if (next !== cur!.chat) {
        commit({ device, chat: next });
      }
    };
    api
      .attach(device, take)
      .then((a) => {
        detach = a.detach;
        if (!live) {
          a.detach();
          return;
        }
        const first = buffered.reduce<ChatState>((s, e) => {
          const next = applyEvent(s, e);
          return next === "resync" ? s : next;
        }, fromSnapshot(a.snapshot));
        ready = true;
        commit({ device, chat: first });
      })
      .catch(() => {
        // Without a snapshot the panel stays empty; the next attach tries again.
      });
    return () => {
      live = false;
      detach?.();
    };
  }, [api, device, generation, resync, commit]);
  const chat = owned !== null && owned.device === device ? owned.chat : null;
  const patch = useCallback(
    (change: (c: ChatState) => ChatState) => {
      const cur = latest.current;
      if (cur !== null) {
        commit({ ...cur, chat: change(cur.chat) });
      }
    },
    [commit],
  );
  return { chat, patch };
}

/**
 * The conversation of one device (DESIGN.md 3.6, 4.9.9), held as chat items fed
 * by the event stream. `connectionOpen` is whether the device has a connection:
 * when it goes from closed to open the conversation is attached again, which
 * starts a new, empty one. Terminal bytes never come here.
 */
export function useConversation(
  api: AiApi,
  device: string | null,
  connectionOpen: boolean,
  endpointsVersion: number,
): Conversation {
  const [generation, setGeneration] = useState(0);
  const [opError, setOpError] = useState<OpErrorCode | null>(null);
  const [refusedNoEndpoint, setRefusedNoEndpoint] = useState(false);
  const wasOpen = useRef(connectionOpen);
  const resync = useCallback(() => setGeneration((g) => g + 1), []);
  const { chat, patch } = useStream(api, device, generation, resync);
  const fallback = useDefaultEndpoint(api, endpointsVersion);

  useEffect(() => {
    if (connectionOpen && !wasOpen.current) {
      resync();
    }
    wasOpen.current = connectionOpen;
  }, [connectionOpen, resync]);
  useEffect(() => setRefusedNoEndpoint(false), [endpointsVersion]);

  const closed = !connectionOpen || chat?.phase === "closed";
  const run = useCallback(
    async (act: (d: string) => Promise<void>): Promise<boolean> => {
      if (device === null || closed) {
        return false;
      }
      setOpError(null);
      try {
        await act(device);
        return true;
      } catch (reason) {
        const code = asOpError(reason).code;
        setOpError(code);
        setRefusedNoEndpoint(code === "no_endpoint");
        return false;
      }
    },
    [device, closed],
  );

  return {
    chat,
    closed,
    running: chat !== null && !closed && isRunning(chat),
    endpoint: chat?.endpoint ?? fallback.endpoint,
    noEndpoint: refusedNoEndpoint || (fallback.loaded && fallback.endpoint === null),
    opError,
    send: (text) => (text.trim() === "" ? Promise.resolve(false) : run((d) => api.send(d, text))),
    stop: async () => void (await run((d) => api.stop(d))),
    retry: async () => void (await run((d) => api.retry(d))),
    continueSteps: async () => void (await run((d) => api.continueSteps(d))),
    newChat: async () => void (await run((d) => api.newChat(d))),
    consentDone: () => patch((c) => ({ ...c, consent: null })),
  };
}
