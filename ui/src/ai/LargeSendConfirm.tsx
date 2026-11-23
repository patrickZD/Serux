import "../theme/dialog.css";
import "../device/device.css";

import { useId, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/**
 * The second yes before a large message goes out (F-CTX-04, AC-68). Cancel has the
 * focus and Esc is Cancel, so a stray Enter sends nothing. This is a soft prompt:
 * the backend refuses nothing here, it only needs `confirmLarge` on the send.
 */
export function LargeSendConfirm({
  bytes,
  limit,
  onSend,
  onCancel,
}: {
  bytes: number;
  limit: number;
  onSend: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    }
  };
  return (
    <div className="srx-dialog-backdrop">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        aria-describedby={`${ids}-body`}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={onKeyDown}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="warning" size={16} />
          <h2 id={`${ids}-title`}>{t("ai.large.title")}</h2>
        </div>
        <div className="srx-nf__bd">
          <p id={`${ids}-body`} className="srx-nf__notice">
            {t("ai.large.body", { bytes, limit })}
          </p>
        </div>
        <div className="srx-nf__ft">
          <button type="button" autoFocus onClick={onCancel}>
            {t("ai.large.cancel")}
          </button>
          <button type="button" onClick={onSend}>
            {t("ai.large.send")}
          </button>
        </div>
      </div>
    </div>
  );
}
