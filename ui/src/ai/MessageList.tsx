import { Fragment, memo } from "react";
import { useTranslation } from "react-i18next";

import type { Item, WebAnswer } from "./api";
import type { ChatState } from "./chatState";
import { Markdown } from "./Markdown";
import { ThinkingBlock } from "./ThinkingBlock";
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
  onAnswerUserAction?: (callId: string, done: boolean, text: string) => void;
  onStop?: () => void;
  connectionName?: (id: string) => string | null;
  /** A card of this call waits for the person. */
  awaiting: boolean;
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
  onAnswerUserAction,
  onStop,
  connectionName,
  awaiting,
}: ViewProps) {
  const { t } = useTranslation();
  switch (item.kind) {
    case "user":
      return (
        <div className="srx-ai__msg srx-ai__msg--user" data-item={item.itemId}>
          <div className="srx-ai__who">{whoText(t("ai.you"), at, null)}</div>
          <div className="srx-ai__text">{item.text}</div>
        </div>
      );
    case "assistant":
      return (
        <div className="srx-ai__msg srx-ai__msg--assistant" data-item={item.itemId}>
          <div className="srx-ai__who">{whoText(t("ai.assistant"), at, model)}</div>
          <Markdown text={item.text} />
          {growing && <Caret />}
          {item.interrupted && <div className="srx-ai__flag">{t("ai.interrupted")}</div>}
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
      return (
        <ToolCard
          item={item}
          live={live}
          onStop={onStop}
          onAnswerWeb={onAnswerWeb}
          onAnswerUserAction={onAnswerUserAction}
          connectionName={connectionName}
          awaiting={awaiting}
        />
      );
    case "notice":
      // A switch of endpoint needs no line: the picker above the box shows the one in use.
      if (item.notice === "switched") {
        return null;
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
  /** Answers a `request_user_action` card: Done or Can't do it, and what the person typed. */
  onAnswerUserAction?: (callId: string, done: boolean, text: string) => void;
  /** Starts a new conversation; given, the "near the limit" notice offers it as a button. */
  onNewChat?: () => void;
  /** Ends the turn: the Stop of a running step row. */
  onStop?: () => void;
  /** The tab name of a connection, for the step rows. */
  connectionName?: (id: string) => string | null;
  /** The calls a card of which waits for the person; their rows say so. */
  awaitingCalls?: ReadonlySet<string>;
}

/** The items of the chat in order, then how the turn ended (DESIGN.md 3.6.1). */
export function MessageList({
  chat,
  onRetry,
  onAnswerWeb,
  onAnswerUserAction,
  onNewChat,
  onStop,
  connectionName,
  awaitingCalls,
}: MessageListProps) {
  const { t } = useTranslation();
  const live = chat.phase !== "idle";
  return (
    <>
      {chat.items.map((item) => (
        <Fragment key={item.itemId}>
          <MessageView
            item={item}
            growing={chat.growing === item.itemId}
            at={chat.meta[item.itemId]?.at ?? null}
            model={chat.meta[item.itemId]?.model ?? null}
            // Only a tool step uses it, so the other items are not drawn again when a turn ends.
            live={item.kind === "tool_call" && live}
            onAnswerWeb={onAnswerWeb}
            onAnswerUserAction={onAnswerUserAction}
            onStop={onStop}
            connectionName={connectionName}
            awaiting={item.kind === "tool_call" && (awaitingCalls?.has(item.callId) ?? false)}
          />
          {item.kind === "notice" && item.notice === "context_near" && onNewChat !== undefined && (
            // Outside the memoized item, so a new callback does not redraw every message.
            <button type="button" className="srx-ai__act srx-ai__notice-act" onClick={onNewChat}>
              {t("ai.contextNew")}
            </button>
          )}
        </Fragment>
      ))}
      <TurnEnd chat={chat} onRetry={onRetry} />
    </>
  );
}
