import type {
  ClearResult,
  ConversationErrorKind,
  ConversationListItem,
  ConversationPage,
  ConversationQuery,
  EndpointBrief,
  ResumeFailure,
  ResumeOutcome,
} from "./api";
import { blankSnapshot } from "./fakeApi";
import type { HistoryApi } from "./history";

/** An in-memory `HistoryApi` for tests: records calls, filters like the backend does. */
export interface FakeHistory extends HistoryApi {
  queries: ConversationQuery[];
  resumed: { id: string; endpointId?: string }[];
  removed: string[];
  cleared: number;
  setItems: (items: ConversationListItem[]) => void;
  setEndpoints: (endpoints: EndpointBrief[]) => void;
  /** The next resume rejects with this, once. */
  failResume: (failure: ResumeFailure) => void;
  /** The next remove rejects with this, once. */
  failRemove: (failure: ConversationErrorKind) => void;
  /** What the next `clearAll` reports. */
  setClearResult: (result: ClearResult) => void;
  /** Answers the next list call as the backend does for a replaced search. */
  cancelNext: () => void;
  /** The next list call reports that not everything was searched. */
  partialNext: () => void;
  /** What `usage` reports; `null` makes it fail. */
  setUsage: (usage: { count: number; bytes: number } | null) => void;
}

export function listItem(over: Partial<ConversationListItem> & { id: string }): ConversationListItem {
  return {
    title: over.id,
    deviceIds: [],
    createdAt: "2026-11-22T10:00:00Z",
    updatedAt: "2026-11-22T10:04:00Z",
    lastModel: null,
    lastEndpointId: null,
    turns: 1,
    unreadable: false,
    ...over,
  };
}

export function createFakeHistory(initial: ConversationListItem[] = []): FakeHistory {
  let items = initial;
  let endpoints: EndpointBrief[] = [];
  let resumeFailure: ResumeFailure | null = null;
  let removeFailure: ConversationErrorKind | null = null;
  let clearResult: ClearResult = { removed: 0, failed: [] };
  let cancel = false;
  let partial = false;
  let usage: { count: number; bytes: number } | null = { count: 0, bytes: 0 };

  const fake: FakeHistory = {
    queries: [],
    resumed: [],
    removed: [],
    cleared: 0,
    setItems: (next) => {
      items = next;
    },
    setEndpoints: (next) => {
      endpoints = next;
    },
    failResume: (f) => {
      resumeFailure = f;
    },
    failRemove: (f) => {
      removeFailure = f;
    },
    setClearResult: (r) => {
      clearResult = r;
    },
    cancelNext: () => {
      cancel = true;
    },
    partialNext: () => {
      partial = true;
    },
    setUsage: (u) => {
      usage = u;
    },
    list: async (q): Promise<ConversationPage> => {
      fake.queries.push(q);
      if (cancel) {
        cancel = false;
        return { items: [], partial: false, cancelled: true };
      }
      const word = q.query?.toLowerCase();
      const hits = items
        .filter((i) => q.device === undefined || i.deviceIds.includes(q.device))
        .filter((i) => word === undefined || (!i.unreadable && i.title.toLowerCase().includes(word)))
        .map((i) => (word === undefined ? i : { ...i, snippet: i.snippet ?? i.title }));
      const start = q.cursor === undefined ? 0 : Number(q.cursor);
      const page = hits.slice(start, start + q.limit);
      const next = start + q.limit < hits.length ? String(start + q.limit) : undefined;
      const wasPartial = partial;
      partial = false;
      return { items: page, ...(next === undefined ? {} : { nextCursor: next }), partial: wasPartial, cancelled: false };
    },
    resume: async (id, endpointId): Promise<ResumeOutcome> => {
      fake.resumed.push({ id, ...(endpointId === undefined ? {} : { endpointId }) });
      if (resumeFailure !== null) {
        const failure = resumeFailure;
        resumeFailure = null;
        throw failure;
      }
      return { snapshot: blankSnapshot({ conversation: id }), truncatedTurns: 0 };
    },
    remove: async (id) => {
      fake.removed.push(id);
      if (removeFailure !== null) {
        const failure = removeFailure;
        removeFailure = null;
        throw failure;
      }
      items = items.filter((i) => i.id !== id);
      return { removed: true };
    },
    clearAll: async () => {
      fake.cleared += 1;
      items = [];
      return clearResult;
    },
    endpoints: async () => endpoints,
    usage: async () => {
      if (usage === null) {
        throw { kind: "failed" };
      }
      return usage;
    },
    meta: async (id) => {
      const found = items.find((i) => i.id === id);
      if (found === undefined) {
        throw { kind: "not_found" };
      }
      return { ...found, lastEndpointId: found.lastEndpointId, resumedFrom: undefined, bytes: 0 };
    },
  };
  return fake;
}
