import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { asPreviewFailure, type PreviewFailure, type SendPreview as Preview } from "./api";

/** Longer text is shown as its start and its end. The size shown is always the whole text's. */
const SHOW_CHARS = 8000;
const EDGE_CHARS = SHOW_CHARS / 2;

/** The start and the end of a long text, and whether anything was left out. */
export function headAndTail(text: string): { shown: string; cut: boolean } {
  if (text.length <= SHOW_CHARS) {
    return { shown: text, cut: false };
  }
  return { shown: `${text.slice(0, EDGE_CHARS)}\n…\n${text.slice(-EDGE_CHARS)}`, cut: true };
}

type State =
  | { kind: "loading" }
  | { kind: "ready"; preview: Preview }
  | { kind: "failed"; failure: PreviewFailure["kind"] };

/**
 * What the next message will carry, as the backend redacted it (F-CTX-04, RL-08).
 * Nothing here redacts or builds the text: it is shown as received, as a text
 * node (RL-15). When the backend cannot redact, the person sees that, never the
 * draft.
 */
export function SendPreview({ load, onClose }: { load: () => Promise<Preview>; onClose: () => void }) {
  const { t } = useTranslation();
  const titleId = useId();
  const [state, setState] = useState<State>({ kind: "loading" });
  // The caller's closure changes on every render; the preview is asked for once.
  const loadRef = useRef(load);
  loadRef.current = load;
  useEffect(() => {
    let alive = true;
    loadRef
      .current()
      .then((preview) => alive && setState({ kind: "ready", preview }))
      .catch((reason: unknown) => alive && setState({ kind: "failed", failure: asPreviewFailure(reason).kind }));
    return () => {
      alive = false;
    };
  }, []);
  const shown = state.kind === "ready" ? headAndTail(state.preview.text) : null;
  return (
    <section role="region" aria-labelledby={titleId} className="srx-ai__preview">
      <header className="srx-ai__previewhd">
        <h3 id={titleId}>{t("ai.preview.title")}</h3>
        <button
          type="button"
          className="srx-ref__icon"
          title={t("ai.preview.close")}
          aria-label={t("ai.preview.close")}
          onClick={onClose}
        >
          <Icon name="close" size={12} />
        </button>
      </header>
      {state.kind === "loading" && <p className="srx-ai__hint">{t("ai.preview.loading")}</p>}
      {state.kind === "failed" && (
        <p role="alert" className="srx-ai__error">
          {t(state.failure === "redaction" ? "ai.preview.redaction" : "ai.preview.unavailable")}
        </p>
      )}
      {state.kind === "ready" && shown !== null && (
        <>
          <p className="srx-ai__hint">
            {t("ai.preview.bytes", { count: state.preview.bytes })}
            {shown.cut && ` ${t("ai.preview.cut")}`}
          </p>
          {/* Text node only: device and model output is never rendered as markup (RL-15). */}
          <pre className="srx-ai__previewtext">{shown.shown}</pre>
        </>
      )}
    </section>
  );
}
