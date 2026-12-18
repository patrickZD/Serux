import "./ai.css";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { AiApi, ConvKey, EndpointOption, WebAnswer } from "./api";
import { ApprovalStack } from "./ApprovalStack";
import { StopSummary } from "./StopSummary";
import { CurrentTaskRow } from "./CurrentTaskRow";
import { TodoList, useTodoOrder } from "./TodoList";
import { currentTaskOf, rememberRisks, type RiskByCall } from "./currentTask";
import { useApprovals, type Approvals } from "./useApprovals";
import { liveAttachApi, type AttachApi } from "./attachApi";
import { ImageSourceContext } from "./ImageThumb";
import { Composer } from "./Composer";
import { AsideBox } from "./AsideBox";
import { liveAsideApi, type AsideApi } from "./asideApi";
import { useAside } from "./useAside";
import { COMMANDS } from "./slashCommands";
import { liveHistoryApi, type HistoryApi } from "./history";
import { HistoryView } from "./HistoryView";
import { ModelPicker } from "./ModelPicker";
import { useSkills } from "./useSkills";
import { SkillDraftDrawer } from "./SkillDraftDrawer";
import { SkillExportSheet } from "./SkillExportSheet";
import { draftMemo, putDraftMemo, type DraftMemo } from "./skillDraft";
import { ExternalLinksProvider } from "./ExternalLinks";
import { PlatformHint } from "./PlatformHint";
import { MessageList } from "./MessageList";
import { liveCheckpointApi, type CheckpointApi } from "./checkpointApi";
import { useRollback, type Rollback } from "./useRollback";
import { useAnnouncement } from "./useAnnouncement";
import { useFrameCoalesced } from "./useFrameCoalesced";
import { useStickToBottom } from "./useStickToBottom";
import { useWaitingForModel } from "./waiting";
import { ChatTabs } from "./ChatTabs";
import { SuggestionBar } from "./SuggestionBar";
import type { ChatState } from "./chatState";
import { MAX_OPEN_CHATS, type ConversationStore } from "./conversationStore";
import type { MentionApi } from "./mention";
import type { ReferenceCard } from "./references";
import { useConversation, type Conversation } from "./useConversation";
import type { Choice } from "./feedback";
import type { QuestionReply } from "./question";
import { ModePill } from "./ModePill";
import type { ModeApi, ModeName } from "./modeApi";
import { SuggestHostProvider } from "./suggest";

export interface AiPanelProps {
  api: AiApi;
  /**
   * The window's conversations, one per tab (ADR-0062), and the key of the one to draw: the
   * selected tab's connection id, or `null` for the general conversation. Without a store the
   * panel keeps the general conversation only.
   */
  store?: ConversationStore;
  convKey?: ConvKey;
  /** The history list and resume; the live commands when not given. */
  history?: HistoryApi;
  /** The checkpoint commands of the rollback dot (T147); the live commands when not given. */
  checkpoints?: CheckpointApi;
  /** The device of the selected tab, sent with a message; `null` when there is no tab. */
  device: string | null;
  /** The endpoint saved for that device (F-DEV-07); `null` for the global default. */
  deviceEndpoint?: string | null;
  /** Saves the endpoint the person picked as that device's own. Not called without a device. */
  onRememberEndpoint?: (device: string, endpointId: string) => Promise<void>;
  /** The name of a device id, for the history list; `null` when unknown. */
  deviceName?: (id: string) => string | null;
  /** At least one connection is open. */
  connectionOpen: boolean;
  /** Changes when the endpoints may have changed, so the empty state is checked again. */
  endpointsVersion: number;
  collapsed: boolean;
  onToggle: () => void;
  /** Opens the settings at the model endpoints section. */
  onOpenSettings: () => void;
  /**
   * Quoted terminal text for the next message, when it is owned above (T60). Without it the cards
   * are the conversation's, kept per key in the store.
   */
  references?: readonly ReferenceCard[];
  onReferencesChange?: (next: ReferenceCard[]) => void;
  /** Takes the person to the quoted text in its terminal; `false` when there is no such terminal. */
  onJumpReference?: (card: ReferenceCard) => boolean;
  /**
   * The task timeline's "Go to terminal": shows the tab of `connection` and finds `text` in it;
   * `false` when that tab is not open. Given only for a tab whose actions are typed in its terminal.
   */
  onJumpTerminal?: (connection: string, text: string) => boolean;
  /**
   * The task timeline's "View in mirror bar" for an SSH exec action: opens the bottom panel of the
   * tab of `connection` and shows `callId` (DESIGN.md 3.6.4). Given only for an SSH tab.
   */
  onViewMirror?: (connection: string, callId: string) => void;
  /** Opens the timeline panel of the shown conversation (DESIGN.md 3.1.21); no button without it. */
  onTimeline?: () => void;
  /** The person asked to put the cursor in the box (Ask AI). */
  focusInput?: boolean;
  onFocusDone?: () => void;
  /** Reads session records for the `@` menu (T61); the app's own commands when not given. */
  mentionApi?: MentionApi;
  /** The commands of `/aside`; the real ones when not given (DESIGN.md 4.9.17 (f)). */
  asideApi?: AsideApi;
  /** Picks files and reports files dropped on the panel (DESIGN.md 4.17.5); the app's own when not given. */
  attachApi?: AttachApi;
  /**
   * Hands the window a function that stops the running turn (`false` when none runs), or `null`
   * when the panel goes away. The key (`ai.stop`, Esc by default) and the command palette run it;
   * the window decides when the key counts, so a changed key in the settings works (T65, RL-27).
   */
  registerStop?: (stop: (() => boolean) | null) => void;
  /** The open serial and SSH tabs the `@` menu may link to the chat (ADR-0069). */
  linkCandidates?: readonly { id: string; name: string }[];
  /** The tab name of a connection, for the step rows; `null` when it has no open tab. */
  connectionName?: (id: string) => string | null;
  /**
   * The permission mode of the device and the commands behind the "run" button (T141). Without
   * them the panel shows no buttons and keeps the read-only tag of v0.2.
   */
  modeApi?: ModeApi;
  mode?: ModeName | null;
  /** Sets the mode, from the pill in the title row. The toolstrip's button sets the same one. */
  onMode?: (mode: ModeName) => void;
  /** The selected tab's connection: where a suggested command would run. */
  connectionId?: string | null;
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

/**
 * The open conversation as a tag with a close button, like a tab. Closing is the
 * same call as "New chat": the conversation stays in the history and the panel is
 * empty again. It is not offered while a turn runs, and not for an empty chat.
 * The title is the bound connection's name, then the first message as text (RL-15):
 * `n210-ssh · 网关 ping 不通`; the general conversation says "General" (ADR-0062).
 * Reference cards alone give no message. A tab's empty conversation shows the name
 * only; the general one shows no tag until it has a message.
 */
function ChatTag({ conv, place }: { conv: Conversation; place: string | null }) {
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
        {/* Figure 2: a dot for the state of the turn, the title, then the close button. */}
        <span className="srx-ai__chatdot" data-state={conv.running ? "running" : "idle"} aria-hidden="true" />
        {/* The message is already in the list; a reader should not hear it twice. */}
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

function Header({
  conv,
  onToggle,
  onHistory,
  onTimeline,
  onNewChat,
  newChatFull,
  showReadOnly,
  mode,
  onMode,
}: {
  conv: Conversation;
  /** The header "+": a new chat tab on a terminal tab, a fresh chat otherwise. */
  onNewChat: () => void;
  /** The tab already has the most chats open: the "+" is greyed. */
  newChatFull: boolean;
  showReadOnly: boolean;
  onToggle: () => void;
  onHistory: () => void;
  onTimeline?: () => void;
  /** The permission mode of the selected device and how to change it; none without a device. */
  mode: ModeName | null;
  onMode?: (mode: ModeName) => void;
}) {
  const { t } = useTranslation();
  // Figure 5: title, mode, then history, new and fold at the right end. The model is
  // named by the picker above the box, so the header does not repeat it.
  return (
    <div className="srx-ai__head">
      <span className="srx-ai__title">{t("ai.title")}</span>
      {showReadOnly && (
        <span className="srx-ai__mode" title={t("ai.readOnlyTip")}>
          {t("ai.readOnly")}
        </span>
      )}
      {onMode !== undefined && <ModePill mode={mode ?? null} onPick={onMode} />}
      <div className="srx-ai__acts">
        {onTimeline !== undefined && (
          <button
            type="button"
            className="srx-ai__icon"
            title={t("tl.open")}
            aria-label={t("tl.open")}
            onClick={onTimeline}
          >
            <Icon name="timeline" size={14} />
          </button>
        )}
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
          title={t("ai.newChat")}
          aria-label={t("ai.newChat")}
          disabled={conv.chat === null || newChatFull}
          onClick={onNewChat}
        >
          <Icon name="plus" size={14} />
        </button>
        <button type="button" className="srx-ai__icon" title={t("ai.fold")} aria-label={t("ai.fold")} onClick={onToggle}>
          <Icon name="aiPanelClose" size={14} />
        </button>
      </div>
    </div>
  );
}

function Notes({ conv, model, editLast }: { conv: Conversation; model: string; editLast: (() => Promise<void>) | null }) {
  const { t } = useTranslation();
  const chat = conv.chat;
  const waiting = useWaitingForModel(chat);
  // "Answering" is only true once text arrives; a quiet stretch says what is really going on.
  const key = chat === null ? null : waiting ? "ai.status.waiting" : statusOf(chat);
  return (
    <div className="srx-ai__notes" aria-live="polite">
      {key !== null && (
        <p className="srx-ai__status">
          {t(key)}
          {editLast !== null && (
            <button type="button" className="srx-ai__act srx-ai__notice-act" onClick={() => void editLast()}>
              {t("ai.editLast")}
            </button>
          )}
        </p>
      )}
      {conv.opError !== null && (
        <p role="alert" className="srx-ai__error">
          {t(`ai.op.${conv.opError}`, { model: model === "" ? t("ref.file.no_model") : model })}
        </p>
      )}
    </div>
  );
}

/**
 * A state, not a message (maintainer 2026-11-25): a small chip beside the model
 * picker while no device connection is open. It goes when one opens, so there is
 * nothing to close. The chat works either way.
 */
function NoDevice() {
  const { t } = useTranslation();
  return (
    <span className="srx-ai__nodev" role="status" title={t("ai.noConnectionTip")}>
      <Icon name="unplug" size={12} />
      {t("ai.noConnection")}
    </span>
  );
}

function List({
  conv,
  scrollKey,
  help,
  connectionName,
  awaitingCalls,
  rollback,
  nextModel,
  onChangeModel,
}: {
  conv: Conversation;
  /** Identifies the current chat tab for scroll-position save/restore. */
  scrollKey?: string;
  rollback: Rollback;
  help: boolean;
  connectionName?: (id: string) => string | null;
  awaitingCalls: Approvals["awaitingCalls"];
  nextModel: string | null;
  onChangeModel: () => void;
}) {
  const { t } = useTranslation();
  const chat = useFrameCoalesced(conv.chat);
  const said = useAnnouncement(chat);
  const lastUser = [...(chat?.items ?? [])].reverse().find((x) => x.kind === "user")?.itemId ?? null;
  const stick = useStickToBottom(chat, lastUser, scrollKey);
  // One function each for the life of the list, so the cards are not drawn again with each render.
  const convRef = useRef(conv);
  convRef.current = conv;
  const namesRef = useRef(connectionName);
  namesRef.current = connectionName;
  const answerWeb = useCallback(
    (callId: string, answer: WebAnswer) => void convRef.current.answerWeb(callId, answer),
    [],
  );
  const answerPdfPassword = useCallback(
    (callId: string, password: string | null) => void convRef.current.answerPdfPassword(callId, password),
    [],
  );
  const answerUserAction = useCallback(
    (callId: string, done: boolean, text: string) => void convRef.current.answerUserAction(callId, done, text),
    [],
  );
  const answerQuestion = useCallback(
    (callId: string, reply: QuestionReply) => convRef.current.answerQuestion(callId, reply),
    [],
  );
  const rate = useCallback((itemId: number, choice: Choice) => convRef.current.rate(itemId, choice), []);
  // The Stop of a running step is the same action as the button under the box and Esc (RL-05).
  const stop = useCallback(() => void convRef.current.stop(), []);
  const nameOf = useCallback((id: string) => namesRef.current?.(id) ?? null, []);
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
            <MessageList
              chat={chat}
              onRetry={() => void conv.retry()}
              onAnswerWeb={answerWeb}
              onAnswerPdfPassword={answerPdfPassword}
              onAnswerUserAction={answerUserAction}
              onAnswerQuestion={answerQuestion}
              nextModel={nextModel}
              onChangeModel={onChangeModel}
              ratings={conv.ratings}
              onRate={rate}
              onNewChat={() => void conv.newChat()}
              onContinueAnswer={() => void conv.send(t("ai.continueAnswerMessage"))}
              onStop={stop}
              connectionName={nameOf}
              awaitingCalls={awaitingCalls}
              rollback={rollback}
            />
          </ExternalLinksProvider>
        )}
        {conv.stopList !== null && <StopSummary items={conv.stopList} />}
        {help && <HelpNote />}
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

/** `/help`: lives in the window only; it is not an item of the conversation and is not saved. */
function HelpNote() {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__notice">
      <p>{t("ai.slash.helpTitle")}</p>
      {COMMANDS.map((c) => (
        <p key={c.name}>{`/${c.name}: ${t(c.descKey)}`}</p>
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
      <PlatformHint />
    </div>
  );
}

/** The endpoints the picker lists; read again when the configured endpoints change. */
function useEndpointOptions(api: AiApi, version: number): EndpointOption[] {
  const [options, setOptions] = useState<EndpointOption[]>([]);
  useEffect(() => {
    let alive = true;
    api
      .endpointOptions()
      .then((list) => alive && setOptions(list))
      .catch(() => alive && setOptions([]));
    return () => {
      alive = false;
    };
  }, [api, version]);
  return options;
}

/** A turn is waiting on an `ask_user` card, so the model picker stays usable. */
function questionWaiting(chat: ChatState | null): boolean {
  return (chat?.items ?? []).some(
    (item) =>
      item.kind === "tool_call" &&
      item.name === "ask_user" &&
      item.state === "asking" &&
      item.ask?.kind === "questions",
  );
}

/**
 * The AI sidebar (DESIGN.md 3.6, F-AI-01): header, chat list, box. Holds chat
 * items only; terminal bytes never come here. Folded it is a thin rail with one
 * button, like the device bar. v0.2 is read-only: no permission switch.
 */
export function AiPanel(props: AiPanelProps) {
  const { t } = useTranslation();
  const binding = props.store === undefined ? undefined : { store: props.store, key: props.convKey ?? null };
  const conv = useConversation(props.api, props.device, props.connectionOpen, props.endpointsVersion, binding);
  // On a terminal tab the header "+" opens another chat tab (DESIGN.md 3.6.2); the general
  // conversation has no tabs, so there it starts over.
  const tabKey = props.store !== undefined && conv.convKey !== null ? conv.convKey : null;
  const chatTabsFull = tabKey !== null && props.store !== undefined
    && props.store.chatHandles(tabKey).length >= MAX_OPEN_CHATS;
  // A "+" on an empty chat opens nothing (the empty chat already is the new one), so it
  // answers by putting the cursor in the input instead (maintainer 2026-12-10).
  const [focusAsked, setFocusAsked] = useState(false);
  const askFocus = useCallback(() => setFocusAsked(true), []);
  const focusDone = useCallback(() => {
    setFocusAsked(false);
    props.onFocusDone?.();
  }, [props.onFocusDone]);
  const newChat = () => {
    if (tabKey !== null && props.store !== undefined) {
      void props.store.openChat(tabKey).then(askFocus, () => undefined);
    } else {
      void conv.newChat();
    }
  };
  const references = props.references ?? conv.references;
  const onReferencesChange = props.references === undefined ? conv.setReferences : props.onReferencesChange;
  // Scroll key: identifies the current chat tab so the scroll position is saved/restored.
  const chatHandle = tabKey !== null && props.store !== undefined
    ? props.store.currentChat(tabKey)
    : null;
  const scrollKey = tabKey !== null && chatHandle !== null
    ? `${tabKey}\0${chatHandle}`
    : undefined;
  // `null` is closed; the text goes into the search box (`/resume words`).
  const [historyQuery, setHistoryQuery] = useState<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  // The model chosen while an ask_user card is open. The backend switches
  // after the card has a result, so the window remembers the choice itself.
  const [noted, setNoted] = useState<EndpointOption | null>(null);
  const options = useEndpointOptions(props.api, props.endpointsVersion);
  const { skills, refresh: refreshSkills } = useSkills(props.api);
  // T195: whether the shown conversation has a finished answer to draft from, and the open
  // "save as Skill" drawer. The draft itself lives in the conversation's memory (ADR-0074 D7).
  const [draftReady, setDraftReady] = useState(false);
  const [draftFor, setDraftFor] = useState<{ conversationId: string; memo: DraftMemo; autoGenerate: boolean } | null>(null);
  const [exportName, setExportName] = useState<string | null>(null);
  const draftIdRef = useRef<string | null>(null);
  draftIdRef.current = draftFor?.conversationId ?? null;
  const keepMemo = useCallback((memo: DraftMemo) => {
    const id = draftIdRef.current;
    if (id !== null) {
      putDraftMemo(id, memo);
    }
  }, []);
  const skillKey = conv.convKey;
  const refreshDraftReady = useCallback(() => {
    props.api.skillDraftReady(skillKey).then(setDraftReady, () => setDraftReady(false));
  }, [props.api, skillKey]);
  const onSkillsNeeded = useCallback(() => {
    refreshSkills();
    refreshDraftReady();
  }, [refreshSkills, refreshDraftReady]);
  // A Skill picked in the model picker puts `/<name>` in the box, like a pick from the `/` menu.
  const [picked, setPicked] = useState<{ text: string; id: number } | null>(null);
  const [pickedLast, setPickedLast] = useState(false);
  const approvals = useApprovals(conv);
  // A card closes when it is answered but its action goes on, so the level is kept by call.
  const [risks, setRisks] = useState<RiskByCall>({});
  useEffect(() => setRisks((known) => rememberRisks(known, approvals.cards)), [approvals.cards]);
  const task = useMemo(() => currentTaskOf(conv.chat?.items ?? [], risks), [conv.chat?.items, risks]);
  // The window calls the newest `conv`, so the function handed over is made once.
  const convRef = useRef(conv);
  convRef.current = conv;
  const panelRef = useRef<HTMLElement>(null);
  const { registerStop } = props;
  useEffect(() => {
    registerStop?.(() => {
      if (!convRef.current.running) {
        return false;
      }
      void convRef.current.stop();
      return true;
    });
    return () => registerStop?.(null);
  }, [registerStop]);
  const [help, setHelp] = useState(false);
  // One side question at a time; it goes with its conversation (DESIGN.md 4.9.17 (f)).
  const aside = useAside(conv.convKey, props.asideApi ?? liveAsideApi);
  const historyApi = props.history ?? liveHistoryApi;
  const rollback = useRollback(props.checkpoints ?? liveCheckpointApi, conv);
  // The newer of the two texts for the box: a rollback's, or a Skill's.
  const rollbackId = rollback.prefill?.id ?? 0;
  useEffect(() => {
    if (rollbackId !== 0) {
      setPickedLast(false);
    }
  }, [rollbackId]);
  const pickSkill = (name: string) => {
    setPickerOpen(false);
    setPicked((was) => ({ text: `/${name} `, id: (was?.id ?? 1_000_000) + 1 }));
    setPickedLast(true);
  };
  const conversationId = conv.chat?.conversation ?? null;
  // The help note belongs to the conversation it was asked in.
  useEffect(() => setHelp(false), [conversationId]);
  // The drawer, the export sheet and the draft-ready answer belong to one conversation.
  useEffect(() => {
    setDraftReady(false);
    setDraftFor(null);
    setExportName(null);
  }, [conversationId]);
  const openDraft = () => {
    if (conversationId === null) {
      return;
    }
    const existing = draftMemo(conversationId);
    if (existing !== null) {
      setDraftFor({ conversationId, memo: existing, autoGenerate: false });
    } else {
      const fresh: DraftMemo = { text: "", clean: "", savedName: null };
      putDraftMemo(conversationId, fresh);
      setDraftFor({ conversationId, memo: fresh, autoGenerate: true });
    }
  };
  // The cards belong to the conversation they were collected for: a new or resumed one starts
  // without them. Another tab's conversation is not a replacement (ADR-0062); the store empties
  // the cards it keeps itself, so this is for cards owned above.
  const seen = useRef<{ key: ConvKey; id: string | null }>({ key: conv.convKey, id: null });
  useEffect(() => {
    const was = seen.current;
    const sameKey = was.key === conv.convKey;
    if (sameKey && was.id !== null && conversationId !== null && conversationId !== was.id) {
      props.onReferencesChange?.([]);
    }
    seen.current = { key: conv.convKey, id: conversationId ?? (sameKey ? was.id : null) };
    // Only a change of the conversation clears; the callback is not a trigger.
  }, [conversationId, conv.convKey]);
  // The endpoint in use: the conversation's, else the one saved for the device, else the default.
  const saved = options.find((o) => o.id === props.deviceEndpoint);
  const current = conv.chat?.endpoint ?? saved ?? conv.endpoint;
  const asking = questionWaiting(conv.chat);
  const shown = asking && noted !== null ? noted : current;
  useEffect(() => {
    if (!asking) {
      setNoted(null);
    }
  }, [asking]);
  // Where the thumbnails and previews of this tab's images come from (ADR-0063 I7).
  const imageApi = props.attachApi ?? liveAttachApi;
  const imageKey = conv.convKey;
  const imageSource = useMemo(() => ({ load: (id: string) => imageApi.image(imageKey, id) }), [imageApi, imageKey]);
  // Todo list reordering and execute-now (DESIGN.md 4.9.17 (e) interactive).
  const modelTodos = conv.chat?.todos ?? [];
  const { orderedTodos, reorder: reorderTodos } = useTodoOrder(modelTodos);
  const handleExecuteTodo = useCallback(
    async (todo: { id: string; content: string }) => {
      if (convRef.current.running) {
        await convRef.current.stop();
      }
      // Send a message asking the AI to execute the specific todo item.
      await convRef.current.send(todo.content);
    },
    [],
  );
  const pick = (id: string) => {
    setPickerOpen(false);
    void conv.switchEndpoint(id).then((done) => {
      if (!done) {
        return;
      }
      if (questionWaiting(conv.chat)) {
        const option = options.find((o) => o.id === id);
        if (option !== undefined) {
          setNoted(option);
        }
      }
      if (props.device !== null) {
        // The switch itself worked; a device that could not be saved only forgets the choice.
        void Promise.resolve(props.onRememberEndpoint?.(props.device, id)).catch(() => undefined);
      }
    });
  };
  if (props.collapsed) {
    return (
      <aside className="srx-ai srx-ai--rail" aria-label={t("ai.title")}>
        <button type="button" className="srx-ai__icon" title={t("ai.unfold")} aria-label={t("ai.unfold")} onClick={props.onToggle}>
          <Icon name="aiPanelOpen" size={16} />
        </button>
      </aside>
    );
  }
  const host =
    props.modeApi === undefined
      ? null
      : { api: props.modeApi, mode: props.mode ?? null, key: conv.convKey };
  return (
    <SuggestHostProvider host={host}>
    <ImageSourceContext.Provider value={imageSource}>
    {/* `data-focus-scope="ai"`: the window runs `ai.stop` for keys pressed in here only; in the
        terminal Esc goes to the device. */}
    <aside ref={panelRef} className="srx-ai" aria-label={t("ai.title")} data-focus-scope="ai">
      <Header
        conv={conv}
        onToggle={props.onToggle}
        onHistory={() => setHistoryQuery("")}
        onTimeline={props.onTimeline}
        onNewChat={newChat}
        newChatFull={chatTabsFull}
        showReadOnly={props.modeApi === undefined}
        mode={props.mode ?? null}
        onMode={props.onMode}
      />
      {props.store !== undefined ? (
        <ChatTabs
          store={props.store}
          conv={conv}
          place={conv.convKey === null ? t("ai.general") : (props.connectionName?.(conv.convKey) ?? null)}
          onOpened={askFocus}
        />
      ) : (
        <ChatTag
          conv={conv}
          place={conv.convKey === null ? t("ai.general") : (props.connectionName?.(conv.convKey) ?? null)}
        />
      )}
      {conv.noEndpoint ? (
        <NoEndpoint onOpenSettings={props.onOpenSettings} />
      ) : (
        <>
          <List
            conv={conv}
            scrollKey={scrollKey}
            rollback={rollback}
            help={help}
            connectionName={props.connectionName}
            awaitingCalls={approvals.awaitingCalls}
            nextModel={asking && noted !== null ? noted.model : null}
            onChangeModel={() => setPickerOpen(true)}
          />
          <Notes conv={conv} model={current?.model ?? ""} editLast={rollback.editLast} />
          {aside.view !== null && (
            <AsideBox
              view={aside.view}
              onClose={aside.close}
              onStop={aside.stop}
              onAnswerWeb={aside.answerWeb}
              onCopy={(text) => void navigator.clipboard?.writeText(text)}
            />
          )}
          <ApprovalStack approvals={approvals} connectionName={props.connectionName} />
          {conv.running && (
            <CurrentTaskRow
              task={task}
              target={conv.convKey === null ? null : (props.connectionName?.(conv.convKey) ?? null)}
              onStop={() => void conv.stop()}
            />
          )}
          {(conv.running || orderedTodos.length > 0) && (
            <TodoList
              todos={orderedTodos}
              onExecute={handleExecuteTodo}
              onReorder={reorderTodos}
            />
          )}
          <SuggestionBar conv={conv} />
          <Composer
            conv={conv}
            panelRef={panelRef}
            references={references}
            onReferencesChange={onReferencesChange}
            onJump={props.onJumpReference}
            focusInput={props.focusInput === true || focusAsked}
            onFocusDone={focusDone}
            prefill={pickedLast ? picked : rollback.prefill}
            skills={skills}
            onSkillsNeeded={onSkillsNeeded}
            skillDraftReady={draftReady}
            onGenerateSkill={openDraft}
            onExportSkill={(skill) => setExportName(skill.name)}
            device={props.device}
            mentionApi={props.mentionApi}
            linkApi={props.store === undefined ? undefined : props.api}
            linkChat={chatHandle}
            linkCandidates={props.linkCandidates}
            connectionOpen={props.connectionName === undefined ? undefined : (id) => props.connectionName?.(id) != null}
            attachApi={props.attachApi}
            actions={{
              openHistory: setHistoryQuery,
              openModels: () => setPickerOpen(true),
              showHelp: () => setHelp(true),
              askAside: (question) => void aside.ask(question),
            }}
            picker={
              <>
                <ModelPicker
                  options={options}
                  current={shown}
                  open={pickerOpen}
                  disabled={conv.running && !asking}
                  onOpenChange={(open) => {
                    setPickerOpen(open);
                    if (open) {
                      refreshSkills();
                    }
                  }}
                  onPick={pick}
                  skills={skills}
                  onPickSkill={pickSkill}
                />
                {!conv.hasConnection && <NoDevice />}
              </>
            }
          />
        </>
      )}
      {historyQuery !== null && (
        <HistoryView
          api={historyApi}
          initialQuery={historyQuery}
          device={props.device}
          deviceName={props.deviceName}
          convKey={conv.convKey}
          running={conv.running}
          activeId={conv.chat?.conversation ?? null}
          onResumed={() => setHistoryQuery(null)}
          onClose={() => setHistoryQuery(null)}
        />
      )}
      {draftFor !== null && (
        <SkillDraftDrawer
          key={draftFor.conversationId}
          api={props.api}
          convKey={skillKey}
          conversationId={draftFor.conversationId}
          memo={draftFor.memo}
          autoGenerate={draftFor.autoGenerate}
          onMemo={keepMemo}
          onClose={() => setDraftFor(null)}
          onSaved={refreshSkills}
        />
      )}
      {exportName !== null && (
        <SkillExportSheet
          api={props.api}
          convKey={skillKey}
          name={exportName}
          onClose={() => setExportName(null)}
        />
      )}
    </aside>
    </ImageSourceContext.Provider>
    </SuggestHostProvider>
  );
}
