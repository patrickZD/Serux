/**
 * The timeline tab (DESIGN.md 3.1.21, T172, AC-214, AC-215).
 * A virtual-scroll list of session events: FAE input, AI actions, device output and system
 * events. No new dependencies: the list is a fixed-height window over positioned rows.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Filter, Source, TimelineRow } from "./api";
import { onAppended, timelineClose, timelineOpen, timelinePage } from "./api";
import { Icon } from "../theme/Icon";

import "./timeline.css";

const PAGE_SIZE = 200;

/** Short model label from the full model id: "claude-3-opus" -> "Opus". */
function shortModelLabel(id: string): string {
  const lower = id.toLowerCase();
  if (lower.includes("opus")) return "Opus";
  if (lower.includes("sonnet")) return "Sonnet";
  if (lower.includes("haiku")) return "Haiku";
  if (lower.includes("fable")) return "Fable";
  if (lower.includes("gpt")) return "GPT";
  if (lower.includes("o1") || lower.includes("o3") || lower.includes("o4")) return "OpenAI";
  if (lower.includes("deepseek")) return "DS";
  // Fallback: capitalize the last segment after a dash or slash.
  const last = id.split(/[-/]/).pop() ?? id;
  return last.charAt(0).toUpperCase() + last.slice(1);
}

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
}

interface State {
  rows: TimelineRow[];
  /** Time of the row just before `rows`, kept only to place the day marker; `null` at the top. */
  leadMs: number | null;
  matched: number;
  total: number;
  indexing: boolean;
  unreadable: number;
  connections: string[];
  error: string | null;
}

const EMPTY: State = {
  rows: [],
  leadMs: null,
  matched: 0,
  total: 0,
  indexing: false,
  unreadable: 0,
  connections: [],
  error: null,
};

/** Filter chip: toggles one value in a multi-select set. */
function Chip({
  label,
  active,
  color,
  onClick,
}: {
  label: string;
  active: boolean;
  color?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`srx-tl__chip${active ? " srx-tl__chip--on" : ""}`}
      aria-pressed={active}
      onClick={onClick}
    >
      {color !== undefined && <span className="srx-tl__dot" style={{ backgroundColor: color }} />}
      {label}
    </button>
  );
}

const SOURCE_COLORS: Record<Source, string> = {
  input: "var(--srx-fae)",
  action: "var(--srx-ai)",
  output: "var(--srx-device)",
  system: "var(--srx-system)",
};

const SOURCE_KEYS: Source[] = ["input", "action", "output", "system"];

function sourceLabel(t: (k: string) => string, s: Source): string {
  return t(`tl.source.${s}`);
}

/** Format milliseconds as HH:MM:SS.mmm (prototype figure 18 uses ms precision). */
function timeOf(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
}

/** Local calendar day, used for the day marker on the first row of each day. */
function dateOf(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function TimelineView({ sessionName, onJumpConversation, onJumpTerminal }: TimelineViewProps) {
  const { t } = useTranslation();
  const [state, setState] = useState<State>(EMPTY);
  const [selConnections, setSelConnections] = useState<Set<string>>(new Set());
  const [selSources, setSelSources] = useState<Set<Source>>(new Set(SOURCE_KEYS));
  const [query, setQuery] = useState("");
  const [scrollTop, setScrollTop] = useState(0);
  // The i18n key of why the last jump to a conversation did not work, if it did not.
  const [jumpNotice, setJumpNotice] = useState<string | null>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const mounted = useRef(true);
  // Track which output rows are expanded.
  const [expanded, setExpanded] = useState<Set<number>>(new Set());

  const filter = useMemo<Filter>(() => {
    const f: Filter = {};
    if (selConnections.size > 0 && selConnections.size < state.connections.length) {
      f.connections = [...selConnections];
    }
    if (selSources.size > 0 && selSources.size < SOURCE_KEYS.length) {
      f.sources = [...selSources];
    }
    if (query.trim() !== "") {
      f.query = query.trim();
    }
    return f;
  }, [selConnections, selSources, query, state.connections.length]);

  // Open the timeline when the session changes.
  useEffect(() => {
    mounted.current = true;
    if (sessionName === null) {
      setState(EMPTY);
      return;
    }
    const name = sessionName;
    timelineOpen(name)
      .then((opened) => {
        if (!mounted.current) return;
        setState((s) => ({ ...s, connections: opened.connections, total: opened.total, indexing: opened.indexing, error: null }));
      })
      .catch(() => mounted.current && setState((s) => ({ ...s, error: "unreadable" })));

    const unsub = onAppended((p) => {
      if (p.sessionName === name && mounted.current) {
        setState((s) => ({ ...s, total: p.total, indexing: false }));
      }
    });

    return () => {
      mounted.current = false;
      void timelineClose(name);
      void unsub.then((u) => u());
    };
  }, [sessionName]);

  // Fetch a page when filter or total changes.
  useEffect(() => {
    if (sessionName === null) return;
    let live = true;
    timelinePage(sessionName, 0, PAGE_SIZE, filter)
      .then((page) => {
        if (!live) return;
        setState((s) => ({
          ...s,
          rows: page.rows,
          leadMs: null,
          matched: page.matched,
          total: page.total,
          indexing: page.indexing,
          unreadable: page.unreadable,
          error: null,
        }));
      })
      .catch(() => undefined);
    return () => { live = false; };
  }, [sessionName, filter, state.total]);

  const toggleConnection = useCallback((id: string) => {
    setSelConnections((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const toggleSource = useCallback((src: Source) => {
    setSelSources((s) => {
      const next = new Set(s);
      if (next.has(src)) next.delete(src);
      else next.add(src);
      return next;
    });
  }, []);

  const jumpChat = useCallback(
    async (id: string, connection: string) => {
      setJumpNotice(null);
      const result = await onJumpConversation?.(id, connection);
      if (!mounted.current) return;
      if (typeof result === "string") {
        setJumpNotice(result);
      } else if (result === false) {
        setJumpNotice("tl.noConversation");
      }
    },
    [onJumpConversation],
  );

  const onScroll = useCallback(() => {
    if (viewport.current !== null) {
      setScrollTop(viewport.current.scrollTop);
    }
  }, []);

  const toggleExpand = useCallback((idx: number) => {
    setExpanded((s) => {
      const next = new Set(s);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      return next;
    });
  }, []);

  if (sessionName === null) {
    return <div className="srx-tl__empty">{t("tl.noSession")}</div>;
  }
  if (state.error !== null) {
    return <div className="srx-tl__empty">{t("tl.error")}</div>;
  }

  // Group rows by day for sticky day headers.
  const groups: { day: string; rows: { row: TimelineRow; idx: number }[] }[] = [];
  let lastDay = "";
  for (let i = 0; i < state.rows.length; i++) {
    const row = state.rows[i]!;
    const day = dateOf(row.ms);
    if (day !== lastDay) {
      groups.push({ day, rows: [] });
      lastDay = day;
    }
    groups[groups.length - 1]!.rows.push({ row, idx: i });
  }

  return (
    <div className="srx-tl">
      <div className="srx-tl__filters">
        {state.connections.map((c) => (
          <Chip key={c} label={c} active={selConnections.size === 0 || selConnections.has(c)} onClick={() => toggleConnection(c)} />
        ))}
        <span className="srx-tl__sep" />
        {SOURCE_KEYS.map((s) => (
          <Chip key={s} label={sourceLabel(t, s)} active={selSources.has(s)} color={SOURCE_COLORS[s]} onClick={() => toggleSource(s)} />
        ))}
        <input
          type="search"
          className="srx-tl__search"
          placeholder={t("tl.search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label={t("tl.search")}
        />
      </div>
      <div className="srx-tl__list" ref={viewport} onScroll={onScroll}>
        {groups.map((group) => (
          <div key={group.day}>
            <div className="srx-tl__day">{group.day}</div>
            {group.rows.map(({ row, idx }) => (
              <TimelineRowView
                key={`${row.ms}-${idx}`}
                row={row}
                expanded={expanded.has(idx)}
                onToggleExpand={() => toggleExpand(idx)}
                onJumpConversation={onJumpConversation === undefined ? undefined : jumpChat}
                onJumpTerminal={onJumpTerminal}
              />
            ))}
          </div>
        ))}
      </div>
      <div className="srx-tl__footer">
        <span>{t("tl.showing", { shown: state.rows.length, total: state.matched })}</span>
        {state.unreadable > 0 && <span className="srx-tl__warn">{t("tl.unreadable", { count: state.unreadable })}</span>}
        {state.indexing && <span className="srx-tl__indexing">{t("tl.indexing")}</span>}
        {jumpNotice !== null && (
          <span className="srx-tl__warn" role="status">
            {t(jumpNotice)}
          </span>
        )}
      </div>
    </div>
  );
}

function TimelineRowView({
  row,
  expanded,
  onToggleExpand,
  onJumpConversation,
  onJumpTerminal,
}: {
  row: TimelineRow;
  expanded: boolean;
  onToggleExpand: () => void;
  onJumpConversation?: (id: string, connection: string) => void;
  onJumpTerminal?: (connection: string, text: string) => void;
}) {
  const { t } = useTranslation();
  const cls = `srx-tl__row srx-tl__row--${row.source}`;
  const time = timeOf(row.ms);
  const canJumpTerminal = (row.source === "input" || row.source === "output") && row.connection !== "" && onJumpTerminal !== undefined;
  const canJumpChat = row.source === "action" && row.action?.conversationId != null && onJumpConversation !== undefined;
  const hasDetail = row.source === "output" && row.lines > 1 && row.detail !== "";

  return (
    <div className={cls} role="row">
      {/* Column 1: timestamp */}
      <span className="srx-tl__time">{time}</span>
      {/* Column 2: rail with colored dot */}
      <span className="srx-tl__rail"><b /></span>
      {/* Column 3: main content */}
      <div className="srx-tl__main">
        <div className="srx-tl__hd">
          <span className="srx-tl__src">
            {row.source === "action" && row.action?.model
              ? `${t("tl.source.action")} · ${shortModelLabel(row.action.model)}`
              : `${t(`tl.source.${row.source}`)}${row.connection ? ` · ${row.connection}` : ""}`}
          </span>
          <span className="srx-tl__text" title={row.detail}>
            {row.secret ? t("tl.secret") : row.text}
          </span>
          {row.action !== null && (
            <>
              <span className={`srx-tl__risk srx-tl__risk--${row.action.risk.toLowerCase()}`}>{row.action.risk}</span>
              <span className="srx-tl__verdict">{row.action.verdict}</span>
              {row.action.status !== "" && <span className="srx-tl__status">{row.action.status}</span>}
              {row.action.exitCode !== null && <span className="srx-tl__exit">{t("ai.timeline.exit", { code: row.action.exitCode })}</span>}
              {row.action.durationMs !== null && (
                <span className="srx-tl__dur">{t("ai.timeline.seconds", { value: (row.action.durationMs / 1000).toFixed(1) })}</span>
              )}
            </>
          )}
          {row.lines > 1 && !expanded && <span className="srx-tl__lines">{t("tl.lines", { count: row.lines })}</span>}
          <span className="srx-tl__acts">
            {canJumpTerminal && (
              <button type="button" className="srx-tl__act" onClick={() => onJumpTerminal!(row.connection, row.text)} title={t("ai.timeline.jumpTerminal")}>
                <Icon name="terminal" size={12} />
              </button>
            )}
            {canJumpChat && (
              <button type="button" className="srx-tl__act" onClick={() => onJumpConversation!(row.action!.conversationId!, row.connection)} title={t("ai.timeline.jumpChat")}>
                <Icon name="toChat" size={12} />
              </button>
            )}
            {row.source === "action" && row.text !== "" && (
              <button
                type="button"
                className="srx-tl__act"
                onClick={() => navigator.clipboard.writeText(row.text).catch(() => undefined)}
                title={t("ai.timeline.copy")}
              >
                <Icon name="copy" size={12} />
              </button>
            )}
          </span>
        </div>
        {hasDetail && (
          expanded ? (
            <>
              <pre className="srx-tl__out">{row.detail}</pre>
              <button type="button" className="srx-tl__fold" onClick={onToggleExpand}>{t("tl.fold")}</button>
            </>
          ) : (
            <button type="button" className="srx-tl__fold" onClick={onToggleExpand}>
              {t("tl.lines", { count: row.lines })} ▸
            </button>
          )
        )}
      </div>
    </div>
  );
}
