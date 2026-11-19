import "./shell.css";

import { useTranslation } from "react-i18next";

/**
 * What the window shows when no session is open. A minimal stand-in for the
 * welcome page of DESIGN.md 3.7, which is T36: a line and the two ways to start.
 * If the backend could not be asked what is open, the reason is shown, and the
 * two ways to start are still there, so a failure to look does not lock the
 * person out of opening a connection.
 */
export function ConnectionsEmpty({
  error,
  onSerial,
  onSsh,
}: {
  error: string | null;
  onSerial: () => void;
  onSsh: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-empty">
      <div className="srx-empty__t">{t("shell.noSession")}</div>
      {error !== null && <p role="alert">{error}</p>}
      <div className="srx-empty__row">
        <button type="button" className="srx-empty__go" onClick={onSerial}>
          {t("shell.newSerial")}
        </button>
        <button type="button" className="srx-empty__go" onClick={onSsh}>
          {t("shell.newSsh")}
        </button>
      </div>
    </div>
  );
}
