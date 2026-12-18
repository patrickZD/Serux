import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { openExternalUrl } from "../ai/externalLinkApi";
import type { UpdateApi, UpdateInfo, UpdateStatus } from "../shell/updateApi";

const RELEASES_PAGE = "https://github.com/patrickZD/Serux/releases";
const SOURCE_LABEL = "github.com/patrickZD/Serux";

/** Local date and time of an epoch-seconds value, as YYYY-MM-DD HH:mm. */
export function formatCheckTime(seconds: number): string {
  const d = new Date(seconds * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/**
 * The "Updates" section of settings (DESIGN.md 4.18.3, mockup figure 32 frame 5):
 * current version, the automatic check switch, a manual check with the outcome
 * of the last check, the update source, and the skipped version.
 */
export function Updates({
  api,
  version,
  checkOnStart,
  onCheckOnStart,
  onAvailable,
}: {
  api: Pick<UpdateApi, "checkManual" | "clearSkip" | "status">;
  version: string;
  checkOnStart: boolean;
  onCheckOnStart: (on: boolean) => void;
  /** The manual check found a version: the title-bar chip shows the offer. */
  onAvailable: (info: UpdateInfo) => void;
}) {
  const { t } = useTranslation();
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState<"upToDate" | "failed" | null>(null);

  const refresh = useCallback(() => {
    api
      .status()
      .then((next) => setStatus(next))
      .catch(() => {
        // The section shows what it has; a failed read is not worth an alert.
      });
  }, [api]);

  useEffect(refresh, [refresh]);

  const checkNow = async () => {
    setChecking(true);
    setResult(null);
    try {
      const answer = await api.checkManual();
      if (answer.status === "available") {
        onAvailable(answer.update);
      } else {
        setResult(answer.status);
      }
    } catch {
      setResult("failed");
    }
    setChecking(false);
    refresh();
  };

  const showAgain = async () => {
    try {
      await api.clearSkip();
    } catch {
      // The row stays until the next read shows it cleared.
    }
    refresh();
  };

  const lastFailed = status?.lastCheck !== null && status?.lastCheck !== undefined && !status.lastCheck.ok
    ? status.lastCheck
    : null;

  return (
    <div className="srx-set__grid">
      <span>{t("settings.updates.currentVersion")}</span>
      <span className="srx-set__mono">{version}</span>

      <span aria-hidden="true" />
      <label className="srx-set__check">
        <input
          type="checkbox"
          checked={checkOnStart}
          onChange={(e) => onCheckOnStart(e.target.checked)}
        />
        {t("settings.checkUpdatesOnStart")}
      </label>

      <span>{t("settings.updates.checkNow")}</span>
      <div className="srx-set__updates-row">
        <button
          type="button"
          className="srx-set__btn"
          disabled={checking}
          onClick={() => void checkNow()}
        >
          {checking ? t("about.checking") : t("settings.updates.checkNow")}
        </button>
        <span role="status" className="srx-set__note">
          {result === "upToDate" && t("about.upToDate")}
          {result === "failed" && t("about.checkFailed")}
          {result === null && lastFailed !== null &&
            t("settings.updates.lastFailed", { time: formatCheckTime(lastFailed.at) })}
        </span>
      </div>

      <span>{t("settings.updates.source")}</span>
      <div className="srx-set__updates-row">
        <span className="srx-set__mono">{SOURCE_LABEL}</span>
        <button
          type="button"
          className="srx-set__link"
          onClick={() => void openExternalUrl(RELEASES_PAGE).catch(() => {})}
        >
          {t("settings.updates.releases")}
        </button>
      </div>

      {status?.skippedVersion != null && (
        <>
          <span>{t("settings.updates.skipped")}</span>
          <div className="srx-set__updates-row">
            <span className="srx-set__mono">{status.skippedVersion}</span>
            <button type="button" className="srx-set__btn" onClick={() => void showAgain()}>
              {t("settings.updates.showAgain")}
            </button>
          </div>
        </>
      )}
    </div>
  );
}
