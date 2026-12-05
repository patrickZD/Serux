import { useTranslation } from "react-i18next";

import type { Timeline, TimelineRow } from "./taskTimeline";

/** `12 ms` is `0.01 s`: the time of a step in seconds, two places. */
function seconds(ms: number): string {
  return (ms / 1000).toFixed(2);
}

function ActionLine({ row }: { row: Extract<TimelineRow, { kind: "action" }> }) {
  const { t } = useTranslation();
  return (
    <>
      <code className="srx-ai__tl-cmd" title={row.command}>
        {row.command === "" ? t("ai.action.login") : row.command}
      </code>
      {row.risk !== null && <span className="srx-ai__tl-risk">{row.risk}</span>}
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

function RowText({ row }: { row: TimelineRow }) {
  const { t } = useTranslation();
  switch (row.kind) {
    case "action":
      return <ActionLine row={row} />;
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

/**
 * The expanded task timeline (DESIGN.md 3.6.4, AC-208): one summary per event, never an output.
 * Commands are text (RL-15). The jumps are optional: the panel gives them only where they work.
 */
export function TaskTimelineList({
  timeline,
  onJumpChat,
  onJumpTerminal,
  onCopy,
}: {
  timeline: Timeline;
  onJumpChat: (itemId: number) => void;
  /** Gets the command; shown only on an action that has one. */
  onJumpTerminal?: (command: string) => void;
  onCopy?: (command: string) => void;
}) {
  const { t } = useTranslation();
  const title =
    timeline.skills.length === 0
      ? t("ai.timeline.title")
      : t("ai.timeline.titleWith", { skills: timeline.skills.join(", ") });
  return (
    <div className="srx-ai__tl">
      <div className="srx-ai__tl-hd">{title}</div>
      <ul className="srx-ai__tl-list" aria-label={title}>
        {timeline.rows.map((row, i) => {
          const command = row.kind === "action" && row.command !== "" ? row.command : null;
          return (
            <li key={`${row.itemId}-${i}`} className="srx-ai__tl-row" data-kind={row.kind}>
              <RowText row={row} />
              <span className="srx-ai__tl-acts">
                {command !== null && onCopy !== undefined && (
                  <button type="button" onClick={() => onCopy(command)}>
                    {t("ai.timeline.copy")}
                  </button>
                )}
                <button type="button" onClick={() => onJumpChat(row.itemId)}>
                  {t("ai.timeline.jumpChat")}
                </button>
                {command !== null && onJumpTerminal !== undefined && (
                  <button type="button" onClick={() => onJumpTerminal(command)}>
                    {t("ai.timeline.jumpTerminal")}
                  </button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
