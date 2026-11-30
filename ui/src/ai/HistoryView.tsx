import "./history.css";

import { useEffect, useId, useMemo, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type {
  ConvKey,
  ConversationErrorKind,
  ConversationListItem,
  EndpointBrief,
  ResumeFailure,
  ResumeOutcome,
} from "./api";
import {
  DEFAULT_PAGE_SIZE,
  SEARCH_DEBOUNCE_MS,
  useHistoryList,
  type HistoryApi,
  type Scope,
} from "./history";
import { formatBytes } from "../settings/Storage";
import { ConfirmDialog, EndpointChoice, HistoryRow, type Fact } from "./HistoryParts";

export interface HistoryViewProps {
  api: HistoryApi;
  /** The device of the selected tab; `null` when there is no tab. */
  device: string | null;
  deviceName?: (id: string) => string | null;
  /** The key of the conversation shown: a resume goes into it (ADR-0062 B10). */
  convKey: ConvKey;
  /** A turn is running: resuming has to wait for it. */
  running: boolean;
  /** The open conversation, which cannot be deleted. */
  activeId: string | null;
  onResumed: (outcome: ResumeOutcome) => void;
  onClose: () => void;
  /** Text for the search box when the view opens (`/resume words`). */
  initialQuery?: string;
  pageSize?: number;
  now?: Date;
}

type Confirm = { kind: "delete"; item: ConversationListItem } | { kind: "clear" } | null;

/** The i18n key that explains why a resume failed. */
function resumeMessage(failure: ResumeFailure): string {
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

function asKind(reason: unknown): string {
  const kind = (reason as { kind?: unknown } | null)?.kind;
  return typeof kind === "string" ? kind : "failed";
}

/** The search text, debounced: the list is asked for only after a quiet moment. */
function useDebounced(value: string): string {
  const [out, setOut] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setOut(value), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [value]);
  return out;
}

/** What the view does with a row: resume, delete, clear. Each reports in `notice`. */
function useHistoryActions(props: HistoryViewProps, reload: () => void) {
  const { api, convKey, running, activeId, onResumed } = props;
  const [notice, setNotice] = useState<string | null>(null);
  const [notRemoved, setNotRemoved] = useState(0);
  const [confirm, setConfirm] = useState<Confirm>(null);
  const [picking, setPicking] = useState<{ id: string; endpoints: EndpointBrief[] } | null>(null);
  const [busy, setBusy] = useState(false);

  const resume = (id: string, endpointId?: string) => {
    setNotice(null);
    api
      .resume(convKey, id, endpointId)
      .then(onResumed)
      .catch(async (reason: unknown) => {
        const failure = reason as ResumeFailure;
        if (asKind(reason) === "endpoint_missing") {
          const endpoints = await api.endpoints().catch(() => []);
          setPicking({ id, endpoints });
          return;
        }
        setNotice(resumeMessage(failure));
      });
  };
  const open = (item: ConversationListItem) => {
    if (item.unreadable) {
      return;
    }
    if (running) {
      setNotice("history.busy");
      return;
    }
    resume(item.id);
  };
  const askDelete = (item: ConversationListItem) => {
    setNotice(null);
    if (item.id === activeId) {
      setNotice("history.inUse");
      return;
    }
    setConfirm({ kind: "delete", item });
  };
  const doDelete = (item: ConversationListItem) => {
    setBusy(true);
    api
      .remove(item.id)
      .then(reload)
      .catch((reason: unknown) => {
        const kind = asKind(reason) as ConversationErrorKind["kind"];
        if (kind === "not_found") {
          reload();
        } else {
          // The window refuses its own open conversation before asking, so this one is open elsewhere.
          setNotice(kind === "in_use" ? "history.openElsewhere" : "history.deleteFailed");
        }
      })
      .finally(() => {
        setBusy(false);
        setConfirm(null);
      });
  };
  const doClear = () => {
    setBusy(true);
    api
      .clearAll()
      .then((result) => {
        setNotRemoved(result.failed.length);
        reload();
      })
      .catch(() => setNotice("history.deleteFailed"))
      .finally(() => {
        setBusy(false);
        setConfirm(null);
      });
  };
  return { notice, notRemoved, confirm, setConfirm, picking, setPicking, busy, resume, open, askDelete, doDelete, doClear };
}

function stepSelection(items: ConversationListItem[], selectedId: string | null, by: number): string | null {
  if (items.length === 0) {
    return null;
  }
  const at = items.findIndex((i) => i.id === selectedId);
  const next = Math.min(items.length - 1, Math.max(0, (at < 0 ? 0 : at) + by));
  return items[next]?.id ?? null;
}

function Scopes({ scope, hasDevice, onChange }: { scope: Scope; hasDevice: boolean; onChange: (s: Scope) => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-hist__scope" role="radiogroup" aria-label={t("history.scopeLabel")}>
      {(["device", "all"] as const).map((s) => (
        <button
          key={s}
          type="button"
          role="radio"
          aria-checked={scope === s}
          disabled={s === "device" && !hasDevice}
          className={scope === s ? "srx-hist__seg srx-hist__seg--on" : "srx-hist__seg"}
          onClick={() => onChange(s)}
        >
          {t(`history.scope.${s}`)}
        </button>
      ))}
    </div>
  );
}

/**
 * The conversation history (DESIGN.md 4.9.13, mockup figure 12 right). It covers
 * the conversation area. Keys: Up and Down move, Enter resumes, Delete asks to
 * delete (only while the search box is empty, so it can still edit), Esc leaves.
 */
export function HistoryView(props: HistoryViewProps) {
  const { t } = useTranslation();
  const ids = useId();
  const [input, setInput] = useState(props.initialQuery ?? "");
  const [scope, setScope] = useState<Scope>(props.device === null ? "all" : "device");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const query = useDebounced(input.trim());
  const list = useHistoryList({
    api: props.api,
    device: scope === "device" && props.device !== null ? props.device : undefined,
    query,
    pageSize: props.pageSize ?? DEFAULT_PAGE_SIZE,
  });
  const act = useHistoryActions(props, list.reload);
  const now = useMemo(() => props.now ?? new Date(), [props.now]);
  const selected = list.items.find((i) => i.id === selectedId) ?? list.items[0] ?? null;
  const rowId = (id: string) => `${ids}-${id}`;
  const modal = act.confirm !== null || act.picking !== null;

  const onKeyDown = (e: KeyboardEvent) => {
    if (modal) {
      return;
    }
    if (e.key === "Escape") {
      props.onClose();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedId(stepSelection(list.items, selected?.id ?? null, e.key === "ArrowDown" ? 1 : -1));
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing && selected !== null) {
      e.preventDefault();
      act.open(selected);
    } else if (e.key === "Delete" && input === "" && selected !== null) {
      e.preventDefault();
      act.askDelete(selected);
    }
  };

  return (
    <div className="srx-hist" onKeyDown={onKeyDown}>
      <div className="srx-hist__head">
        <span className="srx-hist__heading">{t("history.title")}</span>
        <button type="button" className="srx-ai__icon" title={t("history.back")} aria-label={t("history.back")} onClick={props.onClose}>
          <Icon name="close" size={14} />
        </button>
      </div>
      <div className="srx-hist__search">
        <input
          type="search"
          autoFocus
          className="srx-hist__input"
          value={input}
          placeholder={t("history.search")}
          aria-label={t("history.search")}
          aria-controls={`${ids}-list`}
          aria-activedescendant={selected === null ? undefined : rowId(selected.id)}
          maxLength={200}
          onChange={(e) => setInput(e.target.value)}
        />
        <Scopes scope={scope} hasDevice={props.device !== null} onChange={setScope} />
      </div>
      <Notes list={list} query={query} notice={act.notice} notRemoved={act.notRemoved} />
      <div id={`${ids}-list`} role="listbox" aria-label={t("history.title")} className="srx-hist__list">
        {list.items.map((item) => (
          <HistoryRow
            key={item.id}
            id={rowId(item.id)}
            item={item}
            selected={item.id === selected?.id}
            now={now}
            deviceName={(id) => props.deviceName?.(id) ?? null}
            onOpen={() => {
              setSelectedId(item.id);
              act.open(item);
            }}
            onDelete={() => act.askDelete(item)}
          />
        ))}
        {list.hasMore && (
          <button type="button" className="srx-ai__act srx-hist__more" onClick={list.loadMore}>
            {t("history.loadMore")}
          </button>
        )}
      </div>
      <div className="srx-hist__foot">
        <span>{t("history.shown", { count: list.items.length })}</span>
        <button type="button" className="srx-hist__clear" onClick={() => act.setConfirm({ kind: "clear" })}>
          {t("history.clear")}
        </button>
      </div>
      <Dialogs act={act} api={props.api} onResume={(endpoint) => act.picking !== null && act.resume(act.picking.id, endpoint)} />
    </div>
  );
}

function Notes({
  list,
  query,
  notice,
  notRemoved,
}: {
  list: ReturnType<typeof useHistoryList>;
  query: string;
  notice: string | null;
  notRemoved: number;
}) {
  const { t } = useTranslation();
  const empty = list.loaded && !list.failed && list.items.length === 0;
  return (
    <div className="srx-hist__notes" aria-live="polite">
      {notice !== null && (
        <p role="alert" className="srx-ai__error">
          {t(notice)}
        </p>
      )}
      {notRemoved > 0 && <p className="srx-hist__note">{t("history.notRemoved", { count: notRemoved })}</p>}
      {list.failed && <p className="srx-ai__error">{t("history.failed")}</p>}
      {list.partial && <p className="srx-hist__note">{t("history.partial")}</p>}
      {empty && <p className="srx-hist__note">{t(query === "" ? "history.empty" : "history.noMatch")}</p>}
    </div>
  );
}

/** What clearing removes, read when the question opens; `null` while unknown or unreadable. */
function useClearFacts(api: HistoryApi, asking: boolean): Fact[] | null {
  const { t } = useTranslation();
  const [usage, setUsage] = useState<{ count: number; bytes: number } | null>(null);
  useEffect(() => {
    if (!asking) {
      setUsage(null);
      return;
    }
    let alive = true;
    api.usage().then(
      (u) => alive && setUsage(u),
      () => alive && setUsage(null),
    );
    return () => {
      alive = false;
    };
  }, [api, asking]);
  if (usage === null) {
    return null;
  }
  return [
    { label: t("history.factsCount"), value: String(usage.count) },
    { label: t("history.factsSize"), value: formatBytes(usage.bytes) },
  ];
}

function Dialogs({
  act,
  api,
  onResume,
}: {
  act: ReturnType<typeof useHistoryActions>;
  api: HistoryApi;
  onResume: (endpointId: string) => void;
}) {
  const { t } = useTranslation();
  const { confirm, picking } = act;
  const clearFacts = useClearFacts(api, confirm?.kind === "clear");
  return (
    <>
      {confirm?.kind === "delete" && (
        <ConfirmDialog
          title={t("history.deleteTitle")}
          subject={confirm.item.unreadable ? confirm.item.id : confirm.item.title || t("history.untitled")}
          note={t("history.deleteNote")}
          confirm={t("history.delete")}
          busy={act.busy}
          onConfirm={() => act.doDelete(confirm.item)}
          onCancel={() => act.setConfirm(null)}
        />
      )}
      {confirm?.kind === "clear" && (
        <ConfirmDialog
          title={t("history.clearTitle")}
          facts={clearFacts ?? undefined}
          note={t("history.keptNote")}
          confirm={t("history.clear")}
          busy={act.busy}
          onConfirm={act.doClear}
          onCancel={() => act.setConfirm(null)}
        />
      )}
      {picking !== null && (
        <EndpointChoice
          title={t("history.pickTitle")}
          body={t(picking.endpoints.length === 0 ? "history.pickNone" : "history.pickBody")}
          endpoints={picking.endpoints}
          onPick={(id) => {
            act.setPicking(null);
            onResume(id);
          }}
          onCancel={() => act.setPicking(null)}
        />
      )}
    </>
  );
}
