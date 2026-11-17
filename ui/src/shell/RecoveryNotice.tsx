import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

interface Notice {
  interrupted: Array<{ name: string; device: string }>;
  unrecoverable: string[];
}

/**
 * One-time prompt that tells the user which sessions the previous run left
 * open. The notice is taken from the backend on mount: taking clears it, so a
 * reload of the window does not show it again (T20, AC-52).
 */
export function RecoveryNotice() {
  const { t } = useTranslation();
  const [notice, setNotice] = useState<Notice | null>(null);
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    let alive = true;
    invoke<Notice>("take_recovery_notice")
      .then((value) => {
        if (alive) setNotice(value);
      })
      // The backend being gone is not a reason to nag the user. The terminal
      // is independent (RL-06), so silence is the right response.
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  if (dismissed || notice === null) return null;
  if (notice.interrupted.length === 0 && notice.unrecoverable.length === 0) return null;

  return (
    <div role="alert">
      <p>
        {t("recovery.heading", {
          count: notice.interrupted.length + notice.unrecoverable.length,
        })}
      </p>
      {notice.interrupted.length > 0 && (
        <ul>
          {notice.interrupted.map((s) => (
            <li key={s.name}>{t("recovery.item", { device: s.device, name: s.name })}</li>
          ))}
        </ul>
      )}
      {notice.unrecoverable.length > 0 && (
        <>
          <p>{t("recovery.unrecoverable")}</p>
          <ul>
            {notice.unrecoverable.map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </>
      )}
      <button type="button" onClick={() => setDismissed(true)}>
        {t("recovery.dismiss")}
      </button>
    </div>
  );
}

export type { Notice as RecoveryNoticeData };
