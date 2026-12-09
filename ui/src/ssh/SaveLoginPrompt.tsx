import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useDraggable } from "../theme/useDraggable";

/**
 * Asks after a serial login that worked whether to save the password (ADR-0051
 * L2). The terminal is already usable and does not wait for this.
 *
 * Nothing is saved by default: "Do not save" has the focus and Escape means it, so
 * a stray key saves nothing. The password is not here; only the user name, as text
 * (RL-15). A decision is made once.
 */
export function SaveLoginPrompt({
  user,
  onDecide,
}: {
  user: string;
  onDecide: (save: boolean) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const skip = useRef<HTMLButtonElement>(null);
  const [decided, setDecided] = useState(false);

  useEffect(() => {
    skip.current?.focus();
  }, []);

  const decide = (save: boolean) => {
    if (decided) {
      return;
    }
    setDecided(true);
    onDecide(save);
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--top srx-dialog-backdrop--center">
      <div
        className="srx-nf srx-ssh__small"
        ref={drag.cardRef}
        style={drag.cardStyle}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            decide(false);
          }
        }}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("sshSave.loginTitle", { user })}</h2>
        </div>
        <div className="srx-nf__bd">
          <p>{t("sshSave.where")}</p>
        </div>
        <div className="srx-nf__ft">
          <button type="button" className="srx-nf__primary" onClick={() => decide(true)}>
            {t("sshSave.save")}
          </button>
          <button type="button" ref={skip} onClick={() => decide(false)}>
            {t("sshSave.skip")}
          </button>
        </div>
      </div>
    </div>
  );
}
