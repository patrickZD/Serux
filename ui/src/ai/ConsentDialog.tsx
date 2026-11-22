import "../theme/dialog.css";
import "../device/device.css";

import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { answerConsent, type ConsentAnswer } from "../device/api";
import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/** The redacted content of the turn about to leave, cut to head and tail when long. */
export interface ConsentPreview {
  text: string;
  /** Size of the whole redacted content, not of `text`. */
  bytes: number;
  truncated: boolean;
}

/** The `NeedConsent` event payload (DESIGN.md 4.9.9, 4.11). */
export interface NeedConsent {
  requestId: string;
  /** The device the question was asked for; `null` for a conversation without one. */
  deviceId: string | null;
  endpointId: string;
  endpointName: string;
  preview: ConsentPreview;
}

/**
 * First send to a `cloud` endpoint from this device (F-LLM-04, AC-12). Says the
 * data leaves this computer and the customer must agree. Nothing is sent until
 * "agree"; closing is not an option, so the turn is never left hanging.
 */
export function ConsentDialog({
  need,
  deviceName,
  onDone,
}: {
  need: NeedConsent;
  /** The name of `need.deviceId`, when the window knows it. */
  deviceName?: string | null;
  onDone: (answer: ConsentAnswer) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [showing, setShowing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const answer = (allow: boolean) => {
    if (busy) {
      return;
    }
    setBusy(true);
    setError(null);
    answerConsent(need.requestId, allow)
      .then(onDone)
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
        setBusy(false);
      });
  };

  return (
    <div className="srx-dialog-backdrop">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="warning" size={16} />
          <h2 id={`${ids}-title`}>{t("consent.title")}</h2>
        </div>

        <div className="srx-nf__bd">
          {need.deviceId !== null && (
            <p className="srx-nf__hint">
              {t("consent.device", { name: deviceName ?? need.deviceId })}
            </p>
          )}
          <p className="srx-nf__notice">
            {t("consent.body", { name: need.endpointName })}
          </p>
          <button
            type="button"
            className="srx-nf__act srx-consent__view"
            aria-expanded={showing}
            onClick={() => setShowing(!showing)}
          >
            {t("consent.view")}
          </button>
          {showing && (
            <div className="srx-consent__preview">
              <p className="srx-nf__hint">
                {t("consent.bytes", { count: need.preview.bytes })}
                {need.preview.truncated && ` ${t("consent.cut")}`}
              </p>
              {/* Text node only: device and model output is never rendered as markup (RL-15). */}
              <pre>{need.preview.text}</pre>
            </div>
          )}
          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          <button type="button" autoFocus disabled={busy} onClick={() => answer(false)}>
            {t("consent.deny")}
          </button>
          <button type="button" disabled={busy} onClick={() => answer(true)}>
            {t("consent.allow")}
          </button>
        </div>
      </div>
    </div>
  );
}
