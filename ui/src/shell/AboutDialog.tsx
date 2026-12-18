import "../theme/dialog.css";
import "./about.css";

import { useState } from "react";
import { useTranslation } from "react-i18next";

import { copyText } from "../terminal/clipboard";
import { AppMark } from "../theme/AppMark";
import { Icon } from "../theme/Icon";
import type { ManualCheck, UpdateInfo } from "./updateApi";

/** The developer shown in Help, About. */
const DEVELOPER = "dzhang";

type Copied = "idle" | "done" | "failed";

/**
 * Help, About (DESIGN.md 3.1.5), fixed in the middle and not moved (3.1.13), laid out like Cursor's: no title bar, the icon,
 * the name and the version centered, one main button that copies the name and
 * version for a bug report, the close button in the corner, the developer at the
 * foot. What is copied holds no machine, user or path (RL-03, RL-13).
 */
export function AboutDialog({
  version,
  onClose,
  onCheckUpdate,
  onAvailable,
}: {
  version: string;
  onClose: () => void;
  /** Check for a newer Serux now, ignoring the start-up switch (ADR-0073 D4). */
  onCheckUpdate: () => Promise<ManualCheck>;
  /** A newer version was found: the window opens the update offer. */
  onAvailable: (info: UpdateInfo) => void;
}) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState<Copied>("idle");
  const [check, setCheck] = useState<"idle" | "checking" | "upToDate" | "failed">("idle");

  const copy = async () => {
    setCopied((await copyText(`Serux ${version}`)) ? "done" : "failed");
  };

  const checkNow = async () => {
    setCheck("checking");
    try {
      const result = await onCheckUpdate();
      if (result.status === "available") {
        setCheck("idle");
        onAvailable(result.update);
      } else {
        setCheck(result.status);
      }
    } catch {
      setCheck("failed");
    }
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("about.title")}
        className="srx-nf srx-about"
        onKeyDown={(e) => e.key === "Escape" && onClose()}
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
        <button
          type="button"
          className="srx-about__check"
          disabled={check === "checking"}
          onClick={() => void checkNow()}
        >
          {t("about.checkUpdate")}
        </button>
        <p className="srx-about__note" role="status">
          {check === "checking"
            ? t("about.checking")
            : check === "upToDate"
              ? t("about.upToDate")
              : check === "failed"
                ? t("about.checkFailed")
                : ""}
        </p>
        <p className="srx-about__credit">
          <span>{t("about.developer")}</span> <span>{DEVELOPER}</span>
        </p>
      </div>
    </div>
  );
}
