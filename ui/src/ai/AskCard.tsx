// The `ask_user` card (DESIGN.md 3.6.3, mockup figure 5). Questions and options
// are text nodes, never markup (RL-15). There is no password field (RL-03).
import { useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import {
  ANSWER_TEXT_MAX,
  type CardAnswer,
  type CardQuestion,
  type QuestionReply,
} from "./question";
import type { ToolItem } from "./steps";

/** A blank answer for every question, in the order of the card. */
function blanks(questions: readonly CardQuestion[]): CardAnswer[] {
  return questions.map(() => ({ choices: [], text: "" }));
}

function toggle(choices: readonly number[], option: number, single: boolean): number[] {
  if (single) {
    return choices.length === 1 && choices[0] === option ? [] : [option];
  }
  const next = choices.includes(option) ? choices.filter((n) => n !== option) : [...choices, option];
  return next.sort((a, b) => a - b);
}

/** One question's options. Arrow keys move; a single choice also selects. */
function Options({
  question,
  picked,
  disabled,
  onPick,
}: {
  question: CardQuestion;
  picked: readonly number[];
  disabled: boolean;
  onPick: (option: number) => void;
}) {
  const refs = useRef<Array<HTMLButtonElement | null>>([]);
  const onKey = (index: number, event: KeyboardEvent<HTMLButtonElement>) => {
    const dir = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
    if (dir === 0) {
      return;
    }
    event.preventDefault();
    const next = (index + dir + question.options.length) % question.options.length;
    if (question.kind === "single") {
      onPick(next);
    }
    refs.current[next]?.focus();
  };
  return (
    <div className="srx-ai__ask-opts" role="group" aria-label={question.question}>
      {question.options.map((option, index) => (
        <button
          key={option}
          type="button"
          ref={(node) => {
            refs.current[index] = node;
          }}
          className="srx-ai__ask-opt"
          aria-pressed={picked.includes(index)}
          disabled={disabled}
          onClick={() => onPick(index)}
          onKeyDown={(event) => onKey(index, event)}
        >
          {option}
        </button>
      ))}
    </div>
  );
}

/** One numbered question: a button group, or one line of text. */
function OneQuestion({
  n,
  question,
  answer,
  disabled,
  onChange,
  onEnter,
}: {
  n: number;
  question: CardQuestion;
  answer: CardAnswer;
  disabled: boolean;
  onChange: (answer: CardAnswer) => void;
  /** Enter in the text field submits. Option buttons keep Enter for themselves. */
  onEnter: () => void;
}) {
  return (
    <div className="srx-ai__ask-q">
      <div className="srx-ai__ask-lb">
        {n}. {question.question}
      </div>
      {question.kind === "text" ? (
        <input
          type="text"
          className="srx-ai__ask-in"
          aria-label={question.question}
          value={answer.text}
          maxLength={ANSWER_TEXT_MAX}
          disabled={disabled}
          onChange={(event) => onChange({ choices: [], text: event.target.value })}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              onEnter();
            }
          }}
        />
      ) : (
        <Options
          question={question}
          picked={answer.choices}
          disabled={disabled}
          onPick={(option) => onChange({ choices: toggle(answer.choices, option, question.kind === "single"), text: "" })}
        />
      )}
    </div>
  );
}

/** Sends one reply. A refusal reopens the card (DESIGN.md 3.6.3). */
function useReply(callId: string, onAnswer: (callId: string, reply: QuestionReply) => Promise<boolean>) {
  const busy = useRef(false);
  const [sending, setSending] = useState(false);
  const [failed, setFailed] = useState(false);
  const send = (reply: QuestionReply) => {
    if (busy.current) {
      return;
    }
    busy.current = true;
    setSending(true);
    setFailed(false);
    void onAnswer(callId, reply).then(
      (ok) => {
        if (!ok) {
          busy.current = false;
          setSending(false);
          setFailed(true);
        }
      },
      () => {
        busy.current = false;
        setSending(false);
        setFailed(true);
      },
    );
  };
  return { sending, failed, send };
}

/** The title line: the name, the model that asked, and Skip. */
function AskHead({ model, sending, onSkip }: { model: string | null; sending: boolean; onSkip: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__ask-hd">
      <Icon name="askUser" size={14} />
      <span>{t("ai.ask.title")}</span>
      {model !== null && model !== "" && <span className="srx-ai__ask-model">· {model}</span>}
      <button type="button" className="srx-ai__ask-skip" disabled={sending} onClick={onSkip}>
        {t("ai.ask.skip")}
      </button>
    </div>
  );
}

/**
 * The card while the turn waits. Questions and the model name are text. One
 * reply is sent once; a refusal leaves the card open (DESIGN.md 3.6.3).
 */
export function AskCard({
  item,
  model,
  nextModel = null,
  onChangeModel,
  onAnswer,
}: {
  item: ToolItem;
  model: string | null;
  /** The model just chosen, when the card is still the previous model's (DESIGN.md 3.6.3). */
  nextModel?: string | null;
  onChangeModel?: () => void;
  onAnswer: (callId: string, reply: QuestionReply) => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const questions = item.ask?.kind === "questions" ? (item.ask.questions ?? []) : [];
  const [answers, setAnswers] = useState<CardAnswer[]>(() => blanks(questions));
  const { sending, failed, send } = useReply(item.callId, onAnswer);
  if (questions.length === 0) {
    return null;
  }
  const switched = nextModel !== null && nextModel !== "" && nextModel !== model;
  const submit = () =>
    send({
      action: "submit",
      answers: answers.map((answer) => ({ choices: answer.choices, text: answer.text.trim() })),
    });
  return (
    <div className="srx-ai__ask" role="group" aria-label={t("ai.ask.title")}>
      <AskHead model={model} sending={sending} onSkip={() => send({ action: "skip" })} />
      <QuestionList questions={questions} answers={answers} sending={sending} onEnter={submit} onChange={setAnswers} />
      <AskFoot
        sending={sending}
        failed={failed}
        from={model}
        to={switched ? nextModel : null}
        onSubmit={submit}
        onReask={() => send({ action: "supersede" })}
        onChangeModel={onChangeModel ?? (() => undefined)}
      />
    </div>
  );
}

function QuestionList({
  questions,
  answers,
  sending,
  onEnter,
  onChange,
}: {
  questions: CardQuestion[];
  answers: CardAnswer[];
  sending: boolean;
  onEnter: () => void;
  onChange: (next: CardAnswer[]) => void;
}) {
  return (
    <>
      {questions.map((question, index) => (
        <OneQuestion
          key={`${index}-${question.question}`}
          n={index + 1}
          question={question}
          answer={answers[index] ?? { choices: [], text: "" }}
          disabled={sending}
          onEnter={onEnter}
          onChange={(answer) => onChange(answers.map((old, i) => (i === index ? answer : old)))}
        />
      ))}
    </>
  );
}

/** The note and the buttons under the questions. `to` is set only after a switch. */
function AskFoot({
  sending,
  failed,
  from,
  to,
  onSubmit,
  onReask,
  onChangeModel,
}: {
  sending: boolean;
  failed: boolean;
  from: string | null;
  to: string | null;
  onSubmit: () => void;
  onReask: () => void;
  onChangeModel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      {to !== null && from !== null && <p className="srx-ai__ask-note">{t("ai.ask.switched", { from, to })}</p>}
      <div className="srx-ai__ask-acts">
        {to !== null && (
          <button type="button" className="srx-ai__stp-btn" disabled={sending} onClick={onReask}>
            {t("ai.ask.reask", { model: to })}
          </button>
        )}
        {to !== null && (
          <button type="button" className="srx-ai__stp-btn" disabled={sending} onClick={onChangeModel}>
            {t("ai.ask.changeModel")}
          </button>
        )}
        <button type="button" className="srx-ai__stp-btn srx-ai__stp-btn--main" disabled={sending} onClick={onSubmit}>
          {t("ai.ask.submit")}
        </button>
      </div>
      {failed && (
        <p className="srx-ai__ask-err" role="alert">
          {t("ai.ask.notSaved")}
        </p>
      )}
    </>
  );
}
