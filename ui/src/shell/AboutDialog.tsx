import "../theme/dialog.css";
import "./about.css";

import { useState } from "react";
import { useTranslation } from "react-i18next";

import { copyText } from "../terminal/clipboard";
import { AppMark } from "../theme/AppMark";
import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/** The developer shown in Help, About. */
const DEVELOPER = "dzhang";

type Copied = "idle" | "done" | "failed";

/**
 * Help, About (DESIGN.md 3.1.5), laid out like Cursor's: no title bar, the icon,
 * the name and the version centered, one main button that copies the name and
 * version for a bug report, the close button in the corner, the developer at the
 * foot. What is copied holds no machine, user or path (RL-03, RL-13).
 */
export function AboutDialog({ version, onClose }: { version: string; onClose: () => void }) {
  const { t } = useTranslation();
  const drag = useDraggable<HTMLDivElement>();
  const [copied, setCopied] = useState<Copied>("idle");

  const copy = async () => {
    setCopied((await copyText(`Serux ${version}`)) ? "done" : "failed");
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("about.title")}
        className="srx-nf srx-about"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => e.key === "Escape" && onClose()}
        {...drag.handleProps}
      >
        <button type="button" className="srx-nf__x srx-about__x" aria-label={t("about.close")} autoFocus onClick={onClose}>
          <Icon name="close" size={14} />
        </button>
        <div className="srx-about__mark">
          <AppMark size={76} />
        </div>
        <h2 className="srx-about__name">{t("app.title")}</h2>
        <p className="srx-about__version">{t("about.version", { version })}</p>
        <p className="srx-about__tagline">{t("about.tagline")}</p>
        <button type="button" className="srx-about__main" onClick={() => void copy()}>
          <Icon name="copy" size={14} />
          {t("about.copy")}
        </button>
        <p className="srx-about__note" role="status">
          {copied === "done" ? t("about.copied") : copied === "failed" ? t("about.copyFailed") : ""}
        </p>
        <p className="srx-about__credit">
          <span>{t("about.developer")}</span> <span>{DEVELOPER}</span>
        </p>
      </div>
    </div>
  );
}
