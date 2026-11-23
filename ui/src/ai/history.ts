// Conversation history (T78, DESIGN.md 4.9.13): what the history view calls, and
// its pure helpers. The window sends ids and search words, never paths.
import { useCallback, useEffect, useRef, useState } from "react";

import { endpointList } from "../settings/endpointsApi";
import { storageUsage } from "../settings/storageApi";
import {
  conversationClearAll,
  conversationDelete,
  conversationGetMeta,
  conversationList,
  conversationResume,
  type ClearResult,
  type ConversationListItem,
  type ConversationMeta,
  type ConversationPage,
  type ConversationQuery,
  type EndpointBrief,
  type ResumeOutcome,
} from "./api";

/** What the view calls. Injected, so tests need no Tauri. Rejections are the backend's `{ kind }` objects. */
export interface HistoryApi {
  list: (q: ConversationQuery) => Promise<ConversationPage>;
  resume: (id: string, endpointId?: string) => Promise<ResumeOutcome>;
  remove: (id: string) => Promise<{ removed: boolean }>;
  clearAll: () => Promise<ClearResult>;
  /** The summary of one stored conversation; its `deviceIds` say which devices it covered. */
  meta: (id: string) => Promise<ConversationMeta>;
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
  meta: conversationGetMeta,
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

/** How a timestamp is shown: today and yesterday by name, older days by month and day. */
export type WhenLabel =
  | { key: "history.today" | "history.yesterday"; time: string }
  | { key: "history.date"; date: string };

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

function dayNumber(d: Date): number {
  return Math.floor(new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() / 86_400_000);
}

/** Local time, so "today" is the person's today. An unparseable stamp gives `null`. */
export function whenLabel(iso: string, now: Date): WhenLabel | null {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) {
    return null;
  }
  const time = `${pad(at.getHours())}:${pad(at.getMinutes())}`;
  const days = dayNumber(now) - dayNumber(at);
  if (days === 0) {
    return { key: "history.today", time };
  }
  if (days === 1) {
    return { key: "history.yesterday", time };
  }
  return { key: "history.date", date: `${pad(at.getMonth() + 1)}-${pad(at.getDate())}` };
}

/** How many hues the list has: the six `--srx-tag-*` colours, checked on both themes. */
export const HUE_COUNT = 6;

/**
 * The hue of a device in the list, 0 to 5. The same device gets the same hue in every
 * row and every session, so a person finds "their" device's conversations by colour.
 * FNV-1a over the lower-cased id: no state, no table to keep in step with the devices.
 */
export function hueOf(deviceId: string): number {
  let hash = 0x811c9dc5;
  for (const ch of deviceId.toLowerCase()) {
    hash = Math.imul(hash ^ (ch.codePointAt(0) ?? 0), 0x01000193) >>> 0;
  }
  return hash % HUE_COUNT;
}

/** The first device id of a row and how many more it touched. */
export function deviceChip(
  item: ConversationListItem,
  nameOf: (id: string) => string | null,
  deleted: string,
): { label: string; more: number } | null {
  const first = item.deviceIds[0];
  if (first === undefined) {
    return null;
  }
  return { label: nameOf(first) ?? deleted, more: item.deviceIds.length - 1 };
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
          setItems((old) => (append ? [...old, ...page.items] : page.items));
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
