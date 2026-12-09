import { useTranslation } from "react-i18next";

import type { Timeline, TimelineRow } from "./taskTimeline";

/** `12 ms` is `0.01 s`: the time of a step in seconds, two places. */
function seconds(ms: number): string {
  return (ms / 1000).toFixed(2);
}

function ActionLine({ row, nameOf }: { row: Extract<TimelineRow, { kind: "action" }>; nameOf?: (id: string) => string | null }) {
  const { t } = useTranslation();
  return (
    <>
      <code className="srx-ai__tl-cmd" title={row.command}>
        {row.command === "" ? t("ai.action.login") : row.command}
      </code>
      {row.connection !== null && <span className="srx-ai__tl-target">{nameOf?.(row.connection) ?? row.connection}</span>}
      {row.risk !== null && <span className="srx-ai__tl-risk">{row.risk}</span>}
      {row.decision !== null && <span className="srx-ai__tl-decision">{row.decision}</span>}
      <span className="srx-ai__tl-state">{t(`ai.action.state.${row.state}`)}</span>
      {row.exitCode !== null && <span>{t("ai.timeline.exit", { code: row.exitCode })}</span>}
      {row.durationMs !== null && <span>{t("ai.timeline.seconds", { value: seconds(row.durationMs) })}</span>}
    </>
  );
}

function PersonRunLine({ row }: { row: Extract<TimelineRow, { kind: "person_run" }> }) {
  const { t } = useTranslation();
  return (
    <>
      <span>{t("ai.timeline.personRun")}</span>
      <code className="srx-ai__tl-cmd" title={row.command}>
        {row.command}
      </code>
      {row.exitCode !== null && <span>{t("ai.timeline.exit", { code: row.exitCode })}</span>}
      <span>{t("ai.timeline.seconds", { value: seconds(row.durationMs) })}</span>
    </>
  );
}

function RowText({ row, nameOf }: { row: TimelineRow; nameOf?: (id: string) => string | null }) {
  const { t } = useTranslation();
  switch (row.kind) {
    case "action":
      return <ActionLine row={row} nameOf={nameOf} />;
    case "person_run":
      return <PersonRunLine row={row} />;
    case "skill":
      return <span>{t("ai.timeline.skill", { name: row.name })}</span>;
    case "reference":
      return <span>{t(`ai.timeline.source.${row.source}`)}</span>;
    case "user_action":
      return <span>{t(`ai.timeline.userAction.${row.state}`)}</span>;
    case "question":
      return <span>{t(`ai.timeline.question.${row.state}`)}</span>;
  }
}

export interface TimelineActs {
  onJumpChat: (itemId: number) => void;
  /** Gets the command; shown only on a terminal action that has one. */
  onJumpTerminal?: (command: string) => void;
  /** Gets the call id; shown only on an SSH exec action, whose output is in the mirror bar. */
  onViewMirror?: (callId: string) => void;
  onCopy?: (command: string) => void;
  /** The tab name of a connection id, for the target of an action; the id is shown without it. */
  connectionName?: (id: string) => string | null;
}

function RowActs({ row, acts }: { row: TimelineRow; acts: TimelineActs }) {
  const { t } = useTranslation();
  const action = row.kind === "action" ? row : null;
  const command = action !== null && action.command !== "" ? action.command : null;
  // An exec action goes to the mirror bar where the tab has one; otherwise (serial) to the terminal.
  const mirror = action !== null && action.viaExec ? acts.onViewMirror : undefined;
  const terminal = mirror === undefined ? acts.onJumpTerminal : undefined;
  return (
    <span className="srx-ai__tl-acts">
      {command !== null && acts.onCopy !== undefined && (
        <button type="button" onClick={() => acts.onCopy?.(command)}>
          {t("ai.timeline.copy")}
        </button>
      )}
      <button type="button" onClick={() => acts.onJumpChat(row.itemId)}>
        {t("ai.timeline.jumpChat")}
      </button>
      {command !== null && terminal !== undefined && (
        <button type="button" onClick={() => terminal(command)}>
          {t("ai.timeline.jumpTerminal")}
        </button>
      )}
      {action !== null && mirror !== undefined && (
        <button type="button" onClick={() => mirror(action.callId)}>
          {t("ai.timeline.viewMirror")}
        </button>
      )}
    </span>
  );
}

/**
 * The expanded task timeline (DESIGN.md 3.6.4, AC-208): one summary per event, never an output.
 * Commands are text (RL-15). The jumps are optional: the panel gives them only where they work.
 * An SSH exec action has its output in the mirror bar, so it gets that button, not the terminal's.
 */
export function TaskTimelineList({ timeline, ...acts }: { timeline: Timeline } & TimelineActs) {
  const { t } = useTranslation();
  const title =
    timeline.skills.length === 0
      ? t("ai.timeline.title")
      : t("ai.timeline.titleWith", { skills: timeline.skills.join(", ") });
  return (
    <div className="srx-ai__tl">
      <div className="srx-ai__tl-hd">{title}</div>
      <ul className="srx-ai__tl-list" aria-label={title}>
        {timeline.rows.map((row, i) => (
          <li key={`${row.itemId}-${i}`} className="srx-ai__tl-row" data-kind={row.kind}>
            <RowText row={row} nameOf={acts.connectionName} />
            <RowActs row={row} acts={acts} />
          </li>
        ))}
      </ul>
    </div>
  );
}
