import { Fragment, memo, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { Item, WebAnswer } from "./api";
import type { ChatState } from "./chatState";
import { FeedbackBar } from "./FeedbackBar";
import { finalAnswerIds, type Choice } from "./feedback";
import { SentImages } from "./ImageThumb";
import type { QuestionReply } from "./question";
import { RollbackPopover } from "./RollbackPopover";
import type { SkippedGroup } from "./skipped";
import { AssistantText } from "./suggest";
import { personRunRow } from "./taskTimeline";
import type { Rollback } from "./useRollback";
import { ThinkingBlock } from "./ThinkingBlock";

// Patterns that indicate the assistant text is a relay/proxy error, not a real model answer.
// These come from upstream endpoints wrapping Claude, OpenAI-compatible relays, etc.
const RELAY_ERROR_PATTERNS = [
  /upstream.*(?:service|server).*(?:returned|no content)/i,
  /content safety restrictions/i,
  /the model.*(?:did not|didn't).*(?:return|generate|produce)/i,
  /empty response.*(?:from|by).*(?:model|api|endpoint|server)/i,
  /no.*(?:response|output|content).*(?:generated|returned|received)/i,
];

/** True when the text looks like a proxy error message rather than a real model answer. */
function looksLikeRelayError(text: string): boolean {
  if (text.length > 500) return false;
  return RELAY_ERROR_PATTERNS.some((re) => re.test(text));
}
import { SkillCallRow, SkillNoticeRow } from "./SkillRow";
import { ToolCard } from "./ToolCard";

function Caret() {
  return <span className="srx-ai__caret" aria-hidden="true" />;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Local date and time as in the mockup: 2026-11-16 10:04:08. */
function stampText(at: number): string {
  const d = new Date(at);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/**
 * The words on the rollback dot (figure 5 `.cp`): "checkpoint · 10:04 · roll back from here". The
 * time is when this window saw the message arrive; a restored message has none and the tip
 * leaves it out.
 */
export function checkpointTip(
  t: (key: string, options?: Record<string, string>) => string,
  at: number | null,
): string {
  if (at === null) {
    return t("ai.rollback.tip");
  }
  const d = new Date(at);
  return t("ai.rollback.tipAt", { time: `${pad(d.getHours())}:${pad(d.getMinutes())}` });
}

/** Role, then time and model when this window saw the item arrive (restored items show the role only). */
function whoText(role: string, at: number | null, model: string | null): string {
  const parts = [role];
  if (at !== null) {
    parts.push(stampText(at));
  }
  const line = parts.join(" ");
  return model === null || model === "" ? line : `${line} · ${model}`;
}

interface ViewProps {
  item: Item;
  growing: boolean;
  /** Primitives, not the meta object, so a new item's record does not redraw the others. */
  at: number | null;
  model: string | null;
  /** The turn is still going; only a tool step reads it. */
  live: boolean;
  /** Stable functions, so the memo holds. */
  onAnswerWeb?: (callId: string, answer: WebAnswer) => void;
  onAnswerPdfPassword?: (callId: string, password: string | null) => void;
  onAnswerUserAction?: (callId: string, done: boolean, text: string) => void;
  onAnswerQuestion?: (callId: string, reply: QuestionReply) => Promise<boolean>;
  /** The model just chosen while a question card waits. */
  nextModel?: string | null;
  onChangeModel?: () => void;
  onStop?: () => void;
  connectionName?: (id: string) => string | null;
  /** A card of this call waits for the person. */
  awaiting: boolean;
  /** A user message with a checkpoint: the green dot opens the rollback question. */
  onRollback?: (itemId: number) => void;
  /** The question itself, only on the message it is open for. */
  popover?: ReactNode;
}

/**
 * One item. Memoized on the item object: `chatState` makes a new object only for
 * the item an event touched, so a long message above the growing one is not
 * drawn again. Text goes in as text nodes or through the safe renderer (RL-15).
 */
const MessageView = memo(function MessageView({
  item,
  growing,
  at,
  model,
  live,
  onAnswerWeb,
  onAnswerPdfPassword,
  onAnswerUserAction,
  onAnswerQuestion,
  nextModel = null,
  onChangeModel,
  onStop,
  connectionName,
  awaiting,
  onRollback,
  popover,
}: ViewProps) {
  const { t } = useTranslation();
  switch (item.kind) {
    case "user":
      // A message that is only a `/<name>` has no words: its row is the Skill's, not an empty bubble.
      if (item.text === "" && item.refs.length === 0) {
        return null;
      }
      return (
        <div className="srx-ai__msg srx-ai__msg--user" data-item={item.itemId}>
          {onRollback !== undefined && (
            <button
              type="button"
              className="srx-ai__cp"
              aria-label={t("ai.rollback.title")}
              onClick={() => onRollback(item.itemId)}
            >
              <span className="srx-ai__cp-tip" aria-hidden="true">
                {checkpointTip(t as never, at)}
              </span>
            </button>
          )}
          {popover}
          <div className="srx-ai__who">{whoText(t("ai.you"), at, null)}</div>
          <div className="srx-ai__text">{item.text}</div>
          <SentImages refs={item.refs} />
        </div>
      );
    case "assistant":
      return (
        <div className="srx-ai__msg srx-ai__msg--assistant" data-item={item.itemId}>
          <div className="srx-ai__who">{whoText(t("ai.assistant"), at, model)}</div>
          <AssistantText itemId={item.itemId} text={item.text} growing={growing} />
          {growing && <Caret />}
          {item.interrupted && <div className="srx-ai__flag">{t("ai.interrupted")}</div>}
          {!growing && looksLikeRelayError(item.text) && (
            <p className="srx-ai__relayhint">{t("ai.relayHint")}</p>
          )}
        </div>
      );
    case "reasoning":
      // Figure 15: a line of its own, not a message block, so it gets no line above it.
      return (
        <div className="srx-ai__thinkrow" data-item={item.itemId}>
          <ThinkingBlock summary={item.summary} growing={growing} />
          {item.interrupted && <div className="srx-ai__flag">{t("ai.interrupted")}</div>}
        </div>
      );
    case "tool_call":
      if (item.name === "load_skill") {
        return <SkillCallRow item={item} />;
      }
      return (
        <ToolCard
          item={item}
          live={live}
          onStop={onStop}
          onAnswerWeb={onAnswerWeb}
          onAnswerPdfPassword={onAnswerPdfPassword}
          onAnswerUserAction={onAnswerUserAction}
          onAnswerQuestion={onAnswerQuestion}
          model={model}
          nextModel={nextModel}
          onChangeModel={onChangeModel}
          connectionName={connectionName}
          awaiting={awaiting}
        />
      );
    case "notice":
      // A switch of endpoint needs no line: the picker above the box shows the one in use.
      if (item.notice === "switched") {
        return null;
      }
      if (item.notice === "skill_loaded") {
        return <SkillNoticeRow text={item.text} />;
      }
      if (item.notice === "user_run") {
        // The text carries tab-joined fields; only the command is shown here.
        const ran = personRunRow(item);
        return ran === null ? null : <div className="srx-ai__notice">{t("ai.notice.user_run", { text: ran.command })}</div>;
      }
      return <div className="srx-ai__notice">{t(`ai.notice.${item.notice}`, { text: item.text })}</div>;
  }
});

function TurnEnd({ chat, onRetry }: { chat: ChatState; onRetry: () => void }) {
  const { t } = useTranslation();
  const usage = chat.usage;
  return (
    <>
      {chat.error !== null && (
        <div role="alert" className="srx-ai__error">
          <span>{t(`ai.error.${chat.error.kind}`)}</span>
          {chat.canRetry && chat.phase === "idle" && (
            <button type="button" className="srx-ai__act" onClick={onRetry}>
              {t("ai.retry")}
            </button>
          )}
        </div>
      )}
      {usage !== null && (
        <p className="srx-ai__usage">
          {t("ai.usage", {
            input: usage.inputTokens,
            output: usage.outputTokens,
            seconds: (usage.elapsedMs / 1000).toFixed(1),
          })}
        </p>
      )}
    </>
  );
}

export interface MessageListProps {
  chat: ChatState;
  onRetry: () => void;
  /** Answers the question on a web call's card. */
  onAnswerWeb?: (callId: string, answer: WebAnswer) => void;
  onAnswerPdfPassword?: (callId: string, password: string | null) => void;
  /** Answers a `request_user_action` card: Done or Can't do it, and what the person typed. */
  onAnswerUserAction?: (callId: string, done: boolean, text: string) => void;
  /** Answers an `ask_user` card. `false` leaves the card open (DESIGN.md 3.6.3). */
  onAnswerQuestion?: (callId: string, reply: QuestionReply) => Promise<boolean>;
  /** The model just chosen while a question card waits (DESIGN.md 3.6.3). */
  nextModel?: string | null;
  onChangeModel?: () => void;
  /** Starts a new conversation; given, the "near the limit" notice offers it as a button. */
  onNewChat?: () => void;
  /** Asks the model to go on; given, the newest "cut off" notice offers it as a button. */
  onContinueAnswer?: () => void;
  /** Ends the turn: the Stop of a running step row. */
  onStop?: () => void;
  /** The tab name of a connection, for the step rows. */
  connectionName?: (id: string) => string | null;
  /** The calls a card of which waits for the person; their rows say so. */
  awaitingCalls?: ReadonlySet<string>;
  /** The rollback of the open conversation (T147); without it a message has no dot. */
  rollback?: Rollback;
  /** How each answer was rated, by item id; with `onRate` it puts the feedback row under final answers (T160). */
  ratings?: Readonly<Record<number, Choice>>;
  onRate?: (itemId: number, choice: Choice) => Promise<boolean>;
}

/** Entries a rollback folded away: one line, unfolded on request. They are read-only. */
function SkippedView({ group }: { group: SkippedGroup }) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  return (
    <div className="srx-ai__skipped">
      <button
        type="button"
        className="srx-ai__skipped-head"
        aria-expanded={shown}
        onClick={() => setShown((v) => !v)}
      >
        {t("ai.rollback.skipped", { count: group.items.length })}
      </button>
      {shown &&
        group.items.map((item, i) => (
          <MessageView
            // The numbers of the folded items may be used again by the rebuilt ones.
            key={`${item.itemId}-${i}`}
            item={item}
            growing={false}
            at={null}
            model={null}
            live={false}
            awaiting={false}
          />
        ))}
    </div>
  );
}

/** The items of the chat in order, then how the turn ended (DESIGN.md 3.6.1). */
export function MessageList({
  chat,
  onRetry,
  onAnswerWeb,
  onAnswerPdfPassword,
  onAnswerUserAction,
  onAnswerQuestion,
  nextModel = null,
  onChangeModel,
  onNewChat,
  onContinueAnswer,
  onStop,
  connectionName,
  awaitingCalls,
  rollback,
  ratings,
  onRate,
}: MessageListProps) {
  const { t } = useTranslation();
  const live = chat.phase !== "idle";
  const finals = useMemo(
    () => (onRate === undefined ? new Set<number>() : finalAnswerIds(chat.items, !live, chat.growing)),
    [onRate, chat.items, live, chat.growing],
  );
  const groups = rollback?.groups ?? [];
  const open = rollback?.open ?? null;
  return (
    <>
      {chat.items.map((item, index) => (
        <Fragment key={item.itemId}>
          {groups
            .filter((g) => g.at === index)
            .map((g) => (
              <SkippedView key={`skipped-${g.items[0]?.itemId ?? 0}-${g.items.length}`} group={g} />
            ))}
          <MessageView
            item={item}
            growing={chat.growing === item.itemId}
            at={chat.meta[item.itemId]?.at ?? null}
            model={chat.meta[item.itemId]?.model ?? null}
            // Only a tool step uses it, so the other items are not drawn again when a turn ends.
            live={item.kind === "tool_call" && live}
            onAnswerWeb={onAnswerWeb}
          onAnswerPdfPassword={onAnswerPdfPassword}
            onAnswerUserAction={onAnswerUserAction}
            onAnswerQuestion={onAnswerQuestion}
            nextModel={nextModel}
            onChangeModel={onChangeModel}
            onStop={onStop}
            connectionName={connectionName}
            awaiting={item.kind === "tool_call" && (awaitingCalls?.has(item.callId) ?? false)}
            onRollback={item.kind === "user" && rollback?.points.has(item.itemId) ? rollback.show : undefined}
            popover={
              open !== null && open.itemId === item.itemId && rollback !== undefined ? (
                <RollbackPopover open={open} onConfirm={() => void rollback.confirm()} onClose={rollback.close} />
              ) : undefined
            }
          />
          {onRate !== undefined && finals.has(item.itemId) && (
            <FeedbackBar choice={ratings?.[item.itemId]} onChange={(choice) => onRate(item.itemId, choice)} />
          )}
          {item.kind === "notice" &&
            item.notice === "output_limit" &&
            onContinueAnswer !== undefined &&
            index === chat.items.length - 1 &&
            chat.phase === "idle" && (
              <button type="button" className="srx-ai__act srx-ai__notice-act" onClick={onContinueAnswer}>
                {t("ai.continueAnswer")}
              </button>
            )}
          {item.kind === "notice" && item.notice === "context_near" && onNewChat !== undefined && (
            // Outside the memoized item, so a new callback does not redraw every message.
            <button type="button" className="srx-ai__act srx-ai__notice-act" onClick={onNewChat}>
              {t("ai.contextNew")}
            </button>
          )}
        </Fragment>
      ))}
      {groups
        .filter((g) => g.at >= chat.items.length)
        .map((g) => (
          <SkippedView key={`skipped-${g.items[0]?.itemId ?? 0}-${g.items.length}`} group={g} />
        ))}
      <TurnEnd chat={chat} onRetry={onRetry} />
    </>
  );
}
