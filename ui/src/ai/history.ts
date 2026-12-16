// Conversation history (T78, DESIGN.md 4.9.13): what the history view calls, and
// its pure helpers. The window sends ids and search words, never paths.
import { useCallback, useEffect, useRef, useState } from "react";

import { endpointList } from "../settings/endpointsApi";
import { storageUsage } from "../settings/storageApi";
import {
  conversationClearAll,
  conversationDelete,
  conversationList,
  conversationResume,
  type ClearResult,
  type ConversationListItem,
  type ConversationPage,
  type ConversationQuery,
  type ConvKey,
  type EndpointBrief,
  type ResumeFailure,
  type ResumeOutcome,
} from "./api";

/** The i18n key that explains why a resume failed (the history view and the timeline's jump). */
export function resumeMessage(failure: ResumeFailure): string {
  switch (failure.kind) {
    case "busy":
      return "history.busy";
    case "not_found":
      return "history.notFound";
    case "unreadable":
      return "history.unreadableError";
    case "not_portable":
      return "history.notPortable";
    case "in_use":
      return "history.openElsewhere";
    case "unknown_connection":
      return "history.connectionClosed";
    default:
      return "history.resumeFailed";
  }
}

/** What the view calls. Injected, so tests need no Tauri. Rejections are the backend's `{ kind }` objects. */
export interface HistoryApi {
  list: (q: ConversationQuery) => Promise<ConversationPage>;
  /** Into the conversation of `key`, the shown tab's; another tab's open conversation is `in_use`. */
  resume: (key: ConvKey, id: string, endpointId?: string) => Promise<ResumeOutcome>;
  remove: (id: string) => Promise<{ removed: boolean }>;
  clearAll: () => Promise<ClearResult>;
  /** How many conversations are stored and how much room they take, for the clear question. */
  usage: () => Promise<{ count: number; bytes: number }>;
  /** The configured endpoints, for the choice when the conversation's own is gone. */
  endpoints: () => Promise<EndpointBrief[]>;
}

export const liveHistoryApi: HistoryApi = {
  list: conversationList,
  resume: conversationResume,
  remove: conversationDelete,
  clearAll: conversationClearAll,
  usage: async () => {
    const u = await storageUsage();
    return { count: u.conversations, bytes: u.conversationBytes };
  },
  endpoints: async () =>
    (await endpointList()).endpoints.map((e) => ({ id: e.id, name: e.name, model: e.model })),
};

/** Quiet time after the last key before a search is sent. */
export const SEARCH_DEBOUNCE_MS = 250;
/** The backend takes 1 to 50. */
export const DEFAULT_PAGE_SIZE = 30;

export type Scope = "device" | "all";

/** The time column of a history row: hand `key` and `options` to `t()`, which picks the plural form. */
export interface AgoLabel {
  key: "history.ago.now" | "history.ago.minutes" | "history.ago.hours" | "history.ago.days" | "history.date";
  options: { count?: number; date?: string };
}

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;
/** Up to this many days the column counts days; older ones show the date. */
const MAX_RELATIVE_DAYS = 30;

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

/**
 * How long ago `iso` was, seen from `now` (DESIGN.md 4.9.13): elapsed time, so a
 * conversation from 23 hours ago is "23h ago" even across midnight. Dates are local.
 * A time after `now` (a wrong clock) is "just now"; an unparseable stamp gives `null`.
 */
export function agoLabel(iso: string, now: Date): AgoLabel | null {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) {
    return null;
  }
  const elapsed = now.getTime() - at.getTime();
  if (elapsed < MINUTE_MS) {
    return { key: "history.ago.now", options: {} };
  }
  if (elapsed < HOUR_MS) {
    return { key: "history.ago.minutes", options: { count: Math.floor(elapsed / MINUTE_MS) } };
  }
  if (elapsed < DAY_MS) {
    return { key: "history.ago.hours", options: { count: Math.floor(elapsed / HOUR_MS) } };
  }
  const days = Math.floor(elapsed / DAY_MS);
  if (days <= MAX_RELATIVE_DAYS) {
    return { key: "history.ago.days", options: { count: days } };
  }
  const day = `${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
  const date = at.getFullYear() === now.getFullYear() ? day : `${at.getFullYear()}-${day}`;
  return { key: "history.date", options: { date } };
}

/** How many hues the list has: the six `--srx-tag-*` colours, checked on both themes. */
export const HUE_COUNT = 6;

/**
 * The hue of a conversation in the list, 0 to 5, from its id. A conversation keeps its hue in
 * every session, and two conversations of one device are told apart by it. Six hues cannot
 * separate every pair: the title and the time still decide. FNV-1a over the lower-cased id:
 * no state, no table to keep.
 */
export function hueOf(id: string): number {
  let hash = 0x811c9dc5;
  for (const ch of id.toLowerCase()) {
    hash = Math.imul(hash ^ (ch.codePointAt(0) ?? 0), 0x01000193) >>> 0;
  }
  return hash % HUE_COUNT;
}

export interface HistoryList {
  items: ConversationListItem[];
  /** The list has been asked for at least once and the last reply is in. */
  loaded: boolean;
  failed: boolean;
  hasMore: boolean;
  /** Only the latest conversations were searched. */
  partial: boolean;
  loadMore: () => void;
  reload: () => void;
}

interface Params {
  api: HistoryApi;
  /** `undefined` lists every conversation. */
  device: string | undefined;
  /** Trimmed; empty lists without a search. */
  query: string;
  pageSize: number;
}

/**
 * One list or search at a time. Every call carries a newer `requestId`, so the
 * backend stops the older search and a reply that is not for the newest call
 * (or says `cancelled`) is dropped.
 */
/** The same conversation twice in one reply would hand React two children with one key. */
function unique(items: ConversationListItem[]): ConversationListItem[] {
  const seen = new Set<string>();
  return items.filter((x) => !seen.has(x.id) && seen.add(x.id) !== undefined);
}

export function useHistoryList({ api, device, query, pageSize }: Params): HistoryList {
  const [items, setItems] = useState<ConversationListItem[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const [next, setNext] = useState<string | undefined>(undefined);
  const [partial, setPartial] = useState(false);
  const [version, setVersion] = useState(0);
  const latest = useRef(0);

  const fetchPage = useCallback(
    (cursor: string | undefined, append: boolean) => {
      latest.current += 1;
      const requestId = latest.current;
      const q: ConversationQuery = { limit: pageSize, requestId };
      if (device !== undefined) {
        q.device = device;
      }
      if (query !== "") {
        q.query = query;
      }
      if (cursor !== undefined) {
        q.cursor = cursor;
      }
      api
        .list(q)
        .then((page) => {
          if (requestId !== latest.current || page.cancelled) {
            return;
          }
          setItems((old) => {
            if (!append) return unique(page.items);
            // A conversation created between pages can shift the cursor, producing
            // an item the previous page already carried. Deduplicate by id so the
            // list never hands React two children with the same key.
            const seen = new Set(old.map((x) => x.id));
            const fresh = page.items.filter((x) => !seen.has(x.id));
            return [...old, ...fresh];
          });
          setNext(page.nextCursor);
          setPartial(page.partial);
          setFailed(false);
          setLoaded(true);
        })
        .catch(() => {
          if (requestId === latest.current) {
            setFailed(true);
            setLoaded(true);
          }
        });
    },
    [api, device, query, pageSize],
  );

  useEffect(() => {
    // The first page of a new filter replaces the list; the old one stays until the reply is in.
    fetchPage(undefined, false);
    return () => {
      latest.current += 1;
    };
  }, [fetchPage, version]);

  return {
    items,
    loaded,
    failed,
    hasMore: next !== undefined,
    partial,
    loadMore: () => next !== undefined && fetchPage(next, true),
    reload: () => setVersion((v) => v + 1),
  };
}
