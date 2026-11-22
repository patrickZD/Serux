import "./ai.css";

import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { AiApi } from "./api";
import { liveHistoryApi, type HistoryApi } from "./history";
import { HistoryView } from "./HistoryView";
import { ConsentDialog } from "./ConsentDialog";
import { ExternalLinksProvider } from "./ExternalLinks";
import { MessageList } from "./MessageList";
import { useAnnouncement } from "./useAnnouncement";
import { useFrameCoalesced } from "./useFrameCoalesced";
import { useStickToBottom } from "./useStickToBottom";
import type { ChatState } from "./chatState";
import { useConversation, type Conversation } from "./useConversation";

export interface AiPanelProps {
  api: AiApi;
  /** The history list and resume; the live commands when not given. */
  history?: HistoryApi;
  /** The device of the selected tab, sent with a message; `null` when there is no tab. */
  device: string | null;
  /** The name of a device id, for the consent dialog; the id is shown when unknown. */
  deviceName?: (id: string) => string | null;
  /** At least one connection is open. */
  connectionOpen: boolean;
  /** Changes when the endpoints may have changed, so the empty state is checked again. */
  endpointsVersion: number;
  collapsed: boolean;
  onToggle: () => void;
  /** Opens the settings at the model endpoints section. */
  onOpenSettings: () => void;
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

function Header({
  conv,
  onToggle,
  onHistory,
}: {
  conv: Conversation;
  onToggle: () => void;
  onHistory: () => void;
}) {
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
        title={t("ai.history")}
        aria-label={t("ai.history")}
        onClick={onHistory}
      >
        <Icon name="history" size={14} />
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
  return (
    <div className="srx-ai__notes" aria-live="polite">
      {key !== null && <p className="srx-ai__status">{t(key)}</p>}
      {conv.opError !== null && (
        <p role="alert" className="srx-ai__error">
          {t(`ai.op.${conv.opError}`)}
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

function List({ conv }: { conv: Conversation }) {
  const { t } = useTranslation();
  const chat = useFrameCoalesced(conv.chat);
  const said = useAnnouncement(chat);
  const lastUser = [...(chat?.items ?? [])].reverse().find((x) => x.kind === "user")?.itemId ?? null;
  const stick = useStickToBottom(chat, lastUser);
  return (
    <div className="srx-ai__listwrap">
      <div
        className="srx-ai__list"
        role="region"
        aria-label={t("ai.conversation")}
        tabIndex={0}
        ref={stick.ref}
        onScroll={stick.onScroll}
        onWheel={stick.onWheel}
      >
        {chat !== null && (
          <ExternalLinksProvider>
            <MessageList chat={chat} onRetry={() => void conv.retry()} />
          </ExternalLinksProvider>
        )}
      </div>
      {/* Said when an item completes, never per token; the list above is not a live region. */}
      <div className="srx-ai__sr" aria-live="polite">
        {said}
      </div>
      {stick.away && (
        <button type="button" className="srx-ai__jump" onClick={stick.jump}>
          <Icon name="arrowDown" size={12} />
          {t("ai.toBottom")}
        </button>
      )}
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
  const conv = useConversation(props.api, props.device, props.connectionOpen, props.endpointsVersion);
  const [historyOpen, setHistoryOpen] = useState(false);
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
      <Header conv={conv} onToggle={props.onToggle} onHistory={() => setHistoryOpen(true)} />
      {conv.noEndpoint ? (
        <NoEndpoint onOpenSettings={props.onOpenSettings} />
      ) : (
        <>
          <List conv={conv} />
          <Notes conv={conv} />
          <NoConnection show={!conv.hasConnection} />
          <Composer conv={conv} />
        </>
      )}
      {historyOpen && (
        <HistoryView
          api={props.history ?? liveHistoryApi}
          device={props.device}
          deviceName={props.deviceName}
          running={conv.running}
          activeId={conv.chat?.conversation ?? null}
          onResumed={() => setHistoryOpen(false)}
          onClose={() => setHistoryOpen(false)}
        />
      )}
      {consent != null && (
        <ConsentDialog
          need={consent}
          deviceName={consent.deviceId === null ? null : props.deviceName?.(consent.deviceId)}
          onDone={() => conv.consentDone()}
        />
      )}
    </aside>
  );
}
