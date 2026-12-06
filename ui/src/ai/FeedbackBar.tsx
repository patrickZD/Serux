import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";
import {
  NOTE_MAX,
  NO_CHOICE,
  TAGS,
  clampNote,
  showsReasons,
  toggleKeyStep,
  toggleResult,
  toggleTag,
  type Choice,
  type ResultState,
  type ReasonTag,
} from "./feedback";

// The row under a final answer (figure 5 `.feedback`, DESIGN.md 3.6.5): four results that exclude
// each other, an independent key-step flag, then reasons (for partial / not resolved) and a note.

type Chosen = Exclude<ResultState, "none">;

const RESULTS: ReadonlyArray<{ state: Chosen; icon: IconName; key: string }> = [
  { state: "resolved_full", icon: "check", key: "resolvedFull" },
  { state: "resolved_partial", icon: "minus", key: "resolvedPartial" },
  { state: "not_resolved", icon: "close", key: "notResolved" },
  { state: "off_topic", icon: "helpCircle", key: "offTopic" },
];

export interface FeedbackBarProps {
  /** What the backend holds for this answer; `undefined` when it has no rating. */
  choice: Choice | undefined;
  /** Stores a choice. Resolves `false` when it was not stored. */
  onChange: (next: Choice) => Promise<boolean>;
}

export function FeedbackBar({ choice, onChange }: FeedbackBarProps) {
  const { t } = useTranslation();
  const current = choice ?? NO_CHOICE;
  const [note, setNote] = useState(current.note);
  const [failed, setFailed] = useState(false);
  useEffect(() => setNote(current.note), [current.note]);

  const send = async (next: Choice) => {
    setFailed(false);
    if (!(await onChange(next))) {
      setFailed(true);
    }
  };
  // The note is stored when the person leaves the box or presses Enter, not on every key.
  const commitNote = () => {
    if (note !== current.note && (current.state !== "none" || current.keyStep)) {
      void send({ ...current, note });
    }
  };
  const hasResult = current.state !== "none";
  const reasons = showsReasons(current.state);
  return (
    <div className="srx-ai__fb" role="group" aria-label={t("ai.feedback.title")}>
      {RESULTS.map(({ state, icon, key }) => (
        <button
          key={state}
          type="button"
          className={`srx-ai__fbtn srx-ai__fbtn--${state}`}
          aria-pressed={current.state === state}
          aria-label={t(`ai.feedback.${key}`)}
          title={t(`ai.feedback.${key}`)}
          onClick={() => void send(toggleResult({ ...current, note }, state))}
        >
          <Icon name={icon} size={14} />
        </button>
      ))}
      <button
        type="button"
        className="srx-ai__fbtn srx-ai__fbtn--key_step"
        aria-pressed={current.keyStep}
        aria-label={t("ai.feedback.keyStep")}
        title={t("ai.feedback.keyStep")}
        onClick={() => void send(toggleKeyStep({ ...current, note }))}
      >
        <Icon name="flag" size={14} />
      </button>
      {(hasResult || current.keyStep) && (
        <>
          {reasons && (
            <>
              <span className="srx-ai__fb-br" />
              {TAGS.map((tag: ReasonTag) => (
                <button
                  key={tag}
                  type="button"
                  className="srx-ai__ftag"
                  aria-pressed={current.tags.includes(tag)}
                  onClick={() => void send(toggleTag({ ...current, note }, tag))}
                >
                  {t(`ai.feedback.tag.${tag}`)}
                </button>
              ))}
            </>
          )}
          <span className="srx-ai__fb-br" />
          <label className="srx-ai__fnote">
            <input
              type="text"
              value={note}
              maxLength={NOTE_MAX}
              placeholder={t("ai.feedback.notePlaceholder")}
              aria-label={t("ai.feedback.note")}
              onChange={(e) => setNote(clampNote(e.target.value))}
              onBlur={commitNote}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  commitNote();
                }
              }}
            />
            <span className="srx-ai__fcount">
              {Array.from(note).length}/{NOTE_MAX}
            </span>
          </label>
        </>
      )}
      {failed && (
        <span role="alert" className="srx-ai__fberr">
          {t("ai.feedback.failed")}
        </span>
      )}
    </div>
  );
}
