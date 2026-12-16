/**
 * The timeline panel (DESIGN.md 3.1.21, T172, AC-214, AC-215).
 * A windowed list of session events: FAE input, AI actions, device output and system events.
 * Rows have a fixed height and pages are fetched as the scroll position needs them; no new
 * dependencies.
 */

import { useCallback, useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { Filter, Source } from "./api";
import { onAppended, timelineClose, timelineOpen } from "./api";
import { SOURCE_KEYS, TimelineFilters } from "./TimelineFilters";
import { TimelineList } from "./TimelineList";
import { useTimelinePages } from "./useTimelinePages";

import "./timeline.css";

/** What a jump to a conversation says: `false`, an i18n key of the reason, or nothing to say. */
export type JumpResult = boolean | string | void;

export interface TimelineViewProps {
  sessionName: string | null;
  /**
   * Go to the conversation of an action. `false` means it was not found; a string is the i18n key
   * of the reason it could not be opened; anything else means it was shown.
   */
  onJumpConversation?: (conversationId: string, connection: string) => JumpResult | Promise<JumpResult>;
  /** Jump to a terminal position by connection and text. */
  onJumpTerminal?: (connection: string, text: string) => void;
  /**
   * The connection whose rows the panel shows. When given the connection chips are not drawn:
   * the scope is fixed, not a filter.
   */
  connection?: string;
  /** Only the AI actions of this conversation are listed; the other sources are unaffected. */
  conversation?: string | null;
  /** The heading: which device and conversation this is. The panel has a header when given. */
  title?: string;
  /** Closes the panel; adds the close button and the Esc key. */
  onClose?: () => void;
}

/** Opens the session on the backend and follows its appended rows. */
function useSession(sessionName: string | null) {
  const [connections, setConnections] = useState<string[]>([]);
  const [appended, setAppended] = useState(0);
  const [error, setError] = useState(false);
  useEffect(() => {
    setError(false);
    if (sessionName === null) return;
    let live = true;
    timelineOpen(sessionName)
      .then((opened) => live && setConnections(opened.connections))
      .catch(() => live && setError(true));
    const unsub = onAppended((p) => {
      if (p.sessionName === sessionName && live) setAppended((n) => n + 1);
    });
    return () => {
      live = false;
      void timelineClose(sessionName);
      void unsub.then((u) => u());
    };
  }, [sessionName]);
  return { connections, appended, error };
}

function toggled<T>(set: ReadonlySet<T>, value: T): Set<T> {
  const next = new Set(set);
  if (next.has(value)) next.delete(value);
  else next.add(value);
  return next;
}

function useFilter(p: TimelineViewProps, connections: string[]) {
  const [selConnections, setSelConnections] = useState<ReadonlySet<string>>(new Set());
  const [selSources, setSelSources] = useState<ReadonlySet<Source>>(new Set(SOURCE_KEYS));
  const [query, setQuery] = useState("");
  const { connection, conversation } = p;
  const filter = useMemo<Filter>(() => {
    const f: Filter = {};
    if (connection !== undefined) f.connections = [connection];
    else if (selConnections.size > 0 && selConnections.size < connections.length) f.connections = [...selConnections];
    if (conversation != null) f.conversation = conversation;
    if (selSources.size > 0 && selSources.size < SOURCE_KEYS.length) f.sources = [...selSources];
    if (query.trim() !== "") f.query = query.trim();
    return f;
  }, [connection, conversation, selConnections, selSources, query, connections.length]);
  return { filter, selConnections, selSources, query, setSelConnections, setSelSources, setQuery };
}

function PanelHead({ title, onClose }: { title: string; onClose?: () => void }) {
  const { t } = useTranslation();
  return (
    <header className="srx-tl__head">
      <Icon name="timeline" size={14} />
      <h2 className="srx-tl__title">{title}</h2>
      {onClose !== undefined && (
        <button type="button" className="srx-tl__close" title={t("app.close")} aria-label={t("app.close")} onClick={onClose}>
          <Icon name="close" size={14} />
        </button>
      )}
    </header>
  );
}

export function TimelineView(props: TimelineViewProps) {
  const { sessionName, onJumpConversation, onJumpTerminal, connection, title, onClose } = props;
  const { t } = useTranslation();
  const session = useSession(sessionName);
  const f = useFilter(props, session.connections);
  const pages = useTimelinePages(sessionName, f.filter, session.appended);
  const [jumpNotice, setJumpNotice] = useState<string | null>(null);
  // Expanded rows are remembered by `rowKey`, never by position.
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const jumpChat = useCallback(
    async (id: string, conn: string) => {
      setJumpNotice(null);
      const result = await onJumpConversation?.(id, conn);
      if (typeof result === "string") setJumpNotice(result);
      else if (result === false) setJumpNotice("tl.noConversation");
    },
    [onJumpConversation],
  );
  const onEscape = onClose === undefined ? undefined : (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    }
  };
  const head = title === undefined ? null : <PanelHead title={title} onClose={onClose} />;
  // The header stays when there is nothing to list, so the panel can still be closed.
  if (sessionName === null || session.error) {
    return (
      <section className="srx-tl" aria-label={title} onKeyDown={onEscape}>
        {head}
        <div className="srx-tl__empty">{t(sessionName === null ? "tl.noSession" : "tl.error")}</div>
      </section>
    );
  }
  return (
    <section className="srx-tl" aria-label={title} onKeyDown={onEscape}>
      {head}
      <TimelineFilters
        connections={connection === undefined ? session.connections : null}
        selConnections={f.selConnections}
        selSources={f.selSources}
        query={f.query}
        onConnection={(id) => f.setSelConnections((s) => toggled(s, id))}
        onSource={(s) => f.setSelSources((set) => toggled(set, s))}
        onQuery={f.setQuery}
      />
      <TimelineList
        pages={pages}
        expanded={expanded}
        onToggle={(key) => setExpanded((s) => toggled(s, key))}
        onJumpConversation={onJumpConversation === undefined ? undefined : (id, conn) => void jumpChat(id, conn)}
        onJumpTerminal={onJumpTerminal}
      />
      <div className="srx-tl__footer">
        <span>{t("tl.showing", { shown: pages.rows.size, total: pages.matched })}</span>
        {pages.unreadable > 0 && <span className="srx-tl__warn">{t("tl.unreadable", { count: pages.unreadable })}</span>}
        {pages.indexing && <span className="srx-tl__indexing">{t("tl.indexing")}</span>}
        {jumpNotice !== null && <span className="srx-tl__warn" role="status">{t(jumpNotice)}</span>}
      </div>
    </section>
  );
}
