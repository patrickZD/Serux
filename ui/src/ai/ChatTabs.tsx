// Multi-chat tab row for a terminal connection (DESIGN.md §3.6.2, T175).
// When only one chat exists (handle 0), falls back to the same single-tab look as the
// old ChatTag. With more than one, each chat gets its own tab with a state dot and
// close button, plus a "+" to open another up to MAX_OPEN_CHATS.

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
}

/**
 * When only one chat with no messages exists: show the old single-tab layout (place name + dot).
 * When messages exist or multiple chats: show the full tab row.
 */
export function ChatTabs({ store, conv, place }: ChatTabsProps) {
  const { t } = useTranslation();
  const key = conv.convKey;
  const handles = store.chatHandles(key);
  const current = store.currentChat(key);

  // General conversation (key null) or no group: delegate to single-tab.
  if (key === null || handles.length === 0) {
    return <SingleChatTag conv={conv} place={place} />;
  }

  // Single chat with no message yet: show the compact tag.
  if (handles.length === 1) {
    return <SingleChatTag conv={conv} place={place} />;
  }

  // Multiple chats: render a tab per handle.
  const canOpen = handles.length < MAX_OPEN_CHATS;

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
          onSwitch={() => store.switchChat(key, h)}
          onClose={() => void store.closeChat(key, h)}
        />
      ))}
      {canOpen && (
        <NewChatButton
          onClick={() => void store.openChat(key)}
          label={t("ai.chatTabs.newChat")}
        />
      )}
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
  onSwitch,
  onClose,
}: {
  store: ConversationStore;
  convKey: string;
  handle: ChatHandle;
  active: boolean;
  place: string | null;
  onSwitch: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const view = store.getChat(convKey, handle);
  const mark = chatMark(view);
  const title = chatTitle(view, t);
  const full = place !== null ? `${place} · ${title}` : title;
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
      title={full}
      role="tab"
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
        {title}
      </span>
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
    </span>
  );
}

/** The "+" button at the end of the tab row. */
function NewChatButton({ onClick, label }: { onClick: () => void; label: string }) {
  return (
    <button
      type="button"
      className="srx-ai__chatnew"
      title={label}
      aria-label={label}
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