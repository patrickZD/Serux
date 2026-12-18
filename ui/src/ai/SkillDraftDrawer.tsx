import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { asSkillError, type AiApi, type ConvKey, type SkillDraftCheck } from "./api";
import { Markdown } from "./Markdown";
import { SkillExportConfirm, SkillExportMenu, SkillExportNote } from "./SkillExportMenu";
import { exportable, splitFrontmatter, type DraftMemo } from "./skillDraft";
import { useSkillExport } from "./useSkillExport";

/** How long typing rests before the text is checked again (ADR-0074 D14, D15). */
const CHECK_DELAY_MS = 150;

type Confirm = { kind: "regenerate" } | { kind: "save"; existing: "personal" | "builtin"; name: string };

interface EditorOptions {
  api: AiApi;
  convKey: ConvKey;
  conversationId: string;
  memo: DraftMemo;
  autoGenerate: boolean;
  onMemo: (memo: DraftMemo) => void;
  onSaved: () => void;
}

/** The editor state of the drawer: text, generation, live check, save and confirmations. */
function useDraftEditor(opts: EditorOptions) {
  const { api, convKey, conversationId, onMemo, onSaved } = opts;
  const [text, setTextState] = useState(opts.memo.text);
  const [clean, setClean] = useState(opts.memo.clean);
  const [savedName, setSavedName] = useState(opts.memo.savedName);
  const [generating, setGenerating] = useState(false);
  const [genError, setGenError] = useState<string | null>(null);
  const [check, setCheck] = useState<SkillDraftCheck | null>(null);
  const [checkError, setCheckError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const genId = useRef(0);
  const started = useRef(false);
  const generatingRef = useRef(false);
  generatingRef.current = generating;

  useEffect(() => {
    onMemo({ text, clean, savedName });
  }, [text, clean, savedName, onMemo]);

  // Check the text with the loader rules and the credentials after a quiet moment.
  useEffect(() => {
    if (generating || text === "") {
      setCheck(null);
      setCheckError(null);
      return;
    }
    let stale = false;
    const timer = setTimeout(() => {
      api.skillDraftCheck(convKey, text).then(
        (answer) => {
          if (!stale) {
            setCheck(answer);
            setCheckError(null);
          }
        },
        (reason: unknown) => {
          if (!stale) {
            setCheck(null);
            setCheckError(asSkillError(reason).kind);
          }
        },
      );
    }, CHECK_DELAY_MS);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [api, convKey, text, generating]);

  const generate = useCallback(async () => {
    const id = ++genId.current;
    setGenerating(true);
    setGenError(null);
    setSaveError(null);
    setNotice(null);
    setConfirm(null);
    try {
      const reply = await api.skillDraftGenerate(convKey);
      if (genId.current !== id) {
        return;
      }
      setTextState(reply.text);
      setClean(reply.text);
      setSavedName(null);
    } catch (reason) {
      if (genId.current === id) {
        const err = asSkillError(reason);
        if (err.kind !== "cancelled") {
          setGenError(err.kind);
        }
      }
    } finally {
      if (genId.current === id) {
        setGenerating(false);
      }
    }
  }, [api, convKey]);

  // Start once when the drawer opened with no draft yet.
  useEffect(() => {
    if (opts.autoGenerate && !started.current) {
      started.current = true;
      void generate();
    }
    // Only the mount decides; the drawer is remounted for another conversation.
  }, [generate]);

  // Closing the drawer while it generates abandons the request; the old draft stays.
  useEffect(
    () => () => {
      if (generatingRef.current) {
        void api.skillDraftStop(conversationId);
      }
    },
    [api, conversationId],
  );

  const stop = () => {
    void api.skillDraftStop(conversationId);
  };
  const setText = (next: string) => {
    setTextState(next);
    setNotice(null);
    setSaveError(null);
  };
  const regenerate = () => {
    if (text !== clean) {
      setConfirm({ kind: "regenerate" });
    } else {
      void generate();
    }
  };
  const save = async (replace: boolean) => {
    setBusy(true);
    setSaveError(null);
    setNotice(null);
    try {
      const saved = await api.skillDraftSave(convKey, text, replace);
      setClean(text);
      setSavedName(saved.name);
      setConfirm(null);
      setNotice(saved.name);
      onSaved();
    } catch (reason) {
      const err = asSkillError(reason);
      if (err.kind === "needs_confirm") {
        setConfirm({
          kind: "save",
          existing: err.existing === "builtin" ? "builtin" : "personal",
          name: check?.name ?? savedName ?? "",
        });
      } else if (err.kind === "invalid" && err.problems.length > 0) {
        setCheck({ problems: err.problems, name: check?.name ?? null, version: check?.version ?? null, existing: "none" });
      } else {
        setSaveError(err.kind);
      }
    } finally {
      setBusy(false);
    }
  };
  return {
    text,
    setText,
    clean,
    savedName,
    generating,
    genError,
    check,
    checkError,
    saveError,
    notice,
    busy,
    confirm,
    setConfirm,
    generate,
    regenerate,
    stop,
    save,
    dirty: text !== clean,
  };
}

/**
 * The live check under the editor (AgentMix MergeWorkbench style): failed rules
 * in warning colour, a failed check in error colour, and a valid line when the
 * text can be saved.
 */
function DraftStatus(props: { check: SkillDraftCheck | null; error: string | null; generating: boolean; text: string }) {
  const { t } = useTranslation();
  if (props.generating) {
    return null;
  }
  if (props.error !== null) {
    return (
      <p role="alert" className="srx-ai__skillerr">
        {t(`ai.skill.errorKind.${props.error}`)}
      </p>
    );
  }
  if (props.check === null || props.text === "") {
    return null;
  }
  if (props.check.problems.length === 0) {
    return (
      <p className="srx-ai__skillok">
        <Icon name="check" size={13} />
        {t("ai.skill.draft.valid")}
      </p>
    );
  }
  return (
    <ul className="srx-ai__skillprobs" aria-label={t("ai.skill.draft.problems")}>
      {props.check.problems.map((p) => (
        <li key={p}>{t(`ai.skill.problem.${p}`)}</li>
      ))}
    </ul>
  );
}

function DraftConfirm(props: { confirm: Confirm; busy: boolean; onYes: () => void; onNo: () => void }) {
  const { t } = useTranslation();
  const c = props.confirm;
  const message =
    c.kind === "regenerate"
      ? t("ai.skill.draft.replaceEdits")
      : c.existing === "builtin"
        ? t("ai.skill.draft.replaceBuiltin")
        : t("ai.skill.draft.replacePersonal", { name: c.name });
  return (
    <div className="srx-ai__skillconfirm" role="alertdialog" aria-label={t("ai.skill.draft.confirmTitle")}>
      <p>
        <Icon name="warning" size={13} />
        {message}
      </p>
      <span className="srx-ai__skillacts">
        <button type="button" className="srx-ai__btn--quiet" onClick={props.onNo}>
          {t("ai.skill.draft.cancel")}
        </button>
        <button type="button" className="srx-ai__btn--primary" disabled={props.busy} onClick={props.onYes}>
          {c.kind === "regenerate" ? t("ai.skill.draft.continue") : t("ai.skill.draft.overwrite")}
        </button>
      </span>
    </div>
  );
}

/**
 * The Markdown preview of the editor text (ADR-0074 D6, RL-15). The leading
 * frontmatter is shown as plain mono lines; the rest goes through the same safe
 * Markdown view as assistant answers, so no string ever becomes HTML.
 */
function DraftPreview(props: { text: string }) {
  const { t } = useTranslation();
  const parts = splitFrontmatter(props.text);
  return (
    <div className="srx-ai__drawerpreview" role="region" aria-label={t("ai.skill.draft.preview")}>
      {parts.front !== null && <pre className="srx-ai__drawerfm">{parts.front}</pre>}
      <Markdown text={parts.body} />
    </div>
  );
}

/**
 * The generating state: a sticky-dot loader and shimmering skeleton lines the
 * shape of a SKILL.md, so the wait reads as work rather than an empty box. The
 * status text is the only accessible name.
 */
function DraftGenerating() {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__drawergen" role="status" aria-live="polite">
      <div className="srx-ai__drawergenhead">
        <span className="srx-ai__blob" aria-hidden="true">
          <i />
          <i />
          <i />
          <i />
        </span>
        <span className="srx-ai__drawergentext">{t("ai.skill.draft.generating")}</span>
      </div>
      <span className="srx-ai__skel" aria-hidden="true">
        <i />
        <i />
        <i />
        <i />
        <i />
        <i />
        <i />
      </span>
    </div>
  );
}

/**
 * The "save as Skill" drawer (DESIGN.md 4.9.7, ADR-0074 D6 to D19): a plain
 * text editor with the whole SKILL.md, a preview through the safe Markdown
 * view, the live validation result, and the buttons regenerate, save, export
 * and close. Never renders the draft as raw HTML (RL-15). Closing keeps the
 * draft in the conversation's memory (D7).
 */
export function SkillDraftDrawer(props: {
  api: AiApi;
  convKey: ConvKey;
  conversationId: string;
  memo: DraftMemo;
  autoGenerate: boolean;
  onMemo: (memo: DraftMemo) => void;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const ed = useDraftEditor(props);
  const ex = useSkillExport(props.api, props.convKey);
  const [view, setView] = useState<"edit" | "preview">("edit");
  useEffect(() => {
    if (ed.generating) {
      ex.reset();
    }
    // Only a running generation clears an earlier export result; `ex` is new each render.
  }, [ed.generating]);
  const canSave =
    !ed.generating && !ed.busy && ed.text !== "" && ed.check !== null && ed.checkError === null && ed.check.problems.length === 0;
  const canExport = !ed.generating && !ed.busy && exportable({ text: ed.text, clean: ed.clean, savedName: ed.savedName });
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      props.onClose();
    }
  };
  const onYes = () => {
    const c = ed.confirm;
    ed.setConfirm(null);
    if (c?.kind === "regenerate") {
      void ed.generate();
    } else if (c?.kind === "save") {
      void ed.save(true);
    }
  };
  const showPreview = view === "preview" && !ed.generating;
  return (
    <section className="srx-ai__drawer" role="region" aria-label={t("ai.skill.draft.title")} onKeyDown={onKeyDown}>
      <header className="srx-ai__drawerhead">
        <span className="srx-ai__drawertitle">
          <Icon name="layers" size={13} />
          {t("ai.skill.draft.title")}
        </span>
        <button
          type="button"
          className="srx-ai__iconbtn"
          aria-label={t("ai.skill.draft.close")}
          title={t("ai.skill.draft.close")}
          onClick={props.onClose}
        >
          <Icon name="close" size={14} />
        </button>
      </header>
      {ed.notice !== null && (
        <p role="status" className="srx-ai__skillok srx-ai__drawernote">
          <Icon name="check" size={13} />
          {t("ai.skill.draft.saved", { name: ed.notice })}
        </p>
      )}
      {ed.genError !== null && (
        <p role="alert" className="srx-ai__skillerr srx-ai__drawernote">
          {t(`ai.skill.errorKind.${ed.genError}`)}
        </p>
      )}
      <div className="srx-ai__drawerbar">
        <span className="srx-ai__seg" role="group" aria-label={t("ai.skill.draft.views")}>
          <button
            type="button"
            className="srx-ai__segbtn"
            aria-pressed={view === "edit"}
            onClick={() => setView("edit")}
          >
            {t("ai.skill.draft.edit")}
          </button>
          <button
            type="button"
            className="srx-ai__segbtn"
            aria-pressed={view === "preview"}
            onClick={() => setView("preview")}
          >
            {t("ai.skill.draft.preview")}
          </button>
        </span>
      </div>
      <div className="srx-ai__drawerstage">
        {showPreview ? (
          <DraftPreview text={ed.text} />
        ) : (
          <textarea
            className="srx-ai__drawereditor"
            aria-label={t("ai.skill.draft.editor")}
            spellCheck={false}
            readOnly={ed.generating}
            value={ed.text}
            onChange={(e) => ed.setText(e.target.value)}
          />
        )}
        {ed.generating && <DraftGenerating />}
      </div>
      <div className="srx-ai__drawerstatus" role="status" aria-label={t("ai.skill.draft.status")}>
        <DraftStatus check={ed.check} error={ed.checkError} generating={ed.generating} text={ed.text} />
        {ed.saveError !== null && (
          <p role="alert" className="srx-ai__skillerr">
            {t(`ai.skill.errorKind.${ed.saveError}`)}
          </p>
        )}
        <SkillExportNote error={ex.error} done={ex.done} />
        {ex.confirm !== null && (
          <SkillExportConfirm
            name={ex.confirm.name}
            busy={ex.busy}
            onConfirm={() => void ex.confirmReplace()}
            onCancel={ex.cancelConfirm}
          />
        )}
        {ed.confirm !== null && (
          <DraftConfirm confirm={ed.confirm} busy={ed.busy} onYes={onYes} onNo={() => ed.setConfirm(null)} />
        )}
        {ex.menuOpen && ed.savedName !== null && (
          <SkillExportMenu
            name={ed.savedName}
            busy={ex.busy}
            onPick={(target) => void ex.pick(ed.savedName ?? "", target)}
            onCancel={ex.closeMenu}
          />
        )}
      </div>
      <div className="srx-ai__drawerfoot">
        {ed.generating ? (
          <button type="button" className="srx-ai__btn--quiet" onClick={ed.stop}>
            <Icon name="stop" size={13} />
            {t("ai.skill.draft.stop")}
          </button>
        ) : (
          <button type="button" className="srx-ai__btn--quiet" disabled={ed.busy} onClick={ed.regenerate}>
            <Icon name="restore" size={13} />
            {t("ai.skill.draft.regenerate")}
          </button>
        )}
        <span className="srx-ai__drawergap" />
        <button type="button" className="srx-ai__btn--secondary" disabled={!canExport} onClick={ex.openMenu}>
          <Icon name="download" size={13} />
          {t("ai.skill.export.action")}
        </button>
        <button type="button" className="srx-ai__btn--primary" disabled={!canSave} onClick={() => void ed.save(false)}>
          <Icon name="check" size={13} />
          {t("ai.skill.draft.save")}
        </button>
      </div>
    </section>
  );
}
