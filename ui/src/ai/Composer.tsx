import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { Splitter } from "../shell/Splitter";
import { Icon } from "../theme/Icon";
import { QueueList } from "./QueueList";
import { isAction } from "./actionStatus";
import { liveAttachApi, type AttachApi } from "./attachApi";
import type { ChatState } from "./chatState";
import { useComposerHeight } from "./composerHeight";
import { ImageConfirm } from "./ImageConfirm";
import { LargeSendConfirm } from "./LargeSendConfirm";
import { useLinks, MAX_LINKED, type LinkCandidate } from "./useLinks";
import type { AiApi } from "./api";
import { liveMentionApi, stripMention, CONTEXT_CONFIRM_BYTES, type MentionApi } from "./mention";
import { MentionMenu, mentionOptionId } from "./MentionMenu";
import { ReferenceCard } from "./ReferenceCard";
import { sameCard, type ReferenceCard as Card } from "./references";
import { SkillsMenu, skillsRowCount, skillsRowId } from "./SkillsMenu";
import { SlashMenu, entryName, slashOptionId, type MenuEntry } from "./SlashMenu";
import { menuItems, parseSubmit, type CommandName } from "./slashCommands";
import { loadable, menuSkills, type SkillView } from "./skills";
import type { Conversation } from "./useConversation";
import { useAttach } from "./useAttach";
import { useGuardedSend } from "./useGuardedSend";
import { useMention } from "./useMention";

/** What the commands that need the panel do. The others go straight to the conversation. */
export interface ComposerActions {
  /** `/resume`, with the words after it for the search box. */
  openHistory: (query: string) => void;
  /** `/model`. */
  openModels: () => void;
  /** `/aside <question>`: a read-only question that stays out of the chat. */
  askAside: (question: string) => void;
  /** `/help`. */
  showHelp: () => void;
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
      {conv.running && commandRunning(chat) && (
        <button type="button" className="srx-ai__act srx-ai__act--stop" onClick={() => void conv.stop(true)}>
          {t("ai.stopInterrupt")}
        </button>
      )}
      {conv.running && (
        <button type="button" className="srx-ai__act srx-ai__act--stop" onClick={() => void conv.stop()}>
          <Icon name="stop" size={12} />
          {t("ai.stop")}
        </button>
      )}
      {/* While a turn runs, Send queues the message (DESIGN.md 4.9.17 (d)). */}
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
    </>
  );
}

const NO_CANDIDATES: readonly LinkCandidate[] = [];
const NO_LINK_API: Pick<AiApi, "link" | "unlink" | "linked"> = {
  link: async () => {},
  unlink: async () => {},
  linked: async () => [],
};

/**
 * The chat box (DESIGN.md 3.6, 4.9.13). A line that starts with `/` and has no
 * whitespace before the cursor opens the command menu. While a turn runs the
 * box still takes `/` commands; plain text goes to the backend, which answers
 * `busy`, and stays in the box.
 */
export function Composer({
  conv,
  actions,
  picker,
  references = [],
  onReferencesChange,
  onJump,
  focusInput = false,
  onFocusDone,
  prefill = null,
  device = null,
  mentionApi = liveMentionApi,
  connectionOpen,
  linkApi,
  linkChat = null,
  linkCandidates = NO_CANDIDATES,
  attachApi = liveAttachApi,
  panelRef,
  skills = [],
  onSkillsNeeded,
  skillDraftReady = false,
  onGenerateSkill,
  onExportSkill,
}: {
  /** The Skills on disk, read by the panel (T163). Below the commands in the `/` menu. */
  skills?: readonly SkillView[];
  /** The `/` menu opened: the panel reads the Skills again. */
  onSkillsNeeded?: () => void;
  /** The conversation has a finished answer: the `/skills` draft entry works (T195, ADR-0074 D5). */
  skillDraftReady?: boolean;
  /** The person picked "draft a Skill from this conversation" in `/skills`. */
  onGenerateSkill?: () => void;
  /** The person picked "export" on a personal Skill row in `/skills`. */
  onExportSkill?: (skill: SkillView) => void;
  /** The AI panel: the input box is never taller than 60 % of it (DESIGN.md 3.6). */
  panelRef?: RefObject<HTMLElement | null>;
  /** The device of the selected tab: `@` quotes this device's connections (T61). */
  device?: string | null;
  mentionApi?: MentionApi;
  /** Whether a connection still has its tab, for the `@` menu; absent means every one does. */
  connectionOpen?: (id: string) => boolean;
  /** Links another tab to this chat from the `@` menu (ADR-0069); absent: the menu has no link rows. */
  linkApi?: Pick<AiApi, "link" | "unlink" | "linked">;
  /** The chat handle of the tab's conversation the links belong to. */
  linkChat?: number | null;
  /** The open serial and SSH tabs of the window other than this chat's own. */
  linkCandidates?: readonly LinkCandidate[];
  /** Picks files and reports files dropped on the panel (DESIGN.md 4.17.5). */
  attachApi?: AttachApi;
  conv: Conversation;
  actions: ComposerActions;
  /** The model picker, drawn above the box. */
  picker?: ReactNode;
  /** Quoted terminal text waiting to be sent with the next message (T60). */
  references?: readonly Card[];
  onReferencesChange?: (next: Card[]) => void;
  /** Takes the person to the quoted text in the terminal; `false` when it cannot (the connection is closed). */
  onJump?: (card: Card) => boolean;
  /** Put the cursor in the box, once; `onFocusDone` is called after. */
  focusInput?: boolean;
  onFocusDone?: () => void;
  /** Text to put in the box, such as the message a rollback went back to; a new `id` puts it again. */
  prefill?: { text: string; id: number } | null;
}) {
  const { t } = useTranslation();
  const ids = useId();
  // The draft is the conversation's (one per tab, DESIGN.md 3.6), so a switch of tabs and back keeps it.
  const { draft, setDraft } = conv;
  const [cursor, setCursor] = useState(0);
  const [active, setActive] = useState(0);
  // The draft the person closed the menu on; any other text opens it again.
  const [closedOn, setClosedOn] = useState<string | null>(null);
  const [unknown, setUnknown] = useState<string | null>(null);
  // The `/skills` list: the highlighted row, or null when it is closed.
  const [skillsAt, setSkillsAt] = useState<number | null>(null);
  const [jumpFailed, setJumpFailed] = useState(false);
  // The message waits for the person's yes to its images (ADR-0063 I2).
  const [askImages, setAskImages] = useState<string | null>(null);
  // The Skill of the message that waits for that yes.
  const [askSkill, setAskSkill] = useState<string | undefined>(undefined);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const noPanel = useRef<HTMLElement | null>(null);
  const composerRef = useRef<HTMLDivElement>(null);
  const boxHeight = useComposerHeight(panelRef ?? noPanel);
  const prefillId = prefill?.id ?? 0;
  useEffect(() => {
    if (prefill !== null) {
      setDraft(prefill.text);
      setCursor(prefill.text.length);
      inputRef.current?.focus();
    }
    // Only a new id puts the text; the same text again after edits would overwrite them.
  }, [prefillId]);
  useEffect(() => {
    if (focusInput) {
      inputRef.current?.focus();
      onFocusDone?.();
    }
  }, [focusInput, onFocusDone]);
  const guard = useGuardedSend(conv);
  const convKey = conv.convKey;
  useEffect(() => {
    // Another tab's conversation: the menus, notes and a pending size question were about the last one.
    setCursor(draft.length);
    setActive(0);
    setClosedOn(null);
    setUnknown(null);
    setJumpFailed(false);
    guard.cancel();
    guard.clearProblem();
    // Only a change of key resets; the draft read here is the new key's.
  }, [convKey]);
  const locked = conv.chat === null;
  // The commands first, then the Skills; a Skill is never mixed into the commands (slashCommands.ts).
  const entries: MenuEntry[] = [
    ...(menuItems(draft, cursor) ?? []).map((command): MenuEntry => ({ kind: "command", command })),
    ...menuSkills(draft, cursor, skills).map((skill): MenuEntry => ({ kind: "skill", skill })),
  ];
  const items = entries.length > 0 && closedOn !== draft ? entries : null;
  const current = items?.[Math.min(active, items.length - 1)];
  const menuOpen = items !== null;
  useEffect(() => {
    if (menuOpen) {
      onSkillsNeeded?.();
    }
    // Reading again is for the moment the menu opens, not for each key typed in it.
  }, [menuOpen]);

  const edit = (value: string, at: number) => {
    setDraft(value);
    setCursor(at);
    setActive(0);
    setUnknown(null);
    setSkillsAt(null);
  };
  // The chips of figure 5: `@` goes where the cursor is, `/` only opens a message, because a
  // command is the first word of it.
  const startWith = (mark: "@" | "/") => {
    const box = inputRef.current;
    const at = box?.selectionStart ?? draft.length;
    if (mark === "@") {
      edit(`${draft.slice(0, at)}@${draft.slice(at)}`, at + 1);
    } else if (draft === "") {
      edit("/", 1);
    }
    box?.focus();
    window.requestAnimationFrame(() => box?.setSelectionRange(mark === "@" ? at + 1 : 1, mark === "@" ? at + 1 : 1));
  };
  const attach = useAttach({
    api: attachApi,
    cards: references,
    onCards: (next) => onReferencesChange?.(next),
    panelRef: panelRef ?? noPanel,
    convKey,
  });
  const links = useLinks(linkApi ?? NO_LINK_API, conv.convKey, linkApi === undefined ? null : linkChat, linkCandidates);
  const mention = useMention({
    api: mentionApi,
    links,
    onLinked: (at) => {
      const next = stripMention(draft, cursor, at.start);
      edit(next.draft, next.cursor);
    },
    isOpen: connectionOpen,
    device,
    draft,
    cursor,
    enabled: items === null,
    onCard: (card, at) => {
      const next = stripMention(draft, cursor, at.start);
      edit(next.draft, next.cursor);
      onReferencesChange?.([...references.filter((c) => !sameCard(c, card)), card]);
    },
  });
  const sent = () => {
    // The cards go with the message; a refused send keeps both the text and the cards.
    edit("", 0);
    onReferencesChange?.([]);
  };
  const run = (name: CommandName, arg: string) => {
    edit("", 0);
    if (name === "new") {
      void conv.newChat();
    } else if (name === "stop") {
      void conv.stop();
    } else if (name === "resume") {
      actions.openHistory(arg);
    } else if (name === "model") {
      actions.openModels();
    } else if (name === "skills") {
      onSkillsNeeded?.();
      setSkillsAt(0);
    } else if (name === "aside") {
      if (arg !== "") {
        actions.askAside(arg);
      }
    } else {
      actions.showHelp();
    }
  };
  const submit = async () => {
    const what = parseSubmit(draft, loadable(skills).map((s) => s.name));
    if (what.kind === "command") {
      run(what.name, what.arg);
    } else if (what.kind === "unknown") {
      setUnknown(what.word);
    } else if ((what.kind === "text" || what.kind === "skill") && !locked) {
      const skill = what.kind === "skill" ? what.name : undefined;
      if (references.some((c) => c.image !== undefined)) {
        setAskSkill(skill);
        setAskImages(what.text);
      } else if (await guard.request(what.text, references, [], skill)) {
        sent();
      }
    }
  };
  // The yes to the images of this message only; nothing is remembered for the next one.
  const confirmImages = async () => {
    const text = askImages;
    setAskImages(null);
    const ids = references.flatMap((c) => (c.image === undefined ? [] : [c.image.id]));
    if (text !== null && (await guard.request(text, references, ids, askSkill))) {
      sent();
    }
  };
  const remove = (id: string) => {
    const gone = references.find((c) => c.id === id);
    if (gone?.image !== undefined) {
      void attachApi.release(convKey, gone.image.id);
    }
    onReferencesChange?.(references.filter((c) => c.id !== id));
  };
  const confirmLarge = async () => {
    if (await guard.confirm()) {
      sent();
    }
  };
  // Enter and a click run a command; on a Skill they put its name in the box, where the person
  // adds the words and sends (Enter again).
  const pick = (entry: MenuEntry) => {
    if (entry.kind === "command") {
      run(entry.command.name, "");
    } else {
      edit(`/${entry.skill.name} `, entry.skill.name.length + 2);
    }
  };
  const onMenuKey = (e: KeyboardEvent<HTMLTextAreaElement>, list: readonly MenuEntry[]): boolean => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((a) => (Math.min(a, list.length - 1) + step + list.length) % list.length);
    } else if (e.key === "Tab" && current !== undefined) {
      e.preventDefault();
      edit(`/${entryName(current)} `, entryName(current).length + 2);
    } else if (e.key === "Escape") {
      // The menu is closed first; the panel's own Esc (stop the turn) must not also fire.
      e.preventDefault();
      e.stopPropagation();
      setClosedOn(draft);
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing && current !== undefined) {
      e.preventDefault();
      pick(current);
    } else {
      return false;
    }
    return true;
  };
  const pickSkill = (skill: SkillView) => {
    if (skill.problem === null) {
      edit(`/${skill.name} `, skill.name.length + 2);
    }
  };
  // Row 0 is the draft entry; the Skills follow it (DESIGN.md 4.9.7).
  const generateSkill = () => {
    setSkillsAt(null);
    edit("", 0);
    onGenerateSkill?.();
  };
  const exportSkill = (skill: SkillView) => {
    setSkillsAt(null);
    edit("", 0);
    onExportSkill?.(skill);
  };
  const onSkillsKey = (e: KeyboardEvent<HTMLTextAreaElement>, at: number): boolean => {
    const count = skillsRowCount(skills);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setSkillsAt((at + step + count) % count);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      setSkillsAt(null);
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      e.preventDefault();
      if (at === 0) {
        if (skillDraftReady) {
          generateSkill();
        }
      } else {
        const chosen = skills[at - 1];
        if (chosen !== undefined) {
          pickSkill(chosen);
        }
      }
    } else {
      return false;
    }
    return true;
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (skillsAt !== null && onSkillsKey(e, skillsAt)) {
      return;
    }
    if (items !== null && onMenuKey(e, items)) {
      return;
    }
    if (mention.handleKey(e)) {
      return;
    }
    // Enter while an input method is composing picks the candidate; it is not "send".
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void submit();
    }
  };
  return (
    <div ref={composerRef} className="srx-ai__composer" data-focus-scope="composer">
      <Splitter {...boxHeight.splitter} label={t("ai.resizeInput")} />
      {items !== null && (
        <SlashMenu
          idPrefix={ids}
          items={items}
          active={Math.min(active, items.length - 1)}
          onPick={pick}
        />
      )}
      {skillsAt !== null && (
        <SkillsMenu
          idPrefix={ids}
          skills={skills}
          active={skillsAt}
          onHover={setSkillsAt}
          onPick={pickSkill}
          draftReady={skillDraftReady}
          onGenerate={generateSkill}
          onExport={exportSkill}
        />
      )}
      <MentionMenu
        idPrefix={ids}
        maxLinked={MAX_LINKED}
        view={mention.view}
        onPick={mention.pick}
        onQuote={mention.quoteTimes}
        onClose={mention.close}
      />
      {references.length > 0 && (
        <ul className="srx-ai__refs" aria-label={t("ref.list")}>
          {references.map((card) => (
            <ReferenceCard
              key={card.id}
              card={card}
              onRemove={remove}
              onJump={(c) => setJumpFailed(onJump?.(c) === false)}
            />
          ))}
        </ul>
      )}
      {jumpFailed && references.length > 0 && (
        <p role="status" className="srx-ai__error">
          {t("ref.closed")}
        </p>
      )}
      <div className="srx-ai__above">
        {picker}
        <button type="button" className="srx-ai__chip" aria-label={t("ai.mention.label")} disabled={locked} onClick={() => startWith("@")}>
          @
        </button>
        <button type="button" className="srx-ai__chip" aria-label={t("ai.slash.label")} disabled={locked} onClick={() => startWith("/")}>
          /
        </button>
        <button
          type="button"
          className="srx-ai__chip srx-ai__chip--icon"
          aria-label={t("ai.attach")}
          title={t("ai.attach")}
          disabled={locked}
          onClick={() => void attach.pick()}
        >
          <Icon name="attach" size={12} />
        </button>
      </div>
      {attach.note !== null && (
        <p role="status" className="srx-ai__error">
          {attach.note.kind === "refused"
            ? t(`ref.file.${attach.note.reason}`, {
                name: attach.note.name,
                model: attach.note.model === "" ? t("ref.file.no_model") : attach.note.model,
              })
            : t(attach.note.kind === "too_many" ? "ref.file.too_many" : "ref.file.too_many_images")}
        </p>
      )}
      {attach.dropping && panelRef?.current != null &&
        createPortal(
          <div className="srx-ai__dropmask">
            <Icon name="upload" size={32} aria-hidden />
            <p role="status">{t("ai.drop")}</p>
          </div>,
          panelRef.current,
        )}
      {unknown !== null && (
        <p role="alert" className="srx-ai__error">
          {t("ai.slash.unknown", { word: unknown })}
        </p>
      )}
      {guard.problem !== null && (
        <p role="alert" className="srx-ai__error">
          {t(guard.problem === "redaction" ? "ai.preview.redaction" : "ai.preview.unavailable")}
        </p>
      )}
      {askImages !== null && (
        <ImageConfirm
          images={references.flatMap((c) =>
            c.image === undefined ? [] : [{ id: c.image.id, name: c.deviceName, mediaType: c.image.mediaType }],
          )}
          onSend={() => void confirmImages()}
          onCancel={() => setAskImages(null)}
        />
      )}
      {guard.pending !== null && (
        <LargeSendConfirm
          bytes={guard.pending.bytes}
          limit={CONTEXT_CONFIRM_BYTES}
          onSend={() => void confirmLarge()}
          onCancel={guard.cancel}
        />
      )}
      <QueueList queued={conv.chat?.queued ?? []} onTakeBack={(id) => void conv.unqueue(id)} />
      <textarea
        ref={inputRef}
        className="srx-ai__input"
        rows={3}
        style={{ height: boxHeight.height }}
        value={draft}
        disabled={locked}
        placeholder={t("ai.placeholder")}
        aria-label={t("ai.placeholder")}
        aria-controls={items === null && mention.view.kind !== "list" ? undefined : `${ids}-list`}
        aria-activedescendant={
          skillsAt !== null
            ? skillsRowId(ids, skillsAt)
            : current !== undefined
            ? slashOptionId(ids, entryName(current))
            : mention.view.kind === "list" && mention.current !== undefined
              ? mentionOptionId(ids, mention.current)
              : undefined
        }
        onChange={(e) => edit(e.target.value, e.target.selectionStart ?? e.target.value.length)}
        onSelect={(e) => setCursor(e.currentTarget.selectionStart)}
        onKeyDown={onKeyDown}
      />
      <div className="srx-ai__bar">
        <span className="srx-ai__hint">
          {t(items !== null ? "ai.slash.hint" : mention.view.kind === "list" ? "ai.mention.hint" : "ai.hint")}
        </span>
        <Actions conv={conv} locked={locked} canSend={draft.trim() !== ""} onSend={() => void submit()} />
      </div>
    </div>
  );
}

/** A command or keys are on a connection now: Ctrl-C has something to stop. */
function commandRunning(chat: ChatState | null): boolean {
  return (chat?.items ?? []).some((i) => i.kind === "tool_call" && isAction(i.name) && i.state === "running");
}
