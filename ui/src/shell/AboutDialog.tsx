import "../theme/dialog.css";

import { useId } from "react";
import { useTranslation } from "react-i18next";

import { AppMark } from "../theme/AppMark";
import { useDraggable } from "../theme/useDraggable";

/** A read-only card: the name, the version and what the app is. Help, About. */
export function AboutDialog({ version, onClose }: { version: string; onClose: () => void }) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();

  return (
    <div className="srx-dialog-backdrop">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => e.key === "Escape" && onClose()}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <AppMark size={16} />
          <h2 id={`${ids}-title`}>{t("about.title")}</h2>
        </div>
        <div className="srx-nf__bd">
          <p>{t("about.version", { version })}</p>
          <p className="srx-nf__hint">{t("about.tagline")}</p>
        </div>
        <div className="srx-nf__ft">
          <button type="button" autoFocus onClick={onClose}>
            {t("about.close")}
          </button>
        </div>
      </div>
    </div>
  );
}
