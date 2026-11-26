import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/**
 * Asks for the user name and the password of a serial login (DESIGN.md 4.14.2,
 * ADR-0051 L1, RL-03, RL-15). The model asked for a login; it never sees either.
 *
 * Like `SecureInput`, the password lives only in its input element, never in React
 * state. On submit it is read, the field is cleared, and only then is `onSubmit`
 * called, so it is not in the page while the call is in flight and is not restored
 * if the call fails. The user name is not a secret and is kept in the element too.
 */
export function LoginInput({
  onSubmit,
  onCancel,
}: {
  onSubmit: (user: string, password: string) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const userField = useRef<HTMLInputElement>(null);
  const passwordField = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState(false);
  const [missingUser, setMissingUser] = useState(false);

  useEffect(() => {
    userField.current?.focus();
  }, []);

  const clearPassword = () => {
    if (passwordField.current !== null) {
      passwordField.current.value = "";
    }
  };

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (busy || userField.current === null || passwordField.current === null) {
      return;
    }
    const user = userField.current.value.trim();
    if (user === "") {
      // Nothing is cleared: the person has only to add the name.
      setMissingUser(true);
      return;
    }
    setMissingUser(false);
    const password = passwordField.current.value;
    clearPassword();
    setBusy(true);
    // A failed call does not bring the password back: the person types it again.
    onSubmit(user, password)
      .catch(() => undefined)
      .finally(() => setBusy(false));
  };

  const cancel = () => {
    clearPassword();
    onCancel();
  };

  const onEscape = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      cancel();
    }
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
          <h2 id={`${ids}-title`}>{t("ssh.login.title")}</h2>
        </div>
        <div className="srx-nf__bd">
          <div className="srx-ssh__secret">
            <label className="srx-nf__lb" htmlFor={`${ids}-user`}>
              {t("ssh.login.user")}
            </label>
            <div className="srx-ssh__field">
              <input
                id={`${ids}-user`}
                ref={userField}
                type="text"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                aria-invalid={missingUser}
                onKeyDown={onEscape}
              />
            </div>
            {missingUser && <div role="alert">{t("ssh.login.needUser")}</div>}
          </div>
          <div className="srx-ssh__secret">
            <label className="srx-nf__lb" htmlFor={`${ids}-password`}>
              {t("ssh.login.password")}
            </label>
            <div className="srx-ssh__field">
              <input
                id={`${ids}-password`}
                ref={passwordField}
                type={shown ? "text" : "password"}
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                onKeyDown={onEscape}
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
            {t("ssh.login.submit")}
          </button>
        </div>
      </form>
    </div>
  );
}
