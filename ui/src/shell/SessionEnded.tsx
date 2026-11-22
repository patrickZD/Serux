import "./sessionEnded.css";

import { useId } from "react";
import { Trans, useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { endedReason } from "./ended";

/**
 * The block over the terminal of a disconnected tab (DESIGN.md 3.1.18), after
 * MobaXterm's "Session stopped": a title, the reason in the user's language, the
 * keys and the same actions as buttons. The keys themselves are handled by the
 * pane (`endedKeyAction`), because they must be caught before the terminal sends
 * them; this block only says them.
 *
 * It is an alert region and does not take the focus, so the keys keep working
 * where the person already is. The reason is mapped to words and the backend's
 * English text is never shown (RL-15).
 */
export function SessionEnded({
  kind,
  reason,
  busy,
  failure,
  canSave,
  onReconnect,
  onClose,
  onSave,
}: {
  kind: "serial" | "ssh";
  reason: string | null;
  busy: boolean;
  /** A sentence for the last failed reconnect, or null. */
  failure: string | null;
  /** The export window exists, so S and the save button are offered. */
  canSave: boolean;
  onReconnect: () => void;
  onClose: () => void;
  onSave: () => void;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const key = <kbd className="srx-ended__key" />;

  return (
    <div className="srx-ended">
      <div role="alert" aria-labelledby={titleId} className="srx-ended__card">
        <div className="srx-ended__title">
          <Icon name="warning" size={16} />
          <strong id={titleId}>{t("shell.ended.title")}</strong>
        </div>
        <p className="srx-ended__reason">{endedReason(kind, reason, t)}</p>
        <ul className="srx-ended__keys">
          <li>
            <Trans i18nKey="shell.ended.keyReconnect" components={{ k: key }} />
          </li>
          <li>
            <Trans i18nKey="shell.ended.keyClose" components={{ k: key }} />
          </li>
          {canSave && (
            <li>
              <Trans i18nKey="shell.ended.keySave" components={{ k: key }} />
            </li>
          )}
        </ul>
        {failure !== null && <p className="srx-ended__fail">{failure}</p>}
        <div className="srx-ended__act">
          <button type="button" className="srx-ended__primary" disabled={busy} onClick={onReconnect}>
            {busy ? t("shell.ended.reconnecting") : t("shell.ended.reconnect")}
          </button>
          <button type="button" onClick={onClose}>
            {t("shell.ended.close")}
          </button>
          {canSave && (
            <button type="button" onClick={onSave}>
              {t("shell.ended.save")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
