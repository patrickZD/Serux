import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { SlashMenu, slashOptionId } from "./SlashMenu";
import { menuItems, parseSubmit, type CommandName, type SlashCommand } from "./slashCommands";
import type { Conversation } from "./useConversation";

/** What the commands that need the panel do. The others go straight to the conversation. */
export interface ComposerActions {
  /** `/resume`, with the words after it for the search box. */
  openHistory: (query: string) => void;
  /** `/model`. */
  openModels: () => void;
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
}: {
  conv: Conversation;
  actions: ComposerActions;
  /** The model picker, drawn above the box. */
  picker?: ReactNode;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [draft, setDraft] = useState("");
  const [cursor, setCursor] = useState(0);
  const [active, setActive] = useState(0);
  // The draft the person closed the menu on; any other text opens it again.
  const [closedOn, setClosedOn] = useState<string | null>(null);
  const [unknown, setUnknown] = useState<string | null>(null);
  const locked = conv.chat === null;
  const found = menuItems(draft, cursor);
  const items = found !== null && closedOn !== draft ? found : null;
  const current = items?.[Math.min(active, items.length - 1)];

  const edit = (value: string, at: number) => {
    setDraft(value);
    setCursor(at);
    setActive(0);
    setUnknown(null);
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
    } else {
      actions.showHelp();
    }
  };
  const submit = async () => {
    const what = parseSubmit(draft);
    if (what.kind === "command") {
      run(what.name, what.arg);
    } else if (what.kind === "unknown") {
      setUnknown(what.word);
    } else if (what.kind === "text" && !locked && (await conv.send(what.text))) {
      edit("", 0);
    }
  };
  const onMenuKey = (e: KeyboardEvent<HTMLTextAreaElement>, list: readonly SlashCommand[]): boolean => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((a) => (Math.min(a, list.length - 1) + step + list.length) % list.length);
    } else if (e.key === "Tab" && current !== undefined) {
      e.preventDefault();
      edit(`/${current.name} `, current.name.length + 2);
    } else if (e.key === "Escape") {
      // The menu is closed first; the panel's own Esc (stop the turn) must not also fire.
      e.preventDefault();
      e.stopPropagation();
      setClosedOn(draft);
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing && current !== undefined) {
      e.preventDefault();
      run(current.name, "");
    } else {
      return false;
    }
    return true;
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (items !== null && onMenuKey(e, items)) {
      return;
    }
    // Enter while an input method is composing picks the candidate; it is not "send".
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void submit();
    }
  };
  return (
    <div className="srx-ai__composer">
      {items !== null && (
        <SlashMenu
          idPrefix={ids}
          items={items}
          active={Math.min(active, items.length - 1)}
          onPick={(c) => run(c.name, "")}
        />
      )}
      {picker}
      {unknown !== null && (
        <p role="alert" className="srx-ai__error">
          {t("ai.slash.unknown", { word: unknown })}
        </p>
      )}
      <textarea
        className="srx-ai__input"
        rows={3}
        value={draft}
        disabled={locked}
        placeholder={t("ai.placeholder")}
        aria-label={t("ai.placeholder")}
        aria-controls={items === null ? undefined : `${ids}-list`}
        aria-activedescendant={current === undefined ? undefined : slashOptionId(ids, current.name)}
        onChange={(e) => edit(e.target.value, e.target.selectionStart ?? e.target.value.length)}
        onSelect={(e) => setCursor(e.currentTarget.selectionStart)}
        onKeyDown={onKeyDown}
      />
      <div className="srx-ai__bar">
        <span className="srx-ai__hint">{t(items === null ? "ai.hint" : "ai.slash.hint")}</span>
        <Actions conv={conv} locked={locked} canSend={draft.trim() !== ""} onSend={() => void submit()} />
      </div>
    </div>
  );
}
