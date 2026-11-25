import "../theme/dialog.css";
import "./about.css";

import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { copyText } from "../terminal/clipboard";
import { AppMark } from "../theme/AppMark";
import { useDraggable } from "../theme/useDraggable";

/** The developer shown in Help, About. */
const DEVELOPER = "dzhang";

type Copied = "idle" | "done" | "failed";

/**
 * Help, About (DESIGN.md 3.1.5): the icon, the name and version, what the app is,
 * who made it, and a button that copies the name and version for a bug report.
 * What is copied holds no machine, user or path (RL-03, RL-13).
 */
export function AboutDialog({ version, onClose }: { version: string; onClose: () => void }) {
  const { t } = useTranslation();
  const ids = useId();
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
        aria-labelledby={`${ids}-title`}
        className="srx-nf srx-nf--narrow srx-about"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => e.key === "Escape" && onClose()}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("about.title")}</h2>
        </div>
        <div className="srx-about__body">
          <div className="srx-about__mark">
            <AppMark size={72} />
          </div>
          <div className="srx-about__text">
            <p className="srx-about__name">{t("app.title")}</p>
            <p className="srx-about__version">{t("about.version", { version })}</p>
            <p className="srx-about__tagline">{t("about.tagline")}</p>
            <dl className="srx-about__facts">
              <dt>{t("about.developer")}</dt>
              <dd>{DEVELOPER}</dd>
            </dl>
          </div>
        </div>
        <div className="srx-nf__ft">
          <span className="srx-about__note" role="status">
            {copied === "done" ? t("about.copied") : copied === "failed" ? t("about.copyFailed") : ""}
          </span>
          <button type="button" onClick={() => void copy()}>
            {t("about.copy")}
          </button>
          <button type="button" autoFocus onClick={onClose}>
            {t("about.close")}
          </button>
        </div>
      </div>
    </div>
  );
}
