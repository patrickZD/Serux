import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { MAX_SELECTION_ROWS } from "./references";
import type { MentionOption, MentionView } from "./useMention";

/** The DOM id of one option, so the box can point at it with `aria-activedescendant`. */
export function mentionOptionId(prefix: string, option: MentionOption): string {
  return `${prefix}-at-${option.id}`;
}

function Failure({ reason }: { reason: string | null }) {
  const { t } = useTranslation();
  if (reason === null) {
    return null;
  }
  return (
    <p role="alert" className="srx-ai__error">
      {t(`ai.mention.${reason === "too_long" ? "tooLong" : reason === "bad_time" ? "badTime" : reason === "link_failed" ? "linkFailed" : reason}`, {
        max: MAX_SELECTION_ROWS,
      })}
    </p>
  );
}

function TimeForm({
  busy,
  error,
  onQuote,
  onClose,
}: {
  busy: boolean;
  error: string | null;
  onQuote: (from: string, to: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      e.preventDefault();
      onQuote(from, to);
    }
  };
  return (
    <div role="group" aria-label={t("ai.mention.label")} className="srx-ai__slash srx-ai__mention" onKeyDown={onKeyDown}>
      <label className="srx-ai__mentionfield">
        <span>{t("ai.mention.from")}</span>
        <input type="datetime-local" step={1} autoFocus value={from} onChange={(e) => setFrom(e.target.value)} />
      </label>
      <label className="srx-ai__mentionfield">
        <span>{t("ai.mention.to")}</span>
        <input type="datetime-local" step={1} value={to} onChange={(e) => setTo(e.target.value)} />
      </label>
      <p className="srx-ai__hint">{t("ai.mention.timeHint")}</p>
      <Failure reason={error} />
      <button type="button" className="srx-ai__act" disabled={busy} onClick={() => onQuote(from, to)}>
        {t("ai.mention.quote")}
      </button>
    </div>
  );
}

function OptionLabel({ option, max }: { option: MentionOption; max: number }) {
  const { t } = useTranslation();
  if (option.kind === "connection") {
    const name = option.name ?? option.id;
    if (option.closed === true) {
      return <span>{t("ai.mention.closed", { name })}</span>;
    }
    return <span>{option.linked === true ? t("ai.mention.linkedMark", { name }) : name}</span>;
  }
  if (option.kind === "link") {
    return <span>{option.disabled === true ? t("ai.mention.linkFull", { max }) : t("ai.mention.link")}</span>;
  }
  if (option.kind === "unlink") {
    return <span>{t("ai.mention.unlink")}</span>;
  }
  return <span>{option.kind === "recent" ? t("ai.mention.last", { n: option.lines }) : t("ai.mention.range")}</span>;
}

/**
 * The `@` menu above the box. Focus stays in the box, which names the highlighted
 * option with `aria-activedescendant`; a click picks like Enter. Only the time
 * form takes the focus, since it has fields to fill.
 */
export function MentionMenu(props: {
  idPrefix: string;
  view: MentionView;
  /** The most links a chat may hold, for the label of a full "link" row. */
  maxLinked?: number;
  onPick: (option: MentionOption) => void;
  onQuote: (from: string, to: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const { view } = props;
  if (view.kind === "closed") {
    return null;
  }
  if (view.kind === "note") {
    return (
      <p role="status" className="srx-ai__slash srx-ai__mentionnote">
        {view.note === "loading" ? "" : t(`ai.mention.${view.note}`)}
      </p>
    );
  }
  if (view.kind === "time") {
    return <TimeForm busy={view.busy} error={view.error} onQuote={props.onQuote} onClose={props.onClose} />;
  }
  return (
    <div className="srx-ai__mention">
      <div id={`${props.idPrefix}-list`} role="listbox" aria-label={t("ai.mention.label")} className="srx-ai__slash">
        {view.options.map((o, i) => (
          <div
            key={o.id}
            id={mentionOptionId(props.idPrefix, o)}
            role="option"
            aria-selected={i === view.active}
            aria-disabled={o.disabled === true ? true : undefined}
            className={i === view.active ? "srx-ai__slashitem srx-ai__slashitem--on" : "srx-ai__slashitem"}
            // The box keeps the focus: a press on an option must not take it.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => props.onPick(o)}
          >
            <OptionLabel option={o} max={props.maxLinked ?? 4} />
          </div>
        ))}
      </div>
      <Failure reason={view.error} />
    </div>
  );
}
