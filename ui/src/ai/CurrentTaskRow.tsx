import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { LEVELS } from "./approval";
import type { CurrentTask } from "./currentTask";

/** `m:ss`, the way a running timer reads. */
function clock(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

/**
 * Seconds since the row appeared. The row is mounted for one turn only, so the window counts
 * from there; the backend sends no time for this (DESIGN.md 3.6.4).
 */
function useElapsed(): number {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const started = Date.now();
    const id = setInterval(() => setSeconds(Math.floor((Date.now() - started) / 1000)), 1000);
    return () => clearInterval(id);
  }, []);
  return seconds;
}

/**
 * The row above the box while a turn runs (DESIGN.md 3.6.4, AC-207). The command is text
 * (RL-15). `onStop` is the same stop as the button under the box and Esc (RL-05).
 */
export function CurrentTaskRow({
  task,
  target,
  onStop,
  children,
}: {
  task: CurrentTask;
  /** The tab the action runs on; shown only while an action is in flight. */
  target: string | null;
  onStop: () => void;
  /** The task timeline; the row then has a toggle that opens it. */
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const elapsed = useElapsed();
  const [open, setOpen] = useState(false);
  const action = task.action;
  const level = action?.risk == null ? null : (LEVELS as readonly string[]).includes(action.risk) ? action.risk : "U";
  return (
    <section className="srx-ai__task" role="region" aria-label={t("ai.currentTask.title")}>
      <div className="srx-ai__task-row">
      {children !== undefined && (
        <button
          type="button"
          className="srx-ai__task-toggle"
          aria-expanded={open}
          aria-label={t("ai.timeline.title")}
          onClick={() => setOpen((was) => !was)}
        />
      )}
      {task.skill !== null && <span className="srx-ai__task-skill">{task.skill}</span>}
      {action !== null && (
        <>
          <code className="srx-ai__task-cmd" title={action.command}>
            {action.command}
          </code>
          {target !== null && <span className="srx-ai__task-target">{target}</span>}
          {level !== null && (
            <span className="srx-ai__task-risk" data-risk={level} title={t(`ai.approval.level.${level}`)}>
              {level}
            </span>
          )}
        </>
      )}
      <span className="srx-ai__task-time" role="timer">
        {clock(elapsed)}
      </span>
      <button type="button" className="srx-ai__task-stop" aria-label={t("ai.currentTask.stop")} onClick={onStop}>
        <Icon name="stop" size={11} />
        {t("ai.stop")}
      </button>
      </div>
      {open && children}
    </section>
  );
}
