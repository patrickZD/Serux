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
import { ImagePreview, ImageThumb } from "./ImageThumb";
import { STEP_ICON, canOpen, isMuted, rowPhase, stepKind, stepLabel, stepMeta, type RowPhase, type ToolItem } from "./steps";
import { userReplyOf } from "./userAction";
import { searchHits } from "./webTool";

/** The most the person can add to a reply; the backend passes on the same many characters. */
const MAX_REPLY_CHARS = 2000;
/** What a resumed conversation hands the model for a PDF read (`PDF_NOT_KEPT` in the backend). */
const PDF_NOT_KEPT = "[A PDF was read here. The text was not saved.]";
/** The same, when the pages were also sent as images (`PDF_IMAGES_NOT_KEPT` in the backend). */
const PDF_IMAGES_NOT_KEPT =
  "[A PDF was read here. The text was not saved.] [Pages of it were sent as images. They were not saved.]";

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
  const [large, setLarge] = useState<{ page: number; id: string } | null>(null);
  const ask = item.ask;
  if (ask === undefined) {
    return null;
  }
  const answer = (value: WebAnswer) => {
    setSent(true);
    onAnswer(item.callId, value);
  };
  const first = ask.kind === "first_use";
  const pages = ask.kind === "pdf_images";
  const question = pages
    ? t(ask.subject.includes("-") ? "ai.web.ask.pdfImagesMany" : "ai.web.ask.pdfImagesOne", { pages: ask.subject })
    : first
      ? t("ai.web.ask.firstUse", { name: ask.subject })
      : t("ai.web.ask.domain", { domain: ask.subject });
  const yes = first || pages;
  const button = (value: WebAnswer, key: string, main = false) => (
    <button type="button" className={main ? "srx-ai__stp-btn srx-ai__stp-btn--main" : "srx-ai__stp-btn"} disabled={sent} onClick={() => answer(value)}>
      {t(key)}
    </button>
  );
  return (
    <div className="srx-ai__stp-ask" role="group" aria-label={question}>
      <p className="srx-ai__stp-q">{question}</p>
      {pages && ask.images !== undefined && ask.images.length > 0 && (
        <ul className="srx-ai__stp-pages" aria-label={t("ai.web.ask.pdfImagesList")}>
          {ask.images.map((image) => {
            const name = t("ai.web.ask.pageName", { page: image.page });
            return (
              <li key={image.id}>
                <ImageThumb id={image.id} name={name} mediaType="image/png" onOpen={() => setLarge(image)} />
              </li>
            );
          })}
        </ul>
      )}
      <div className="srx-ai__stp-acts">
        {yes ? button("allow", pages ? "ai.web.ask.sendPages" : "ai.web.ask.allow", true) : button("allow_once", "ai.web.ask.once", true)}
        {!yes && button("allow_domain", "ai.web.ask.always")}
        {button("deny", pages ? "ai.web.ask.dontSend" : "ai.web.ask.deny")}
      </div>
      {large !== null && (
        <ImagePreview
          id={large.id}
          name={t("ai.web.ask.pageName", { page: large.page })}
          mediaType="image/png"
          onClose={() => setLarge(null)}
        />
      )}
    </div>
  );
}

/**
 * The password card of an encrypted PDF (DESIGN.md 4.17.6, AC-231): a line and a
 * hidden box. The typed text lives only in the input element, never in React
 * state: it is read on submit, the box is cleared, then it is handed over once
 * (RL-03, RL-15). A wrong earlier password is said in a line; nothing else.
 */
function PdfPasswordCard({
  item,
  onAnswer,
}: {
  item: ToolItem;
  onAnswer: (callId: string, password: string | null) => void;
}) {
  const { t } = useTranslation();
  const field = useRef<HTMLInputElement>(null);
  const [sent, setSent] = useState(false);
  const id = useId();
  useEffect(() => {
    field.current?.focus();
  }, []);
  const wrong = item.ask?.detail !== undefined;
  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    const box = field.current;
    if (sent || box === null || box.value === "") {
      return;
    }
    const password = box.value;
    box.value = "";
    setSent(true);
    onAnswer(item.callId, password);
  };
  const cancel = () => {
    if (field.current !== null) {
      field.current.value = "";
    }
    if (!sent) {
      setSent(true);
      onAnswer(item.callId, null);
    }
  };
  return (
    <form className="srx-ai__ua" role="group" aria-label={t("ai.web.ask.pdfPassword")} onSubmit={submit} noValidate>
      <p className="srx-ai__ua-ins">{t("ai.web.ask.pdfPassword")}</p>
      {wrong && <p className="srx-ai__ua-exp">{t("ai.web.ask.pdfPasswordWrong")}</p>}
      <input
        id={id}
        ref={field}
        type="password"
        className="srx-ai__ua-in"
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        disabled={sent}
        aria-label={t("ai.web.ask.pdfPasswordLabel")}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            cancel();
          }
        }}
      />
      <div className="srx-ai__stp-acts">
        <button type="submit" className="srx-ai__stp-btn srx-ai__stp-btn--main" disabled={sent}>
          {t("ai.web.ask.pdfPasswordOk")}
        </button>
        <button type="button" className="srx-ai__stp-btn" disabled={sent} onClick={cancel}>
          {t("ai.web.ask.pdfPasswordCancel")}
        </button>
      </div>
    </form>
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
  if (item.name === "read_pdf" && (item.result === PDF_NOT_KEPT || item.result === PDF_IMAGES_NOT_KEPT)) {
    return (
      <div id={id} className="srx-ai__stp-body">
        <pre>{t(item.result === PDF_NOT_KEPT ? "ai.tool.pdfNotKept" : "ai.tool.pdfImagesNotKept")}</pre>
      </div>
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
  /** The password typed on a PDF's card; `null` cancels. */
  onAnswerPdfPassword?: (callId: string, password: string | null) => void;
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
  onAnswerPdfPassword,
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
  if (phase === "asking" && item.ask?.kind === "pdf_password") {
    return (
      <div className="srx-ai__step" data-item={item.itemId}>
        <PdfPasswordCard item={item} onAnswer={onAnswerPdfPassword ?? (() => {})} />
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
