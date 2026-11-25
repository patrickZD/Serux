import { useState } from "react";
import { useTranslation } from "react-i18next";

import { asSettingsError } from "./api";

/** `sessionsDir.<code>` inside a backend message, or null. */
function reasonCode(message: string): string | null {
  const m = /sessionsDir\.(empty|notAbsolute|notDirectory|symlink|cannotCreate|notWritable)/.exec(message);
  return m?.[1] ?? null;
}

/**
 * The save path row of the storage section (DESIGN.md 4.13.1, mockup figure 6).
 * The path is chosen in a system dialog opened by the backend, never typed, so
 * the input stays read-only. Choosing does not move existing records, and the
 * row says so after a change.
 */
export function SessionsPath({
  id,
  path,
  custom,
  pick,
  choose,
}: {
  id: string;
  path: string;
  custom: boolean;
  /** Opens the folder picker. `null` means it was closed. */
  pick: () => Promise<string | null>;
  /** Saves the folder, or goes back to the default with `null`. Rejects with a reason. */
  choose: (dir: string | null) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [changed, setChanged] = useState(false);

  const apply = async (dir: string | null) => {
    try {
      await choose(dir);
      setError(null);
      setChanged(true);
    } catch (reason) {
      const message = asSettingsError(reason).message;
      const code = reasonCode(message);
      setError(code === null ? message : t(`settings.sessionsDirError.${code}`));
      setChanged(false);
    }
  };

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
    } finally {
      setBusy(false);
    }
  };

  const browse = () =>
    run(async () => {
      let dir: string | null = null;
      try {
        dir = await pick();
      } catch (reason) {
        setError(asSettingsError(reason).message);
        return;
      }
      if (dir !== null) {
        await apply(dir);
      }
    });

  return (
    <div className="srx-set__stack">
      <div className="srx-set__row">
        <input id={id} className="srx-set__path" readOnly value={path} />
        <button type="button" className="srx-set__btn" disabled={busy} onClick={() => void browse()}>
          {t("settings.pathBrowse")}
        </button>
        {custom && (
          <button type="button" className="srx-set__btn" disabled={busy} onClick={() => void run(() => apply(null))}>
            {t("settings.pathReset")}
          </button>
        )}
      </div>
      {changed && <p className="srx-set__hint">{t("settings.pathKept")}</p>}
      {error !== null && (
        <p className="srx-set__err" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
