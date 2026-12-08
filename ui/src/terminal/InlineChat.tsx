import { useEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import type { WebAnswer } from "../ai/api";
import type { ReferenceCard as Card } from "../ai/references";
import { rowPhase, stepLabel } from "../ai/steps";
import { ThinkingBlock } from "../ai/ThinkingBlock";
import { StepAsk } from "../ai/ToolCard";
import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import type { InlineTurn } from "./inlineTurns";

/** The box sits 10px from the gap's top and bottom (`.srx-inline` margin in terminal.css). */
const BOX_MARGIN = 20;

/** The conversation behind the box (T149). Without one, the box only shows the selection. */
export interface InlineSession {
  turns: readonly InlineTurn[];
  running: boolean;
  /** What the turn is doing now, already in words ("Answering"); `null` when idle. */
  status: string | null;
  /** What went wrong, already in words. Shown as text. */
  error: string | null;
  models: readonly { id: string; label: string }[];
  model: string | null;
  /** There is a finished turn to move to the side panel. */
  canMove: boolean;
  onAsk: (text: string) => void;
  onStop: () => void;
  onModel: (id: string) => void;
  onMove: () => void;
  onAnswerWeb: (callId: string, answer: WebAnswer) => void;
}

/** The tab or device the selection came from. */
function sourceOf(card: Card): string {
  return card.quote?.label ?? card.deviceName;
}

/** The selected lines as one text, as the card holds them. Shown as text only (RL-15). */
function textOf(card: Card): string {
  return card.quote?.text ?? card.lines.join("\n");
}

/**
 * The selection as figure 5 draws it: one chip with where it came from, how many
 * lines, and the first row. Hovering or focusing it shows the lines.
 */
function Chip({ card }: { card: Card }) {
  const { t } = useTranslation();
  return (
    <div className="srx-inline__chip" tabIndex={0}>
      <b>{sourceOf(card)}</b>
      <span className="srx-inline__meta">{t("ref.quoteLines", { count: card.quote === undefined ? card.count : textOf(card).split("\n").length })}</span>
      <span className="srx-inline__preview">{card.firstRow}</span>
      <pre className="srx-inline__pop" aria-label={t("ref.previewOf")}>
        {textOf(card)}
      </pre>
    </div>
  );
}

/** Figure 5 `.h`: "AI", the model, and here also "move to the side panel" and close. */
function Head({ session, onClose }: { session?: InlineSession; onClose: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-inline__head">
      <Icon name="askAi" size={14} />
      <span className="srx-inline__label">{t("inline.title")}</span>
      {session !== undefined && session.models.length > 0 && (
        <Select
          auto
          className="srx-inline__model"
          aria-label={t("inline.model")}
          value={session.model ?? ""}
          disabled={session.running}
          onChange={(e) => session.onModel(e.target.value)}
        >
          {session.models.map((m) => (
            <option key={m.id} value={m.id}>
              {m.label}
            </option>
          ))}
        </Select>
      )}
      {session !== undefined && (
        <button type="button" className="srx-inline__move" disabled={!session.canMove} onClick={session.onMove}>
          {t("inline.toPanel")}
        </button>
      )}
      <button type="button" className="srx-inline__close" title={t("inline.close")} aria-label={t("inline.close")} onClick={onClose}>
        <Icon name="close" size={12} />
      </button>
    </div>
  );
}

/** The questions, replies and steps, as text (RL-15). Follows the end while it grows. */
function Turns({ session }: { session?: InlineSession }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  const turns = session?.turns ?? [];
  useEffect(() => {
    const el = ref.current;
    if (el !== null) {
      el.scrollTop = el.scrollHeight;
    }
  }, [turns]);
  return (
    <div ref={ref} className="srx-inline__reply" role="log" tabIndex={-1}>
      {turns.map((turn) => {
        switch (turn.kind) {
          case "question":
            return <p key={turn.id} className="srx-inline__q">{turn.text}</p>;
          case "thinking":
            return <ThinkingBlock key={turn.id} summary={turn.summary} growing={turn.growing} />;
          case "reply":
            return (
              <p key={turn.id} className="srx-inline__a">
                {turn.text}
                {turn.growing && <span className="srx-ai__caret" aria-hidden="true" />}
              </p>
            );
          case "step":
            return (
              <p key={turn.id} className="srx-inline__step">
                {stepLabel(t, turn.item, rowPhase(turn.item, session?.running === true))}
              </p>
            );
          case "ask":
            return <StepAsk key={turn.id} item={turn.item} onAnswer={(id, a) => session?.onAnswerWeb(id, a)} />;
        }
      })}
      {session?.status != null && (
        <p role="status" className="srx-inline__status">
          {session.status}
        </p>
      )}
      {session?.error != null && (
        <p role="alert" className="srx-inline__err">
          {session.error}
        </p>
      )}
    </div>
  );
}

/** Figure 5 `.askbox`: the text box, "Enter to send" and Send, which is Stop while an answer comes. */
function AskBox({ session, text, setText, inputRef }: {
  session?: InlineSession;
  text: string;
  setText: (next: string) => void;
  inputRef: RefObject<HTMLTextAreaElement | null>;
}) {
  const { t } = useTranslation();
  const ask = () => {
    const question = text.trim();
    if (session !== undefined && !session.running && question !== "") {
      session.onAsk(question);
      setText("");
    }
  };
  return (
    <div className="srx-inline__ask">
      <textarea
        ref={inputRef}
        className="srx-inline__input"
        rows={2}
        value={text}
        aria-label={t("inline.input")}
        placeholder={t("inline.placeholder")}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          const composing = event.nativeEvent.isComposing || event.key === "Process";
          if (event.key === "Enter" && !event.shiftKey && !composing) {
            event.preventDefault();
            ask();
          }
        }}
      />
      {session !== undefined && (
        <div className="srx-inline__askfoot">
          <span className="srx-inline__hint">{t("inline.enterHint")}</span>
          {session.running ? (
            <button type="button" className="srx-inline__send" onClick={session.onStop}>
              {t("inline.stop")}
            </button>
          ) : (
            <button type="button" className="srx-inline__send" onClick={ask}>
              {t("inline.send")}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/**
 * The inline chat box under a selected terminal row (AC-177, DESIGN.md 4.9.2 T148
 * and T149, figure 5): the selection as a chip, the turns, and a box to ask in.
 * Every key typed here stops at this box: it must reach neither the terminal nor
 * the window's key handlers, or a letter typed into the box could be sent to the
 * device. Everything is shown as text only (RL-15).
 */
export function InlineChat({
  card,
  onClose,
  session,
  onFit,
}: {
  card: Card;
  onClose: () => void;
  session?: InlineSession;
  /** The box needs this many pixels: the terminal opens the room for them (it grows, never shrinks). */
  onFit?: (px: number) => void;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const [text, setText] = useState("");

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // A click outside the box closes it and returns focus to the terminal, so the
  // person can type after clicking below the inline chat (the gap's pointer
  // remapping uses synthetic events that don't move browser focus).
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (boxRef.current !== null && !boxRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    // Use a timeout so the same mousedown that opened the box doesn't close it.
    const timer = window.setTimeout(() => {
      window.addEventListener("mousedown", down, true);
    }, 0);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", down, true);
    };
  }, [onClose]);

  // After every change of what the box shows: its height as it stands, with the reply taken
  // at the height of its content. The reply scrolls inside the box while the room is made.
  const shown = session?.turns;
  const error = session?.error;
  const status = session?.status;
  useEffect(() => {
    const box = boxRef.current;
    const body = box?.querySelector<HTMLElement>(".srx-inline__body");
    const foot = box?.querySelector<HTMLElement>(".srx-inline__foot");
    const reply = box?.querySelector<HTMLElement>(".srx-inline__reply");
    if (body != null && foot != null && reply != null) {
      // What the body holds if the reply took the room its content needs. The body's scroll
      // height counts every part of it, also those cut off by a box that is too low.
      onFit?.(body.scrollHeight - reply.offsetHeight + reply.scrollHeight + foot.offsetHeight + BOX_MARGIN);
    }
  }, [shown, error, status, onFit]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  };
  const stop = (event: KeyboardEvent<HTMLElement>) => event.stopPropagation();

  return (
    <div ref={boxRef} className="srx-inline" role="dialog" aria-label={t("inline.title")} data-focus-scope="inline-chat" onKeyDown={onKeyDown} onKeyUp={stop} onKeyPress={stop}>
      <div className="srx-inline__body">
        <Head session={session} onClose={onClose} />
        <Chip card={card} />
        <Turns session={session} />
        <AskBox session={session} text={text} setText={setText} inputRef={inputRef} />
      </div>
      <div className="srx-inline__foot">
        <span>
          <kbd>{t("inline.escKey")}</kbd> {t("inline.closeKey")}
        </span>
      </div>
    </div>
  );
}
