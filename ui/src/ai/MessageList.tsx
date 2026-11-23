import { Fragment, memo } from "react";
import { useTranslation } from "react-i18next";

import type { Item } from "./api";
import type { ChatState } from "./chatState";
import { Markdown } from "./Markdown";
import { ThinkingBlock } from "./ThinkingBlock";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/** A neutral compact card so the stream is complete; the real tool cards are T64. */
function ToolPlaceholder({ item }: { item: ToolItem }) {
  const { t } = useTranslation();
  return (
    <div className={`srx-ai__tool srx-ai__tool--${item.state}`} data-item={item.itemId}>
      <span className="srx-ai__tool-name">{item.name}</span>
      <span className="srx-ai__tool-state">{t(`ai.tool.${item.state}`)}</span>
    </div>
  );
}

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
}

/**
 * One item. Memoized on the item object: `chatState` makes a new object only for
 * the item an event touched, so a long message above the growing one is not
 * drawn again. Text goes in as text nodes or through the safe renderer (RL-15).
 */
const MessageView = memo(function MessageView({ item, growing, at, model }: ViewProps) {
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
      return (
        <div className="srx-ai__msg" data-item={item.itemId}>
          <ThinkingBlock summary={item.summary} growing={growing} />
          {item.interrupted && <div className="srx-ai__flag">{t("ai.interrupted")}</div>}
        </div>
      );
    case "tool_call":
      return <ToolPlaceholder item={item} />;
    case "notice":
      return (
        <div className="srx-ai__notice">
          {t(`ai.notice.${item.notice}`, { text: item.text })}
          {item.notice === "switched" && item.text !== "" ? `: ${item.text}` : ""}
        </div>
      );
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
  /** Starts a new conversation; given, the "near the limit" notice offers it as a button. */
  onNewChat?: () => void;
}

/** The items of the chat in order, then how the turn ended (DESIGN.md 3.6.1). */
export function MessageList({ chat, onRetry, onNewChat }: MessageListProps) {
  const { t } = useTranslation();
  return (
    <>
      {chat.items.length === 0 && <p className="srx-ai__empty">{t("ai.empty")}</p>}
      {chat.items.map((item) => (
        <Fragment key={item.itemId}>
          <MessageView
            item={item}
            growing={chat.growing === item.itemId}
            at={chat.meta[item.itemId]?.at ?? null}
            model={chat.meta[item.itemId]?.model ?? null}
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
