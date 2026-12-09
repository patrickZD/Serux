import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { TimelineRow } from "./api";
import { EXTRA_PX, ROW_PX } from "./windowing";

/** The key an expanded row is remembered by: stable across filters and paging. */
export function rowKey(row: TimelineRow): string {
  return `${row.ms}|${row.connection}|${row.source}`;
}

/** Short model label from the full model id: "claude-3-opus" -> "Opus". */
function shortModelLabel(id: string): string {
  const lower = id.toLowerCase();
  const known: [string, string][] = [
    ["opus", "Opus"], ["sonnet", "Sonnet"], ["haiku", "Haiku"], ["fable", "Fable"], ["gpt", "GPT"],
    ["o1", "OpenAI"], ["o3", "OpenAI"], ["o4", "OpenAI"], ["deepseek", "DS"],
  ];
  const hit = known.find(([word]) => lower.includes(word));
  if (hit !== undefined) return hit[1];
  const last = id.split(/[-/]/).pop() ?? id;
  return last.charAt(0).toUpperCase() + last.slice(1);
}

/** Format milliseconds as HH:MM:SS.mmm (prototype figure 18 uses ms precision). */
function timeOf(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
}

/** Local calendar day, shown on the first row of each day. */
export function dateOf(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function ActionMeta({ action }: { action: NonNullable<TimelineRow["action"]> }) {
  const { t } = useTranslation();
  return (
    <>
      <span className={`srx-tl__risk srx-tl__risk--${action.risk.toLowerCase()}`}>{action.risk}</span>
      <span className="srx-tl__verdict">{action.verdict}</span>
      {action.status !== "" && <span className="srx-tl__status">{action.status}</span>}
      {action.exitCode !== null && <span className="srx-tl__exit">{t("ai.timeline.exit", { code: action.exitCode })}</span>}
      {action.durationMs !== null && (
        <span className="srx-tl__dur">{t("ai.timeline.seconds", { value: (action.durationMs / 1000).toFixed(1) })}</span>
      )}
    </>
  );
}

function ActButton({ label, icon, onClick }: { label: string; icon: "terminal" | "toChat" | "copy"; onClick: () => void }) {
  return (
    <button type="button" className="srx-tl__act" title={label} onClick={onClick}>
      <Icon name={icon} size={12} />
      {label}
    </button>
  );
}

export interface RowViewProps {
  row: TimelineRow;
  /** The day to write on this row, when it is the first of its day. */
  day: string | null;
  expanded: boolean;
  onToggleExpand: () => void;
  onJumpConversation?: (conversationId: string, connection: string) => void;
  onJumpTerminal?: (connection: string, text: string) => void;
}

export function TimelineRowView({ row, day, expanded, onToggleExpand, onJumpConversation, onJumpTerminal }: RowViewProps) {
  const { t } = useTranslation();
  const canTerm = (row.source === "input" || row.source === "output") && row.connection !== "" && onJumpTerminal !== undefined;
  const canChat = row.source === "action" && row.action?.conversationId != null && onJumpConversation !== undefined;
  const hasDetail = row.source === "output" && row.lines > 1 && row.detail !== "";
  const label =
    row.source === "action" && row.action?.model
      ? `${t("tl.source.action")} · ${shortModelLabel(row.action.model)}`
      : `${t(`tl.source.${row.source}`)}${row.connection ? ` · ${row.connection}` : ""}`;
  return (
    <div className={`srx-tl__row srx-tl__row--${row.source}`} role="row" style={{ height: expanded ? ROW_PX + EXTRA_PX : ROW_PX }}>
      <span className="srx-tl__time">{timeOf(row.ms)}</span>
      <span className="srx-tl__rail"><b /></span>
      <div className="srx-tl__main">
        <div className="srx-tl__hd">
          {day !== null && <span className="srx-tl__daytag">{day}</span>}
          <span className="srx-tl__src">{label}</span>
          <span className="srx-tl__text" title={row.detail}>{row.secret ? t("tl.secret") : row.text}</span>
          {row.action !== null && <ActionMeta action={row.action} />}
          {hasDetail && !expanded && (
            <button type="button" className="srx-tl__fold" onClick={onToggleExpand}>{t("tl.lines", { count: row.lines })} ▸</button>
          )}
          <span className="srx-tl__acts">
            {canTerm && <ActButton label={t("ai.timeline.jumpTerminal")} icon="terminal" onClick={() => onJumpTerminal!(row.connection, row.text)} />}
            {canChat && <ActButton label={t("ai.timeline.jumpChat")} icon="toChat" onClick={() => onJumpConversation!(row.action!.conversationId!, row.connection)} />}
            {row.source === "action" && row.text !== "" && (
              <ActButton label={t("ai.timeline.copy")} icon="copy" onClick={() => void navigator.clipboard.writeText(row.text).catch(() => undefined)} />
            )}
          </span>
        </div>
        {hasDetail && expanded && (
          <>
            <pre className="srx-tl__out">{row.detail}</pre>
            <button type="button" className="srx-tl__fold" onClick={onToggleExpand}>{t("tl.fold")}</button>
          </>
        )}
      </div>
    </div>
  );
}
