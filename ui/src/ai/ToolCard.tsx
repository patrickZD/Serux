import { memo, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { ActionBody } from "./ActionBody";
import { AskCard } from "./AskCard";
import { actionAnnouncement, actionMeta, isFinal } from "./actionRow";
import { actionState, isAction, type ActionState } from "./actionStatus";
import type { WebAnswer } from "./api";
import type { QuestionReply } from "./question";
import { headAndTail } from "./headAndTail";
import { STEP_ICON, canOpen, isMuted, rowPhase, stepKind, stepLabel, stepMeta, type RowPhase, type ToolItem } from "./steps";
import { userReplyOf } from "./userAction";
import { searchHits } from "./webTool";

/** The most the person can add to a reply; the backend passes on the same many characters. */
const MAX_REPLY_CHARS = 2000;

/**
 * What a `request_user_action` asks the person to do (mockup figure 15): what to
 * do, what to see afterwards, a box for what they saw, and Done or Can't do it.
 * After one button is pressed the box and both buttons are off, so a reply is sent
 * once. The words are text nodes, never markup (RL-15).
 */
function UserActionCard({
  item,
  onAnswer,
}: {
  item: ToolItem;
  onAnswer: (callId: string, done: boolean, text: string) => void;
}) {
  const { t } = useTranslation();
  const [sent, setSent] = useState(false);
  const [text, setText] = useState("");
  const ask = item.ask;
  if (ask === undefined) {
    return null;
  }
  const reply = (done: boolean) => {
    if (sent) {
      return;
    }
    setSent(true);
    onAnswer(item.callId, done, text.trim());
  };
  return (
    <div className="srx-ai__ua" role="group" aria-label={t("ai.userAction.title")}>
      <div className="srx-ai__ua-hd">
        <Icon name="userAction" size={14} />
        <span>{t("ai.userAction.title")}</span>
      </div>
      <p className="srx-ai__ua-ins">{ask.subject}</p>
      {ask.detail !== undefined && ask.detail !== "" && (
        <p className="srx-ai__ua-exp">
          <b>{t("ai.userAction.expect")}</b> · {ask.detail}
        </p>
      )}
      <input
        type="text"
        className="srx-ai__ua-in"
        value={text}
        maxLength={MAX_REPLY_CHARS}
        disabled={sent}
        placeholder={t("ai.userAction.placeholder")}
        aria-label={t("ai.userAction.placeholder")}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="srx-ai__stp-acts">
        <button type="button" className="srx-ai__stp-btn srx-ai__stp-btn--main" disabled={sent} onClick={() => reply(true)}>
          {t("ai.userAction.done")}
        </button>
        <button type="button" className="srx-ai__stp-btn" disabled={sent} onClick={() => reply(false)}>
          {t("ai.userAction.cannot")}
        </button>
      </div>
    </div>
  );
}

/** What the person wrote, under the row of an answered request. Nothing when they added nothing. */
function UserActionReply({ item }: { item: ToolItem }) {
  const { t } = useTranslation();
  const reply = userReplyOf(item.result);
  if (reply === null || reply.text === "") {
    return null;
  }
  return (
    <div className="srx-ai__ua-reply">
      <b>{t("ai.userAction.reply")}</b> · {reply.text}
    </div>
  );
}

/**
 * The question of a step that waits for the person (DESIGN.md 4.9.14), right
 * under its row. One sentence naming the service or the domain, and its buttons,
 * each its own `<button>`. After one is pressed they are off, so one answer is
 * sent once. No query and no address is shown.
 */
export function StepAsk({ item, onAnswer }: { item: ToolItem; onAnswer: (callId: string, answer: WebAnswer) => void }) {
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
function RowEnd({
  item,
  phase,
  open,
  onStop,
  state,
}: {
  item: ToolItem;
  phase: RowPhase;
  open: boolean;
  onStop?: () => void;
  /** The state of an action; `null` for every other step. */
  state: ActionState | null;
}) {
  const { t, i18n } = useTranslation();
  const meta = state === null ? stepMeta(t, item, phase, i18n.language) : actionMeta(t, state, item);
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
      {(state === null ? phase === "done" : state === "succeeded") && (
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
  onAnswerUserAction?: (callId: string, done: boolean, text: string) => void;
  /** The reply to an `ask_user` card. `false` means it was not accepted and the card stays. */
  onAnswerQuestion?: (callId: string, reply: QuestionReply) => Promise<boolean>;
  /** The model that asked, shown on the question card. */
  model?: string | null;
  /** The model just chosen while this card waits, when it differs from `model`. */
  nextModel?: string | null;
  /** Opens the model picker from the card (DESIGN.md 3.6.3). */
  onChangeModel?: () => void;
  /** The name of a connection's tab, or null when it is not open. */
  connectionName?: (id: string) => string | null;
  /** A card of this call waits for the person (an action row then says so). */
  awaiting?: boolean;
}

/**
 * One tool call as one step row (DESIGN.md 3.6.1, mockup figure 15, AC-127):
 * the kind's icon, what it reads, its figures and a tick. Done, it is folded and
 * opens on a click; it is then a `<button>` with `aria-expanded`. Running, it
 * spins and has its own Stop beside the label, not inside a button. A question
 * sits right under its row. Neutral colors: reading is not a risk.
 */
export const ToolCard = memo(function ToolCard({
  item,
  live,
  onStop,
  onAnswerWeb,
  onAnswerUserAction,
  onAnswerQuestion,
  model = null,
  nextModel = null,
  onChangeModel,
  connectionName,
  awaiting = false,
}: ToolCardProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const phase = rowPhase(item, live);
  const openable = canOpen(item, phase);
  const kind = stepKind(item.name);
  const state = isAction(item.name) ? actionState(item, { live, awaiting }) : null;
  const said = useActionAnnouncement(item, state);
  const className = `srx-ai__stp srx-ai__stp--${kind} srx-ai__stp--${phase}${isMuted(item, phase) ? " srx-ai__stp--muted" : ""}`;
  const inner = (
    <>
      <span className="srx-ai__stp-ic">
        <Icon name={STEP_ICON[kind]} size={14} />
      </span>
      <span className="srx-ai__stp-lb">{stepLabel(t, item, phase, connectionName)}</span>
      <RowEnd item={item} phase={phase} open={open && openable} onStop={onStop} state={state} />
    </>
  );
  // A request for the person to act is the card alone while it waits, as figure 15
  // draws it; the row appears when it is answered.
  if (phase === "asking" && item.ask?.kind === "user_action") {
    return (
      <div className="srx-ai__step" data-item={item.itemId}>
        <UserActionCard item={item} onAnswer={onAnswerUserAction ?? (() => {})} />
      </div>
    );
  }
  if (phase === "asking" && item.ask?.kind === "questions") {
    return (
      <div className="srx-ai__step" data-item={item.itemId}>
        <AskCard
          item={item}
          model={model}
          nextModel={nextModel}
          onChangeModel={onChangeModel}
          onAnswer={onAnswerQuestion ?? (async () => false)}
        />
      </div>
    );
  }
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
      {phase === "done" && kind === "user" && <UserActionReply item={item} />}
      {open && openable && state === null && <StepBody item={item} id={bodyId} />}
      {open && openable && state !== null && <ActionBody item={item} id={bodyId} state={state} />}
      {state !== null && (
        <span className="srx-ai__sr srx-ai__stp-sr" aria-live="polite">
          {said}
        </span>
      )}
    </div>
  );
});

/**
 * The sentence a screen reader hears when an action ends (DESIGN.md 3.6.1). Said
 * once, on the change from a state that is not final to one that is; an action
 * that was already over when the row appeared is not announced.
 */
function useActionAnnouncement(item: ToolItem, state: ActionState | null): string {
  const { t } = useTranslation();
  const [said, setSaid] = useState("");
  const before = useRef(state);
  useEffect(() => {
    const was = before.current;
    before.current = state;
    if (state !== null && was !== null && was !== state && !isFinal(was) && isFinal(state)) {
      setSaid(actionAnnouncement(t, item, state));
    }
  }, [state, item, t]);
  return said;
}
