// The conversations of the window, one per key (ADR-0062, DESIGN.md 3.6 "窗口里的行为").
// A key is the connection id of a serial or SSH tab, or `null` for the general
// conversation. Each key has its own event stream, attached the first time the
// key is shown and kept while the tab exists, so a tab that is not shown still
// follows its turn. Chat items only: terminal bytes never come here.
import type { AiApi, AiEvent, ConvKey, OpErrorCode, QueuedMessage, StopItem } from "./api";
import type { ApprovalAnswer, ApprovalCardData } from "./approval";
import { createApprovalFeed } from "./approvalFeed";
import { applyEvent, fromSnapshot, isRunning, type ChatState } from "./chatState";
import type { Choice } from "./feedback";
import type { ReferenceCard } from "./references";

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

/** The views by key, and who listens to them. */
function viewBook() {
  const views = new Map<ConvKey, ConversationView>();
  const listeners = new Set<() => void>();
  const notify = () => listeners.forEach((listener) => listener());
  const get = (key: ConvKey): ConversationView => views.get(key) ?? EMPTY;
  const put = (key: ConvKey, next: ConversationView) => {
    views.set(key, next);
    notify();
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
      const was = now.chat?.conversation ?? null;
      const replaced = was !== null && chat.conversation !== null && chat.conversation !== was;
      // The ratings belong to the conversation: another one starts with none (T160).
      const ratings = replaced ? EMPTY.ratings : now.ratings;
      put(key, { ...now, chat, ratings, references: replaced ? EMPTY.references : now.references });
      return replaced;
    },
    setRatings: (key: ConvKey, ratings: Readonly<Record<number, Choice>>) => put(key, { ...get(key), ratings }),
    setCards: (key: ConvKey, approvals: readonly ApprovalCardData[]) => put(key, { ...get(key), approvals }),
    drop: (key: ConvKey) => {
      if (views.delete(key)) {
        notify();
      }
    },
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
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
): Stream {
  const stream: Stream = { live: true, detach: null };
  let ready = false;
  const buffered: AiEvent[] = [];
  const take = (e: AiEvent) => {
    const cur = book.get(key).chat;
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
      if (book.setChat(key, next)) {
        on.replaced();
      }
      if (e.type === "queue_changed") {
        giveBack(book, key, e, kept);
      }
    }
  };
  api
    .attach(key, take)
    .then((a) => {
      stream.detach = a.detach;
      if (!stream.live) {
        a.detach();
        return;
      }
      const first = buffered.reduce<ChatState>((s, e) => {
        const next = applyEvent(s, e);
        return next === "resync" ? s : next;
      }, withKnownMeta(fromSnapshot(a.snapshot), book.get(key).chat));
      ready = true;
      book.setChat(key, first);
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
      (list) => book.setRatings(key, Object.fromEntries(list.map((r) => [r.itemId, { state: r.state, tags: r.tags, note: r.note }]))),
      () => undefined,
    );
  };
  const writes = new Map<ConvKey, Promise<unknown>>();
  const rate = (key: ConvKey, itemId: number, choice: Choice): Promise<boolean> => {
    const now = book.get(key).ratings;
    const others = Object.fromEntries(Object.entries(now).filter(([id]) => Number(id) !== itemId));
    book.setRatings(key, choice.state === "none" ? others : { ...others, [itemId]: choice });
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
  const attach = (key: ConvKey) => {
    const stream = openStream(
      api,
      book,
      key,
      {
      // A missing event: attach again for a new snapshot, releasing the old stream first.
      resync: () => {
        release(key);
        attach(key);
      },
      // Without a snapshot the panel stays empty; showing the key again tries again.
      failed: () => {
        if (streams.get(key) === stream) {
          streams.delete(key);
        }
      },
      // The cards still open for the key, so they survive a reload of the window.
      attached: () => {
        cards.reload(key, () => streams.get(key) === stream);
        reloadRatings(key);
      },
      // Another conversation behind the key: its ratings are read, the old ones are gone.
      replaced: () => reloadRatings(key),
      },
      keptOf(key),
    );
    streams.set(key, stream);
  };
  return {
    api,
    ensure: (key) => {
      cards.start();
      if (!streams.has(key)) {
        attach(key);
      }
    },
    get: book.get,
    subscribe: book.subscribe,
    patch: book.patch,
    keepCards: (key, id, list) => {
      if (list.length > 0) {
        keptOf(key).set(id, list);
      }
    },
    answerApproval: cards.answer,
    rate,
    reloadRatings,
    close: async (key) => {
      // The tab is going either way; a failed close leaves nothing for the window to do.
      await api.close(key).catch(() => undefined);
      kept.delete(key);
      release(key);
      book.drop(key);
    },
    dispose: () => {
      cards.stop();
      [...streams.keys()].forEach(release);
    },
  };
}
