import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Prompt } from "./api";
import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/**
 * Asks for one secret and hands it over once (DESIGN.md 4.14.2, RL-03, RL-15).
 *
 * The typed text lives only in the input element, never in React state: state
 * is what dev tools, error reports and snapshots see. On submit the text is
 * read from the element, the element is cleared, and only then is `onSubmit`
 * called, so the secret is not in the page while the call is in flight, and it
 * is not restored if the call fails. Whoever receives it must not log it.
 *
 * `busy` is state, but it carries no secret: it only blocks a second submit.
 */
export function SecureInput({
  label,
  onSubmit,
  onCancel,
}: {
  label: Extract<Prompt, { kind: "secret" }>["label"];
  onSubmit: (secret: string) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const field = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState(false);
  const what = t(`ssh.secret.${label}`);

  useEffect(() => {
    field.current?.focus();
  }, []);

  const clear = () => {
    if (field.current !== null) {
      field.current.value = "";
    }
  };

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (busy || field.current === null) {
      return;
    }
    const secret = field.current.value;
    clear();
    setBusy(true);
    // A failed call does not bring the text back: the person types it again.
    onSubmit(secret)
      .catch(() => undefined)
      .finally(() => setBusy(false));
  };

  const cancel = () => {
    clear();
    onCancel();
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--top srx-dialog-backdrop--center">
      <form
        className="srx-nf srx-ssh__small"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onSubmit={submit}
        noValidate
        aria-labelledby={`${ids}-title`}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("ssh.secret.title", { what })}</h2>
        </div>
        <div className="srx-nf__bd">
          <div className="srx-ssh__secret">
            <label className="srx-nf__lb" htmlFor={`${ids}-secret`}>
              {what}
            </label>
            <div className="srx-ssh__field">
              <input
                id={`${ids}-secret`}
                ref={field}
                type={shown ? "text" : "password"}
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    cancel();
                  }
                }}
              />
              <button
                type="button"
                className="srx-ssh__eye"
                aria-label={shown ? t("ssh.secret.hide") : t("ssh.secret.show")}
                aria-pressed={shown}
                onClick={() => setShown((v) => !v)}
              >
                <Icon name={shown ? "eyeOff" : "eye"} size={16} />
              </button>
            </div>
          </div>
        </div>
        <div className="srx-nf__ft">
          <button type="button" onClick={cancel}>
            {t("ssh.secret.cancel")}
          </button>
          <button type="submit" disabled={busy}>
            {t(label === "sudo" ? "ssh.secret.submitSudo" : "ssh.secret.submit")}
          </button>
        </div>
      </form>
    </div>
  );
}
