import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { Prompt } from "./api";
import { useDraggable } from "../theme/useDraggable";

/**
 * Asks whether to trust a host key (F-SSH-02, RL-07, AC-11).
 *
 * Nothing is trusted by default. Cancel has the focus when it opens, so a stray
 * Enter refuses instead of trusting; that matters most when the key changed,
 * which can mean someone is impersonating the host. For a changed key the trust
 * button says the person checked it, and the old fingerprints are shown next to
 * the new one so they can be compared. Everything shown is text in text nodes:
 * a host name is whatever the person typed or a server sent (RL-15).
 *
 * A decision is made once. A second click, or Escape after a click, does
 * nothing, so one question cannot get two answers.
 */
export function HostKeyPrompt({
  prompt,
  onDecide,
}: {
  prompt: Extract<Prompt, { kind: "hostKey" }>;
  onDecide: (decision: "trust" | "reject") => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const cancel = useRef<HTMLButtonElement>(null);
  const [decided, setDecided] = useState(false);
  const changed = prompt.change === "changed";

  useEffect(() => {
    cancel.current?.focus();
  }, []);

  const decide = (decision: "trust" | "reject") => {
    if (decided) {
      return;
    }
    setDecided(true);
    onDecide(decision);
  };

  const where = prompt.port === 22 ? prompt.host : `${prompt.host}:${prompt.port}`;

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--top srx-dialog-backdrop--center">
      <div
        className="srx-nf srx-ssh__small"
        ref={drag.cardRef}
        style={drag.cardStyle}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            decide("reject");
          }
        }}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>
            {changed ? t("ssh.hostKey.titleChanged") : t("ssh.hostKey.titleUnknown")}
          </h2>
        </div>
        <div className="srx-nf__bd">
          {changed && (
            <div role="status" className="srx-nf__notice">
              <Icon name="warning" />
              <div className="srx-nf__notice-d">{t("ssh.hostKey.warnChanged")}</div>
            </div>
          )}
          <dl className="srx-ssh__fp">
            <dt>{t("ssh.hostKey.host")}</dt>
            <dd>{where}</dd>
            <dt>{t("ssh.hostKey.algorithm")}</dt>
            <dd>{prompt.algorithm}</dd>
            <dt>{t("ssh.hostKey.fingerprint")}</dt>
            <dd className="srx-nf__mono">{prompt.fingerprint}</dd>
            {changed && (
              <>
                <dt>{t("ssh.hostKey.recorded")}</dt>
                <dd>
                  {prompt.recorded.map((fp) => (
                    <div key={fp} className="srx-nf__mono srx-ssh__old">
                      {fp}
                    </div>
                  ))}
                </dd>
              </>
            )}
          </dl>
        </div>
        <div className="srx-nf__ft">
          <button type="button" className="srx-nf__primary" onClick={() => decide("trust")}>
            {changed ? t("ssh.hostKey.trustChanged") : t("ssh.hostKey.trust")}
          </button>
          <button type="button" ref={cancel} onClick={() => decide("reject")}>
            {t("ssh.hostKey.reject")}
          </button>
        </div>
      </div>
    </div>
  );
}
