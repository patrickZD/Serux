import "./ssh.css";

import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { asFailure, type FailureKind } from "./api";

/**
 * The strip shown over a terminal whose SSH connection dropped (F-SSH-05,
 * AC-59). Serux never reconnects by itself: reconnecting sends the credential
 * again, and a device that rebooted may have a new host key, so a person decides.
 *
 * `onReconnect` rejects with a failure; the strip says why in words from
 * `ssh.failed.*` and leaves the button usable for another try. A reconnect the
 * person cancelled (they closed a question) is not an error and shows nothing.
 * The reason from the transport is text in a text node (RL-15).
 */
export function DisconnectBanner({
  reason,
  onReconnect,
}: {
  reason: string | null;
  onReconnect: () => Promise<void>;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<FailureKind | null>(null);
  // State is async, so a double click would pass `busy` twice; the ref does not.
  const running = useRef(false);

  const reconnect = () => {
    if (running.current) {
      return;
    }
    running.current = true;
    setBusy(true);
    setFailed(null);
    onReconnect()
      .catch((error: unknown) => {
        const kind = asFailure(error).kind;
        setFailed(kind === "cancelled" ? null : kind);
      })
      .finally(() => {
        running.current = false;
        setBusy(false);
      });
  };

  return (
    <div>
      <div role="status" className="srx-ssh__banner">
        <strong>{t("ssh.disconnect.title")}</strong>
        {reason !== null && (
          <span className="srx-ssh__banner-r">{t("ssh.disconnect.reason", { reason })}</span>
        )}
        <button type="button" disabled={busy} onClick={reconnect}>
          {busy ? t("ssh.disconnect.reconnecting") : t("ssh.disconnect.reconnect")}
        </button>
      </div>
      {failed !== null && (
        <p role="alert" className="srx-nf__alert">
          {t(`ssh.failed.${failed}`)}
        </p>
      )}
    </div>
  );
}
