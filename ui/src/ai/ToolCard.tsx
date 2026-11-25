import { memo, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { WebAnswer } from "./api";
import { headAndTail } from "./headAndTail";
import { STEP_ICON, canOpen, isMuted, rowPhase, stepKind, stepLabel, stepMeta, type RowPhase, type ToolItem } from "./steps";
import { searchHits } from "./webTool";

/**
 * The question of a step that waits for the person (DESIGN.md 4.9.14), right
 * under its row. One sentence naming the service or the domain, and its buttons,
 * each its own `<button>`. After one is pressed they are off, so one answer is
 * sent once. No query and no address is shown.
 */
function StepAsk({ item, onAnswer }: { item: ToolItem; onAnswer: (callId: string, answer: WebAnswer) => void }) {
  const { t } = useTranslation();
  const [sent, setSent] = useState(false);
  const ask = item.ask;
  if (ask === undefined) {
    return null;
  }
  const answer = (value: WebAnswer) => {
    setSent(true);
    onAnswer(item.callId, value);
  };
  const first = ask.kind === "first_use";
  const question = first ? t("ai.web.ask.firstUse", { name: ask.subject }) : t("ai.web.ask.domain", { domain: ask.subject });
  const button = (value: WebAnswer, key: string, main = false) => (
    <button type="button" className={main ? "srx-ai__stp-btn srx-ai__stp-btn--main" : "srx-ai__stp-btn"} disabled={sent} onClick={() => answer(value)}>
      {t(key)}
    </button>
  );
  return (
    <div className="srx-ai__stp-ask" role="group" aria-label={question}>
      <p className="srx-ai__stp-q">{question}</p>
      <div className="srx-ai__stp-acts">
        {first ? button("allow", "ai.web.ask.allow", true) : button("allow_once", "ai.web.ask.once", true)}
        {!first && button("allow_domain", "ai.web.ask.always")}
        {button("deny", "ai.web.ask.deny")}
      </div>
    </div>
  );
}

/** What an open row shows: the results of a search, or what went back to the model, as text (RL-15). */
function StepBody({ item, id }: { item: ToolItem; id: string }) {
  const { t } = useTranslation();
  if (item.name === "web_search" && item.state === "done") {
    return (
      <ul id={id} className="srx-ai__stp-hits">
        {searchHits(item.result ?? "").map((hit, i) => (
          <li key={`${i}-${hit.host}`}>
            <span className="srx-ai__stp-host">{hit.host}</span> · {hit.title}
          </li>
        ))}
      </ul>
    );
  }
  const shown = headAndTail(item.result ?? "");
  return (
    <div id={id} className="srx-ai__stp-body">
      {shown.cut && <p className="srx-ai__hint">{t("ai.tool.longCut")}</p>}
      <pre>{shown.shown}</pre>
    </div>
  );
}

/** The parts of a row after its label: the figures, then a spinner and Stop, a tick, or the fold arrow. */
function RowEnd({ item, phase, open, onStop }: { item: ToolItem; phase: RowPhase; open: boolean; onStop?: () => void }) {
  const { t, i18n } = useTranslation();
  const meta = stepMeta(t, item, phase, i18n.language);
  return (
    <>
      <span className="srx-ai__stp-gap" />
      {meta !== null && <span className={`srx-ai__stp-mt srx-ai__stp-mt--${meta.tone}`}>{meta.text}</span>}
      {phase === "running" && <span className="srx-ai__stp-spin" aria-hidden="true" />}
      {phase === "running" && onStop !== undefined && (
        <button type="button" className="srx-ai__stp-stop" onClick={onStop}>
          {t("ai.step.stop")}
        </button>
      )}
      {phase === "done" && (
        <span className="srx-ai__stp-ok">
          <Icon name="stepCheck" size={12} />
        </span>
      )}
      {canOpen(item, phase) && (
        <span className={open ? "srx-ai__stp-chev srx-ai__stp-chev--open" : "srx-ai__stp-chev"}>
          <Icon name="stepChevron" size={12} />
        </span>
      )}
    </>
  );
}

export interface ToolCardProps {
  item: ToolItem;
  /** The turn is still going. A call left running when it ended was interrupted. */
  live: boolean;
  /** Ends the whole turn, as the Stop button under the box and `Esc` do (RL-05). */
  onStop?: () => void;
  onAnswerWeb?: (callId: string, answer: WebAnswer) => void;
  /** The name of a connection's tab, or null when it is not open. */
  connectionName?: (id: string) => string | null;
}

/**
 * One tool call as one step row (DESIGN.md 3.6.1, mockup figure 15, AC-127):
 * the kind's icon, what it reads, its figures and a tick. Done, it is folded and
 * opens on a click; it is then a `<button>` with `aria-expanded`. Running, it
 * spins and has its own Stop beside the label, not inside a button. A question
 * sits right under its row. Neutral colors: reading is not a risk.
 */
export const ToolCard = memo(function ToolCard({ item, live, onStop, onAnswerWeb, connectionName }: ToolCardProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const phase = rowPhase(item, live);
  const openable = canOpen(item, phase);
  const kind = stepKind(item.name);
  const className = `srx-ai__stp srx-ai__stp--${kind} srx-ai__stp--${phase}${isMuted(item, phase) ? " srx-ai__stp--muted" : ""}`;
  const inner = (
    <>
      <span className="srx-ai__stp-ic">
        <Icon name={STEP_ICON[kind]} size={14} />
      </span>
      <span className="srx-ai__stp-lb">{stepLabel(t, item, phase, connectionName)}</span>
      <RowEnd item={item} phase={phase} open={open && openable} onStop={onStop} />
    </>
  );
  return (
    <div className="srx-ai__step" data-item={item.itemId}>
      {openable ? (
        <button
          type="button"
          className={className}
          aria-expanded={open}
          aria-controls={open ? bodyId : undefined}
          onClick={() => setOpen((v) => !v)}
        >
          {inner}
        </button>
      ) : (
        <div className={className}>{inner}</div>
      )}
      {phase === "asking" && <StepAsk item={item} onAnswer={onAnswerWeb ?? (() => {})} />}
      {open && openable && <StepBody item={item} id={bodyId} />}
    </div>
  );
});
