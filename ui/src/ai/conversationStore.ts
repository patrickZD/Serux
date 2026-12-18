// The conversations of the window, one per key (ADR-0062, DESIGN.md 3.6 "窗口里的行为").
// A key is the connection id of a serial or SSH tab, or `null` for the general
// conversation. Each key has its own event stream, attached the first time the
// key is shown and kept while the tab exists, so a tab that is not shown still
// follows its turn. Chat items only: terminal bytes never come here.
//
// T173/T175: a serial or SSH key may hold up to MAX_OPEN_CHATS conversations,
// each identified by a ChatHandle (u32 from the backend). The general conversation
// (key `null`) has only one. `get(key)` returns the *current* chat; callers that
// need a specific chat use `getChat(key, handle)`.
import type { AiApi, AiEvent, ConvKey, OpErrorCode, QueuedMessage, StopItem } from "./api";
import type { ApprovalAnswer, ApprovalCardData } from "./approval";
import { createApprovalFeed } from "./approvalFeed";
import { applyEvent, fromSnapshot, isRunning, type ChatState } from "./chatState";
import type { Choice } from "./feedback";
import type { ReferenceCard } from "./references";

/** Backend-assigned handle for one chat within a tab group (T173). */
export type ChatHandle = number;

/** Maximum open chats per terminal tab (DESIGN.md §3.6.2). */
export const MAX_OPEN_CHATS = 5;

/** What the window keeps for one key. */
export interface ConversationView {
  /** `null` until the first snapshot arrives. */
  chat: ChatState | null;
  /** Why the last operation was refused; cleared by the next one. */
  opError: OpErrorCode | null;
  /** What the turn did, from the last Stop; `null` until a Stop, and again after the next message. */
  stopList: StopItem[] | null;
  /** The text in the box. */
  draft: string;
  /** Quoted terminal text waiting for the next message (T60). */
  references: readonly ReferenceCard[];
  /** The approval cards of this key that wait for the person (ADR-0062 B7). */
  approvals: readonly ApprovalCardData[];
  /** How the person rated the answers of this key's conversation, by item id (T160). */
  ratings: Readonly<Record<number, Choice>>;
}

/** What the window may change of a key; the chat and the approval cards come from the backend only. */
export type ViewChange = Partial<Omit<ConversationView, "chat" | "approvals" | "ratings">>;

export interface ConversationStore {
  /** The commands the store attaches and closes with; the panel sends through the same ones. */
  readonly api: AiApi;
  /** Attach `key` unless it is attached already. */
  ensure: (key: ConvKey) => void;
  /** The view of `key`. The same object until it changes, as `useSyncExternalStore` needs. */
  get: (key: ConvKey) => ConversationView;
  subscribe: (listener: () => void) => () => void;
  patch: (key: ConvKey, change: ViewChange) => void;
  /**
   * Keep the cards a queued message carried, by the id the backend gave it. When the message
   * comes back unsent they return to the box with its words; once it is sent they are dropped.
   */
  keepCards: (key: ConvKey, id: number, cards: readonly ReferenceCard[]) => void;
  /** The person answered the approval card `actionId` of `key`: it goes, and the answer carries `key`. */
  answerApproval: (key: ConvKey, actionId: string, answer: ApprovalAnswer) => void;
  /**
   * Rate the answer `itemId` of `key`. The window shows the choice at once; it resolves `false`
   * and shows the old one again when the backend did not store it (T160). Changes of one key are
   * sent in the order they were made.
   */
  rate: (key: ConvKey, itemId: number, choice: Choice) => Promise<boolean>;
  /** Read the ratings of `key` again, after the conversation behind it changed. */
  reloadRatings: (key: ConvKey) => void;
  /** The tab of `key` closed: `ai_close`, then the stream goes, then what the window kept. */
  close: (key: string) => Promise<void>;
  /** The window goes away: every stream is released and no conversation is closed. */
  dispose: () => void;

  // -- Multi-chat per tab (T173/T175, DESIGN.md §3.6.2) ----------------------

  /** The handles of the chats open in `key`, in order. Empty for the general conversation (one chat, no tabs). */
  chatHandles: (key: ConvKey) => readonly ChatHandle[];
  /** The handle of the chat the person sees in `key`. */
  currentChat: (key: ConvKey) => ChatHandle | null;
  /** Open a new chat in `key` via the backend; resolves to its handle, or rejects when full. */
  openChat: (key: ConvKey) => Promise<ChatHandle>;
  /** Switch the person's view to `handle` within `key`. */
  switchChat: (key: ConvKey, handle: ChatHandle) => void;
  /** Close one chat within `key`: stop it, release its stream, keep the conversation in the history. */
  closeChat: (key: ConvKey, handle: ChatHandle) => Promise<void>;
  /** The view of a specific chat by handle. */
  getChat: (key: ConvKey, handle: ChatHandle) => ConversationView;
  /**
   * Take the list of chats of `key` from the backend. A reloaded window knows one chat while the
   * backend may hold more, and a chat without a tab cannot be seen, closed or resumed into.
   */
  syncChats: (key: ConvKey) => Promise<void>;
}

const EMPTY: ConversationView = {
  chat: null,
  opError: null,
  stopList: null,
  draft: "",
  references: [],
  approvals: [],
  ratings: {},
};

/** What the dot after a tab's name says of its conversation; `null` draws no dot. */
export type ConversationMark = "running" | "waiting" | null;

/**
 * Five-state mark for a chat tab (DESIGN.md §3.6.2).
 * - idle: nothing happening
 * - running: model is streaming or tools are executing (blue pulsing)
 * - done: turn just completed, not yet viewed (green)
 * - waiting: approval/question/user-action card pending (orange)
 * - error: last action failed or was rejected (red)
 */
export type ChatMark = "idle" | "running" | "done" | "waiting" | "error";

/** Compute the five-state mark for one chat view. */
export function chatMark(view: ConversationView): ChatMark {
  const running = view.chat !== null && isRunning(view.chat);
  const asking =
    running &&
    (view.chat?.items ?? []).some(
      (x) => x.kind === "tool_call" && x.state === "asking",
    );
  if (view.approvals.length > 0 || asking) {
    return "waiting";
  }
  if (running) {
    return "running";
  }
  if (view.chat?.outcome === "failed") {
    return "error";
  }
  if (view.chat?.outcome === "completed") {
    return "done";
  }
  return "idle";
}

/**
 * The state of a tab's conversation for its dot (ADR-0062 B7): `waiting` while an approval card,
 * a question or a "please act" card of a running turn waits for the person, `running` while a
 * turn runs, else nothing. Waiting wins over running.
 */
export function conversationMark(view: ConversationView): ConversationMark {
  const running = view.chat !== null && isRunning(view.chat);
  const asking = running && (view.chat?.items ?? []).some((x) => x.kind === "tool_call" && x.state === "asking");
  if (view.approvals.length > 0 || asking) {
    return "waiting";
  }
  return running ? "running" : null;
}

/**
 * The marks of the window's tabs, for the tab row. A local tab's connection id is never a key, so
 * it has none. Each tab reads its own mark, so a streamed word draws no tab and no terminal again.
 */
export function tabMarks(store: ConversationStore): {
  subscribe: (listener: () => void) => () => void;
  markOf: (connectionId: string) => ConversationMark;
} {
  return { subscribe: store.subscribe, markOf: (id) => conversationMark(store.get(id)) };
}

/**
 * A snapshot has no times or models: those were noted by the window when the items
 * arrived. When it attaches again to the same conversation, what it knew about
 * the items still there is kept. Another conversation may reuse the item numbers,
 * so nothing is carried into it.
 */
export function withKnownMeta(fresh: ChatState, known: ChatState | null): ChatState {
  if (known !== null && (known.conversation === null || known.conversation !== fresh.conversation)) {
    // A different conversation: nothing carries over.
    return fresh;
  }
  const meta = { ...fresh.meta };
  const now = Date.now();
  for (const item of fresh.items) {
    if (meta[item.itemId] !== undefined) {
      continue;
    }
    const old = known?.meta[item.itemId];
    if (old !== undefined) {
      meta[item.itemId] = old;
    } else {
      // The window never saw this item arrive (resync gap, or first attach with items
      // already in the snapshot). Stamp it with now and the best model guess available: the
      // turn in flight, else the endpoint the snapshot names (DESIGN.md 4.9.13).
      const model = item.kind === "user" || item.kind === "notice"
        ? null
        : (known?.turnModel ?? fresh.turnModel ?? fresh.endpoint?.model ?? null);
      meta[item.itemId] = { at: now, model };
    }
  }
  // The snapshot has no model of the turn in flight; items that start after it still need one.
  // A first attach mid-turn has no prior `turnModel` from `turn_started` (the snapshot covered
  // it). The endpoint's model is the best name there is — the same fallback the items above used.
  const turnModel = known?.turnModel ?? fresh.turnModel
    ?? (fresh.phase !== "idle" ? (fresh.endpoint?.model ?? null) : null);
  return { ...fresh, meta, turnModel };
}

/** The views by key, and who listens to them. */
function viewBook() {
  const views = new Map<ConvKey, ConversationView>();
  const listeners = new Set<() => void>();
  // A listener is a React render answering an event, and that render may write the store again
  // (a card opening, a chat switching). Running the listeners a second time inside the first
  // pass makes React count each of those writes as a nested update, and the fiftieth throws
  // "Maximum update depth exceeded". A write made while the listeners run is therefore taken
  // once more after the current task: the views are already updated, so the second pass draws
  // the newest state and nothing is lost. A chain that keeps writing is moved off the microtask
  // queue onto the next task, so the window redraws at most a few times per task instead of
  // spinning inside one.
  const PASSES_IN_TASK = 4;
  let notifying = false;
  let queued = false;
  let chain = 0;
  const runListeners = () => {
    for (const listener of listeners) {
      listener();
    }
  };
  const notify = () => {
    if (notifying) {
      queued = true;
      return;
    }
    notifying = true;
    try {
      runListeners();
    } finally {
      notifying = false;
    }
    if (!queued) {
      chain = 0;
      return;
    }
    queued = false;
    chain += 1;
    const again = () => {
      if (listeners.size > 0) {
        notify();
      }
    };
    if (chain <= PASSES_IN_TASK) {
      queueMicrotask(again);
    } else {
      setTimeout(again, 0);
    }
  };
  // The Tauri channel hands over queued frames in one synchronous burst: `_Channel_deliver`
  // calls `channel.onmessage` N times in a loop, and each call is a `take`. Notifying per frame
  // would re-enter React once per frame, and 50 of those in one task trip the nested-update
  // limit. A batch therefore stays open for the rest of the task: the first `take` opens it and
  // schedules one microtask that closes it and notifies once. The views are updated on every
  // frame, so the single pass the listeners see is the newest state.
  let batching = false;
  let batchDirty = false;
  const batch = (fn: () => void) => {
    const opened = !batching;
    batching = true;
    try {
      fn();
    } finally {
      if (opened) {
        // Keep `batching` true so the next synchronous `channel.onmessage` → `take` → `put`
        // still writes the view without calling `notify`. A microtask runs after the whole
        // synchronous burst finishes: it closes the batch and notifies once.
        queueMicrotask(() => {
          const dirty = batchDirty;
          batching = false;
          batchDirty = false;
          if (dirty) {
            notify();
          }
        });
      }
    }
  };
  const get = (key: ConvKey): ConversationView => views.get(key) ?? EMPTY;
  const put = (key: ConvKey, next: ConversationView) => {
    views.set(key, next);
    if (batching) {
      batchDirty = true;
    } else {
      notify();
    }
  };
  return {
    get,
    patch: (key: ConvKey, change: ViewChange) => {
      const now = get(key);
      const fields = Object.keys(change) as (keyof ViewChange)[];
      // Every operation clears the error first; a change that changes nothing draws nothing.
      if (fields.every((field) => now[field] === change[field])) {
        return;
      }
      put(key, { ...now, ...change });
    },
    /** A new or resumed conversation starts without the cards collected for the old one. */
    setChat: (key: ConvKey, chat: ChatState) => {
      const now = get(key);
      if (now.chat === chat) {
        return false;
      }
      const was = now.chat?.conversation ?? null;
      const replaced = was !== null && chat.conversation !== null && chat.conversation !== was;
      // The ratings belong to the conversation: another one starts with none (T160).
      const ratings = replaced ? EMPTY.ratings : now.ratings;
      put(key, { ...now, chat, ratings, references: replaced ? EMPTY.references : now.references });
      return replaced;
    },
    setRatings: (key: ConvKey, ratings: Readonly<Record<number, Choice>>) => put(key, { ...get(key), ratings }),
    setCards: (key: ConvKey, approvals: readonly ApprovalCardData[]) => {
      if (get(key).approvals === approvals) {
        return;
      }
      put(key, { ...get(key), approvals });
    },
    /** Tells the listeners without changing a view: the current chat moved, a patch of nothing is skipped. */
    touch: () => notify(),
    drop: (key: ConvKey) => {
      if (views.delete(key)) {
        notify();
      }
    },
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    /** Run `fn` and notify only once at the end rather than on every `put`. */
    batch,
  };
}

type ViewBook = ReturnType<typeof viewBook>;

/** One attach of a key; `live` goes false when it is released, and later events are dropped. */
interface Stream {
  live: boolean;
  detach: (() => void) | null;
}

/**
 * What left the queue unsent (retracted, or cut off by a stop or a failed turn) goes back
 * into the box in front of what has been typed since, so no word is lost (AC-222). The cards
 * it carried come back from what the window kept when it queued the message: the backend's
 * reference has no lines or times to rebuild a card from.
 */
function giveBack(
  book: ViewBook,
  key: ConvKey,
  event: { queued: readonly QueuedMessage[]; returned: readonly QueuedMessage[] },
  kept: Map<number, readonly ReferenceCard[]>,
): void {
  const cards = event.returned.flatMap((q) => kept.get(q.id) ?? []);
  // What is neither waiting nor handed back was sent: its cards are not needed any more.
  const waiting = new Set(event.queued.map((q) => q.id));
  for (const id of [...kept.keys()]) {
    if (!waiting.has(id)) {
      kept.delete(id);
    }
  }
  if (event.returned.length === 0) {
    return;
  }
  const back = event.returned.map((q) => q.text).join("\n");
  const now = book.get(key);
  const have = new Set(now.references.map((c) => c.id));
  book.patch(key, {
    draft: now.draft === "" ? back : `${back}\n${now.draft}`,
    references: [...cards.filter((c) => !have.has(c.id)), ...now.references],
  });
}

/**
 * Attach `key`: buffer what comes before the snapshot, then apply events in order. A gap in
 * `seq` calls `resync`; an attach that fails calls `failed`.
 */
function openStream(
  api: AiApi,
  book: ViewBook,
  key: ConvKey,
  on: { resync: () => void; failed: () => void; attached: () => void; replaced: () => void },
  kept: Map<number, readonly ReferenceCard[]>,
  // Where the chat is kept in the book. A second chat of a tab attaches with the tab's key but
  // lives in a slot of its own, which is the one the panel reads once the chat is current.
  slot: ConvKey = key,
  // The chat of the tab this stream is for. Left out, the backend answers for the tab's shown chat.
  chat?: ChatHandle,
): Stream {
  const stream: Stream = { live: true, detach: null };
  let ready = false;
  const buffered: AiEvent[] = [];
  const take = (e: AiEvent) => {
    book.batch(() => {
      const cur = book.get(slot).chat;
      if (!stream.live) {
        return;
      }
      if (!ready || cur === null) {
        buffered.push(e);
        return;
      }
      const next = applyEvent(cur, e);
      if (next === "resync") {
        on.resync();
      } else if (next !== cur) {
        if (book.setChat(slot, next)) {
          on.replaced();
        }
        if (e.type === "queue_changed") {
          giveBack(book, slot, e, kept);
        }
      }
    });
  };
  api
    .attach(key, take, chat)
    .then((a) => {
      stream.detach = a.detach;
      if (!stream.live) {
        a.detach();
        return;
      }
      const first = buffered.reduce<ChatState>((s, e) => {
        const next = applyEvent(s, e);
        return next === "resync" ? s : next;
      }, withKnownMeta(fromSnapshot(a.snapshot), book.get(slot).chat));
      ready = true;
      book.setChat(slot, first);
      on.attached();
    })
    .catch(on.failed);
  return stream;
}

export function createConversationStore(api: AiApi): ConversationStore {
  const book = viewBook();
  const cards = createApprovalFeed(api, { get: (key) => book.get(key).approvals, set: book.setCards });
  const streams = new Map<ConvKey, Stream>();
  // Cards of the messages waiting in each key's queue, by queue id (window memory only).
  const kept = new Map<ConvKey, Map<number, readonly ReferenceCard[]>>();
  const keptOf = (key: ConvKey) => {
    const found = kept.get(key) ?? new Map<number, readonly ReferenceCard[]>();
    kept.set(key, found);
    return found;
  };
  const release = (key: ConvKey) => {
    const stream = streams.get(key);
    streams.delete(key);
    if (stream !== undefined) {
      stream.live = false;
      stream.detach?.();
    }
  };
  // The ratings come from the backend, which owns them; the window keeps what it shows.
  const reloadRatings = (key: ConvKey) => {
    api.feedbackList(key).then(
      (list) => book.setRatings(key, Object.fromEntries(list.map((r) => [r.itemId, { state: r.state, tags: r.tags, keyStep: r.keyStep, note: r.note }]))),
      () => undefined,
    );
  };
  const writes = new Map<ConvKey, Promise<unknown>>();
  const rate = (key: ConvKey, itemId: number, choice: Choice): Promise<boolean> => {
    const now = book.get(key).ratings;
    const others = Object.fromEntries(Object.entries(now).filter(([id]) => Number(id) !== itemId));
    book.setRatings(key, (choice.state === "none" && !choice.keyStep) ? others : { ...others, [itemId]: choice });
    const sent = (writes.get(key) ?? Promise.resolve()).then(() =>
      api.feedback(key, itemId, choice).then(
        () => true,
        () => false,
      ),
    );
    writes.set(key, sent);
    return sent.then((ok) => {
      if (!ok) {
        // Not stored: show what the backend holds.
        reloadRatings(key);
      }
      return ok;
    });
  };
  const attach = (key: ConvKey, chat?: ChatHandle) => {
    const stream = openStream(
      api,
      book,
      key,
      {
      resync: () => {
        release(key);
        attach(key, chat);
      },
      failed: () => {
        if (streams.get(key) === stream) {
          streams.delete(key);
        }
      },
      attached: () => {
        cards.reload(key, () => streams.get(key) === stream);
        reloadRatings(key);
      },
      replaced: () => reloadRatings(key),
      },
      keptOf(key),
      key,
      chat,
    );
    streams.set(key, stream);
  };

  // -- Multi-chat group tracker (T173/T175, DESIGN.md §3.6.2) ----------------
  // For each connection key, the handles of the open chats and which is current.
  // The general conversation (key `null`) has no group: it is always one chat.
  // Handle 0 is the first chat of a key (the one `ensure` creates); additional
  // handles come from `openChat` via the backend.
  interface ChatGroup {
    handles: ChatHandle[];
    current: ChatHandle;
  }
  const groups = new Map<string, ChatGroup>();

  // Composite key for a specific chat handle within a tab.
  const chatKey = (key: ConvKey, handle: ChatHandle): ConvKey => {
    if (key === null || handle === 0) return key;
    return `${key}\0${handle}`;
  };

  // The group of `key`, or a default single-chat group.
  const groupOf = (key: ConvKey): ChatGroup | null => {
    if (key === null) return null;
    return groups.get(key) ?? null;
  };

  // Ensure the group exists for a keyed tab with its first chat (handle 0).
  const ensureGroup = (key: string): ChatGroup => {
    let g = groups.get(key);
    if (g === undefined) {
      g = { handles: [0], current: 0 };
      groups.set(key, g);
    }
    return g;
  };

  // Attach the event stream of one chat of `key`. The backend uses the same key but the events
  // go to the chat-specific slot through the handle.
  const attachChat = (key: string, handle: ChatHandle) => {
    const ck = chatKey(key, handle);
    if (streams.has(ck)) return;
    const stream = openStream(
      api,
      book,
      key, // The backend key (connection id); events are routed here.
      {
        resync: () => {
          release(ck);
          // Re-attach to the same chat-key slot.
          streams.delete(ck);
        },
        failed: () => streams.delete(ck),
        attached: () => {
          cards.reload(key, () => streams.has(ck));
        },
        replaced: () => undefined,
      },
      keptOf(ck),
      ck,
      handle,
    );
    streams.set(ck, stream);
  };

  return {
    api,
    ensure: (key) => {
      cards.start();
      if (!streams.has(key)) {
        attach(key);
      }
      // Track the group for keyed tabs.
      if (key !== null) {
        ensureGroup(key);
      }
    },
    get: (key) => {
      // Return the current chat's view.
      const g = groupOf(key);
      if (g === null || g.current === 0) return book.get(key);
      return book.get(chatKey(key, g.current));
    },
    subscribe: book.subscribe,
    patch: (key, change) => {
      const g = groupOf(key);
      if (g === null || g.current === 0) {
        book.patch(key, change);
      } else {
        book.patch(chatKey(key, g.current), change);
      }
    },
    keepCards: (key, id, list) => {
      if (list.length > 0) {
        keptOf(key).set(id, list);
      }
    },
    answerApproval: cards.answer,
    rate,
    reloadRatings,
    close: async (key) => {
      await api.close(key).catch(() => undefined);
      kept.delete(key);
      // Release all chats of this key's group.
      const g = groups.get(key);
      if (g !== undefined) {
        for (const h of g.handles) {
          const ck = chatKey(key, h);
          release(ck);
          book.drop(ck);
        }
        groups.delete(key);
      }
      release(key);
      book.drop(key);
    },
    dispose: () => {
      cards.stop();
      [...streams.keys()].forEach(release);
    },

    // -- Multi-chat methods ---------------------------------------------------

    chatHandles: (key) => {
      if (key === null) return [];
      const g = groupOf(key);
      return g?.handles ?? [];
    },

    currentChat: (key) => {
      if (key === null) return null;
      const g = groupOf(key);
      return g?.current ?? null;
    },

    openChat: async (key) => {
      if (key === null) {
        throw new Error("general conversation has no multi-chat");
      }
      const open = ensureGroup(key);
      // An empty chat that is not running is the new chat already: stay on it.
      const shown = book.get(chatKey(key, open.current)).chat;
      if (shown !== null && shown.items.length === 0 && !isRunning(shown)) {
        return open.current;
      }
      if (open.handles.length >= MAX_OPEN_CHATS) {
        throw new Error("the tab already has the most chats open");
      }
      const handle = await api.openChat(key);
      const g = ensureGroup(key);
      g.handles.push(handle);
      g.current = handle;
      attachChat(key, handle);
      // Tell the listeners: the panel draws the new tab and the new chat's view.
      book.touch();
      return handle;
    },

    switchChat: (key, handle) => {
      if (key === null) return;
      const g = groupOf(key);
      if (g !== null && g.handles.includes(handle)) {
        g.current = handle;
        // The backend acts on its current chat when a command names none.
        void api.setChat(key, handle).catch(() => undefined);
        // Notify listeners so the panel re-renders with the new current chat. A patch of
        // nothing is skipped by the book, so this one must not be a patch.
        book.touch();
      }
    },

    closeChat: async (key, handle) => {
      if (key === null) return;
      const g = groups.get(key);
      if (g === undefined) return;
      const idx = g.handles.indexOf(handle);
      if (idx === -1) return;

      if (g.handles.length === 1) {
        // The tab keeps one chat: closing it clears it, so "x" always does something.
        await api.newChat(key, handle).catch(() => undefined);
        return;
      }

      // Stop and release this chat; the backend drops it from its group.
      const ck = chatKey(key, handle);
      await api.stop(key, false, handle).catch(() => undefined);
      await api.closeChat(key, handle).catch(() => undefined);
      release(ck);
      book.drop(ck);
      kept.delete(ck);

      g.handles.splice(idx, 1);
      if (g.current === handle) {
        // Switch to the nearest remaining chat and tell the backend.
        g.current = g.handles[Math.min(idx, g.handles.length - 1)] ?? 0;
        void api.setChat(key, g.current).catch(() => undefined);
      }
      // Trigger re-render (see switchChat: an empty patch draws nothing).
      book.touch();
    },

    getChat: (key, handle) => {
      const ck = chatKey(key, handle);
      return book.get(ck);
    },

    syncChats: async (key) => {
      if (key === null) return;
      const held = await api.chatsOf(key).catch(() => null);
      if (held === null || held.handles.length === 0) return;
      const g = ensureGroup(key);
      // The backend's list is the whole truth: a handle it no longer holds has no tab here.
      for (const gone of g.handles.filter((h) => !held.handles.includes(h) && h !== 0)) {
        const ck = chatKey(key, gone);
        release(ck);
        book.drop(ck);
      }
      g.handles = [...held.handles];
      // The key's own slot is chat 0: draw that one, not the chat the tab happens to show.
      release(key);
      if (held.handles.includes(0)) {
        attach(key, 0);
      } else {
        book.drop(key);
      }
      for (const handle of g.handles) {
        if (handle !== 0) {
          attachChat(key, handle);
        }
      }
      // Stay on what the backend shows: its commands without a handle act on that chat.
      g.current = held.handles.includes(held.current) ? held.current : (g.handles[0] ?? 0);
      book.touch();
    },
  };
}
