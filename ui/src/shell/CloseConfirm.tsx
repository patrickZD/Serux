import "../theme/dialog.css";
import "./closeConfirm.css";

import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/** One running session in the question: its name and where it goes. */
export interface CloseItem {
  name: string;
  detail: string;
}

/**
 * Asks before a running session is closed (DESIGN.md 3.1.16). `scope` is one
 * tab or the whole window. Cancel has the focus, so a stray Enter keeps the
 * session; Escape and the header button cancel too. Names are text nodes (RL-15).
 *
 * This is a plain box, not a form: Enter inside the checkbox must not confirm.
 */
export function CloseConfirm({
  scope,
  items,
  onConfirm,
  onCancel,
}: {
  scope: "tab" | "exit";
  items: readonly CloseItem[];
  /** `dontAsk` is the state of the box at the moment of confirming. */
  onConfirm: (dontAsk: boolean) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [dontAsk, setDontAsk] = useState(false);

  const message =
    scope === "tab"
      ? t("closeConfirm.tab")
      : t(items.length === 1 ? "closeConfirm.exitOne" : "closeConfirm.exitMany", { count: items.length });

  return (
    <div className="srx-dialog-backdrop">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        aria-describedby={`${ids}-msg`}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onCancel();
          }
        }}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="warning" size={16} />
          <h2 id={`${ids}-title`}>{t(scope === "tab" ? "closeConfirm.titleTab" : "closeConfirm.titleExit")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("closeConfirm.dismiss")} onClick={onCancel}>
            <Icon name="close" size={14} />
          </button>
        </div>

        <div className="srx-nf__bd">
          <p id={`${ids}-msg`} className="srx-close__msg">
            {message}
          </p>
          <ul className="srx-close__list">
            {items.map((item, i) => (
              <li key={`${item.name}-${i}`}>
                <span className="srx-close__name">{item.name}</span>
                <span className="srx-close__detail">{item.detail}</span>
              </li>
            ))}
          </ul>
          <label className="srx-nf__chk">
            <input type="checkbox" checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} />
            {t("closeConfirm.dontAsk")}
          </label>
        </div>

        <div className="srx-nf__ft">
          <button type="button" className="srx-nf__primary" onClick={() => onConfirm(dontAsk)}>
            {t(scope === "tab" ? "closeConfirm.close" : "closeConfirm.quit")}
          </button>
          <button type="button" autoFocus onClick={onCancel}>
            {t("closeConfirm.cancel")}
          </button>
        </div>
      </div>
    </div>
  );
}
