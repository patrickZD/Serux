import "./ai.css";

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { AiApi, Item } from "./api";
import { ConsentDialog } from "./ConsentDialog";
import type { ChatState } from "./chatState";
import { useConversation, type Conversation } from "./useConversation";

export interface AiPanelProps {
  api: AiApi;
  /** The device whose conversation this shows. */
  deviceId: string;
  /** The device has at least one connection open. */
  connectionOpen: boolean;
  /** Changes when the endpoints may have changed, so the empty state is checked again. */
  endpointsVersion: number;
  collapsed: boolean;
  onToggle: () => void;
  /** Opens the settings at the model endpoints section. */
  onOpenSettings: () => void;
}

/** One message of the list. Text goes in as a text node: model and device output is never markup (RL-15). */
function Message({ item }: { item: Item }) {
  const { t } = useTranslation();
  if (item.kind === "user" || item.kind === "assistant") {
    const mine = item.kind === "user";
    return (
      <div className={`srx-ai__msg srx-ai__msg--${item.kind}`}>
        <div className="srx-ai__who">{mine ? t("ai.you") : t("ai.assistant")}</div>
        <div className="srx-ai__text">{item.text}</div>
        {item.kind === "assistant" && item.interrupted && (
          <div className="srx-ai__flag">{t("ai.interrupted")}</div>
        )}
      </div>
    );
  }
  if (item.kind === "notice") {
    return (
      <div className="srx-ai__notice">
        {t(`ai.notice.${item.notice}`)}
        {item.notice === "switched" && item.text !== "" ? `: ${item.text}` : ""}
      </div>
    );
  }
  // Thinking blocks and tool cards are drawn by the streaming view (T58).
  return null;
}

/** The line above the box: what the turn is doing, or how it ended. */
function statusOf(chat: ChatState): string | null {
  if (chat.phase !== "idle") {
    return `ai.status.${chat.phase}`;
  }
  if (chat.outcome === "stopped") {
    return "ai.status.stopped";
  }
  return chat.outcome === "failed" ? "ai.status.failed" : null;
}

function Header({ conv, onToggle }: { conv: Conversation; onToggle: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__head">
      <span className="srx-ai__title">{t("ai.title")}</span>
      <span className="srx-ai__mode" title={t("ai.readOnlyTip")}>
        {t("ai.readOnly")}
      </span>
      <span className="srx-ai__endpoint">{conv.endpoint?.name ?? ""}</span>
      <button
        type="button"
        className="srx-ai__icon"
        title={t("ai.newChat")}
        aria-label={t("ai.newChat")}
        disabled={conv.chat === null}
        onClick={() => void conv.newChat()}
      >
        <Icon name="plus" size={14} />
      </button>
      <button
        type="button"
        className="srx-ai__icon"
        title={t("ai.fold")}
        aria-label={t("ai.fold")}
        onClick={onToggle}
      >
        <Icon name="aiPanelClose" size={14} />
      </button>
    </div>
  );
}

function Notes({ conv }: { conv: Conversation }) {
  const { t } = useTranslation();
  const chat = conv.chat;
  const key = chat === null ? null : statusOf(chat);
  const usage = chat?.usage;
  return (
    <div className="srx-ai__notes" aria-live="polite">
      {key !== null && <p className="srx-ai__status">{t(key)}</p>}
      {chat?.error != null && (
        <p role="alert" className="srx-ai__error">
          {t(`ai.error.${chat.error.kind}`)}
        </p>
      )}
      {conv.opError !== null && (
        <p role="alert" className="srx-ai__error">
          {t(`ai.op.${conv.opError}`)}
        </p>
      )}
      {usage != null && (
        <p className="srx-ai__usage">
          {t("ai.usage", {
            input: usage.inputTokens,
            output: usage.outputTokens,
            seconds: (usage.elapsedMs / 1000).toFixed(1),
          })}
        </p>
      )}
    </div>
  );
}

/** Said once per window session while no connection is open; the person can dismiss it. */
function NoConnection({ show }: { show: boolean }) {
  const { t } = useTranslation();
  const [dismissed, setDismissed] = useState(false);
  if (!show || dismissed) {
    return null;
  }
  return (
    <div className="srx-ai__info" role="status">
      <span>{t("ai.noConnection")}</span>
      <button
        type="button"
        className="srx-ai__icon"
        title={t("ai.dismiss")}
        aria-label={t("ai.dismiss")}
        onClick={() => setDismissed(true)}
      >
        <Icon name="close" size={12} />
      </button>
    </div>
  );
}

function Composer({ conv }: { conv: Conversation }) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState("");
  const locked = conv.running || conv.chat === null;
  const submit = async () => {
    if (!locked && (await conv.send(draft))) {
      setDraft("");
    }
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    // Enter while an input method is composing picks the candidate; it is not "send".
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void submit();
    }
  };
  return (
    <div className="srx-ai__composer">
      <textarea
        className="srx-ai__input"
        rows={3}
        value={draft}
        disabled={locked}
        placeholder={t("ai.placeholder")}
        aria-label={t("ai.placeholder")}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={onKeyDown}
      />
      <div className="srx-ai__bar">
        <span className="srx-ai__hint">{t("ai.hint")}</span>
        <Actions conv={conv} locked={locked} canSend={draft.trim() !== ""} onSend={() => void submit()} />
      </div>
    </div>
  );
}

function Actions({
  conv,
  locked,
  canSend,
  onSend,
}: {
  conv: Conversation;
  locked: boolean;
  canSend: boolean;
  onSend: () => void;
}) {
  const { t } = useTranslation();
  const chat = conv.chat;
  return (
    <>
      {chat?.canRetry && !locked && (
        <button type="button" className="srx-ai__act" onClick={() => void conv.retry()}>
          {t("ai.retry")}
        </button>
      )}
      {chat?.phase === "paused_at_step_limit" && (
        <button type="button" className="srx-ai__act" onClick={() => void conv.continueSteps()}>
          {t("ai.continue")}
        </button>
      )}
      {conv.running ? (
        <button type="button" className="srx-ai__act srx-ai__act--stop" onClick={() => void conv.stop()}>
          <Icon name="stop" size={12} />
          {t("ai.stop")}
        </button>
      ) : (
        <button
            type="button"
            className="srx-ai__send"
            aria-label={t("ai.send")}
            title={t("ai.send")}
            disabled={locked || !canSend}
            onClick={onSend}
          >
            <Icon name="send" size={14} />
          </button>
      )}
    </>
  );
}

function List({ items }: { items: readonly Item[] }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (el !== null) {
      el.scrollTop = el.scrollHeight;
    }
  }, [items]);
  return (
    <div className="srx-ai__list" ref={ref}>
      {items.length === 0 && <p className="srx-ai__empty">{t("ai.empty")}</p>}
      {items.map((item) => (
        <Message key={item.itemId} item={item} />
      ))}
    </div>
  );
}

function NoEndpoint({ onOpenSettings }: { onOpenSettings: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__none">
      <p>{t("ai.noEndpoint")}</p>
      <button type="button" className="srx-ai__act" onClick={onOpenSettings}>
        {t("ai.goSettings")}
      </button>
    </div>
  );
}

/**
 * The AI sidebar (DESIGN.md 3.6, F-AI-01): header, chat list, box. Holds chat
 * items only; terminal bytes never come here. Folded it is a thin rail with one
 * button, like the device bar. v0.2 is read-only: no permission switch.
 */
export function AiPanel(props: AiPanelProps) {
  const { t } = useTranslation();
  const conv = useConversation(props.api, props.deviceId, props.connectionOpen, props.endpointsVersion);
  if (props.collapsed) {
    return (
      <aside className="srx-ai srx-ai--rail" aria-label={t("ai.title")}>
        <button type="button" className="srx-ai__icon" title={t("ai.unfold")} aria-label={t("ai.unfold")} onClick={props.onToggle}>
          <Icon name="aiPanelOpen" size={16} />
        </button>
      </aside>
    );
  }
  const consent = conv.chat?.consent;
  return (
    <aside
      className="srx-ai"
      aria-label={t("ai.title")}
      onKeyDown={(e) => {
        // Esc stops the turn only from inside the panel; in the terminal it goes to the device.
        if (e.key === "Escape" && conv.running) {
          void conv.stop();
        }
      }}
    >
      <Header conv={conv} onToggle={props.onToggle} />
      {conv.noEndpoint ? (
        <NoEndpoint onOpenSettings={props.onOpenSettings} />
      ) : (
        <>
          <List items={conv.chat?.items ?? []} />
          <Notes conv={conv} />
          <NoConnection show={!conv.hasConnection} />
          <Composer key={props.deviceId} conv={conv} />
        </>
      )}
      {consent != null && (
        <ConsentDialog
          need={{ deviceId: props.deviceId, ...consent }}
          onDone={() => conv.consentDone()}
        />
      )}
    </aside>
  );
}
