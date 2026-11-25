import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

/** Seconds a block has been growing, counted in the window; stops when it stops growing. */
function useElapsed(growing: boolean): number | null {
  const startedAt = useRef<number | null>(growing ? Date.now() : null);
  const [seconds, setSeconds] = useState<number | null>(null);
  useEffect(() => {
    if (!growing) {
      return;
    }
    startedAt.current ??= Date.now();
    const tick = () => setSeconds(Math.floor((Date.now() - (startedAt.current ?? Date.now())) / 1000));
    const id = setInterval(tick, 1000);
    return () => {
      clearInterval(id);
      tick();
    };
  }, [growing]);
  return seconds;
}

export interface ThinkingBlockProps {
  summary: string;
  /** The model is still writing it. */
  growing: boolean;
}

/**
 * The model thinking, folded by default (DESIGN.md 3.6.1). The text is model
 * output: it goes in as plain text and is never read as Markdown or markup
 * (RL-15). It takes no part in any decision (RL-04). An endpoint that sends no
 * thinking text gets the label alone, with nothing to unfold.
 */
export function ThinkingBlock({ summary, growing }: ThinkingBlockProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const seconds = useElapsed(growing);
  const label =
    seconds !== null && seconds >= 1
      ? t(growing ? "ai.think.runningFor" : "ai.think.doneFor", { seconds })
      : t(growing ? "ai.think.running" : "ai.think.done");
  const cls = `srx-ai__think${growing ? " srx-ai__think--live" : ""}`;
  if (summary.trim() === "") {
    return (
      <div className={cls}>
        <span className="srx-ai__think-label">{label}</span>
      </div>
    );
  }
  return (
    <div className={cls}>
      {/* Figure 15: an arrow and "Thought" only. The first line of the text used to
          sit beside it, which made every folded block a line of grey model text. */}
      <button type="button" className="srx-ai__think-toggle" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <span className={open ? "srx-ai__think-chev srx-ai__think-chev--open" : "srx-ai__think-chev"}>
          <Icon name="stepChevron" size={12} />
        </span>
        <span className="srx-ai__think-label">{label}</span>
      </button>
      {open && <div className="srx-ai__think-body">{summary}</div>}
    </div>
  );
}
