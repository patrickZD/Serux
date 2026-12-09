import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useDraggable } from "../theme/useDraggable";
import type { Prompt } from "./api";

/**
 * Asks after a password login whether to save the password (F-CRED-04,
 * DESIGN.md 4.14.2, ADR-0050). The connection is already up and does not wait
 * for this.
 *
 * Nothing is saved by default: "Do not save" has the focus and Escape means
 * it, so a stray key saves nothing. "Do not ask again" counts with either
 * button. The password is not here; only the target, as text (RL-15). A
 * decision is made once.
 */
export function SavePasswordPrompt({
  prompt,
  onDecide,
}: {
  prompt: Extract<Prompt, { kind: "savePassword" }>;
  onDecide: (save: boolean, dontAsk: boolean) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const skip = useRef<HTMLButtonElement>(null);
  const [dontAsk, setDontAsk] = useState(false);
  const [decided, setDecided] = useState(false);

  useEffect(() => {
    skip.current?.focus();
  }, []);

  const decide = (save: boolean) => {
    if (decided) {
      return;
    }
    setDecided(true);
    onDecide(save, dontAsk);
  };

  const where = prompt.port === 22 ? prompt.host : `${prompt.host}:${prompt.port}`;
  const target = `${prompt.user}@${where}`;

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
          <h2 id={`${ids}-title`}>{t("sshSave.title", { target })}</h2>
        </div>
        <div className="srx-nf__bd">
          <p>{t("sshSave.where")}</p>
          <label className="srx-nf__chk">
            <input type="checkbox" checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} />
            {t("sshSave.dontAsk")}
          </label>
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
