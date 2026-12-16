// Multi-chat tab row for a terminal connection (DESIGN.md §3.6.2, T175).
// Each chat gets its own tab with a state dot and close button, plus a "+" to open another
// up to MAX_OPEN_CHATS; the row also shows with one chat. The general conversation has no tabs.

import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { chatMark, type ChatHandle, type ChatMark, type ConversationStore, type ConversationView, MAX_OPEN_CHATS } from "./conversationStore";
import type { Conversation } from "./useConversation";

/** CSS data-state values for the five-state mark dot. */
const DOT_STATE: Record<ChatMark, string> = {
  idle: "idle",
  running: "running",
  done: "done",
  waiting: "waiting",
  error: "error",
};

/** Title text for one chat: the first user message, or "New chat". */
function chatTitle(view: ConversationView, t: (key: string) => string): string {
  const first = view.chat?.items.find((x) => x.kind === "user");
  if (first === undefined || first.kind !== "user") return t("ai.chatTabs.untitled");
  const text = first.text.trim();
  return text === "" ? t("ai.chatTabs.untitled") : text;
}

export interface ChatTabsProps {
  store: ConversationStore;
  conv: Conversation;
  /** The place name: connection label or general tag. */
  place: string | null;
  /** The "+" got its answer: a new chat, or the empty one that already is the new chat. */
  onOpened?: () => void;
}

/**
 * The tab row of a terminal tab: one tab per open chat, each with its own "x", and a "+" at the
 * end, also when there is only one chat (DESIGN.md 3.6.2, prototype figure 5). The general
 * conversation has no tabs and keeps the single tag.
 */
export function ChatTabs({ store, conv, place, onOpened }: ChatTabsProps) {
  const { t } = useTranslation();
  const key = conv.convKey;
  const handles = store.chatHandles(key);
  const current = store.currentChat(key);

  if (key === null || handles.length === 0) {
    return <SingleChatTag conv={conv} place={place} />;
  }

  const full = handles.length >= MAX_OPEN_CHATS;
  const alone = handles.length === 1;

  return (
    <div className="srx-ai__tabs">
      {handles.map((h) => (
        <ChatTab
          key={h}
          store={store}
          convKey={key}
          handle={h}
          active={h === current}
          place={place}
          alone={alone}
          // The last tab of an empty chat has nothing to close.
          closable={!(alone && store.getChat(key, h).chat?.items.length === 0)}
          onSwitch={() => store.switchChat(key, h)}
          onClose={() => void store.closeChat(key, h)}
        />
      ))}
      <NewChatButton
        disabled={full}
        onClick={() => void store.openChat(key).then(() => onOpened?.(), () => undefined)}
        label={t("ai.chatTabs.newChat")}
      />
    </div>
  );
}

/** One tab inside the multi-chat row. */
function ChatTab({
  store,
  convKey,
  handle,
  active,
  place,
  alone,
  closable,
  onSwitch,
  onClose,
}: {
  store: ConversationStore;
  convKey: string;
  handle: ChatHandle;
  active: boolean;
  place: string | null;
  /** The only tab: it carries the connection name, as the single tag did. */
  alone: boolean;
  closable: boolean;
  onSwitch: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const view = store.getChat(convKey, handle);
  const mark = chatMark(view);
  const title = chatTitle(view, t);
  const full = place !== null ? `${place} · ${title}` : title;
  // A lone tab names its connection; among several, the title tells them apart.
  const shown = alone ? full : title;
  const empty = view.chat === null || view.chat.items.length === 0;
  const running = mark === "running";
  const closeLabel = running ? t("ai.closeChatBusy") : t("ai.chatTabs.closeChat");

  const handleClose = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      onClose();
    },
    [onClose],
  );

  return (
    <span
      className={`srx-ai__chat${active ? " srx-ai__chat--active" : ""}`}
      title={alone && empty && place !== null ? place : full}
      role="tab"
      aria-label={title}
      aria-selected={active}
      tabIndex={active ? 0 : -1}
      onClick={active ? undefined : onSwitch}
      onKeyDown={active ? undefined : (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onSwitch();
        }
      }}
    >
      <span className="srx-ai__chatdot" data-state={DOT_STATE[mark]} aria-hidden="true" />
      <span className="srx-ai__chattitle" aria-hidden="true">
        {alone && empty && place !== null ? place : shown}
      </span>
      {closable && (
        <button
          type="button"
          className="srx-ai__chatx"
          title={closeLabel}
          aria-label={t("ai.chatTabs.closeChat")}
          disabled={running}
          onClick={handleClose}
        >
          <Icon name="close" size={12} />
        </button>
      )}
    </span>
  );
}

/** The "+" button at the end of the tab row. */
function NewChatButton({ onClick, label, disabled }: { onClick: () => void; label: string; disabled: boolean }) {
  return (
    <button
      type="button"
      className="srx-ai__chatnew"
      title={label}
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
    >
      <Icon name="plus" size={14} />
    </button>
  );
}

/**
 * The original single-chat tag, for backward compatibility.
 * Shows place + first message; hides entirely when the general conversation has no message.
 */
function SingleChatTag({ conv, place }: { conv: Conversation; place: string | null }) {
  const { t } = useTranslation();
  const first = conv.chat?.items.find((x) => x.kind === "user");
  const empty = conv.chat === null || first === undefined;
  if (empty && (conv.convKey === null || place === null)) {
    return null;
  }
  const text = first?.kind === "user" ? first.text.trim() : "";
  const message = empty ? null : text === "" ? t("ai.newChat") : text;
  const title = [place, message].filter((part) => part !== null).join(" · ");
  const label = conv.running ? t("ai.closeChatBusy") : t("ai.closeChat");
  return (
    <div className="srx-ai__tabs">
      <span className="srx-ai__chat" title={title}>
        <span className="srx-ai__chatdot" data-state={conv.running ? "running" : "idle"} aria-hidden="true" />
        <span className="srx-ai__chattitle" aria-hidden="true">
          {title}
        </span>
        {!empty && (
          <button
            type="button"
            className="srx-ai__chatx"
            title={label}
            aria-label={t("ai.closeChat")}
            disabled={conv.running}
            onClick={() => void conv.newChat()}
          >
            <Icon name="close" size={12} />
          </button>
        )}
      </span>
    </div>
  );
}