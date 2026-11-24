import "./sessionEnded.css";

import { useId } from "react";
import { Trans, useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

/**
 * The block over the terminal of a local terminal whose shell ended
 * (DESIGN.md 3.1.18, AC-151). It says how it ended: with the exit code when
 * the system gave one, with no code at all when it did not, because no code is
 * never shown as 0 (RL-09). R starts the same shell again, Enter closes the
 * tab. There is nothing to save: a local terminal has no record (RL-20).
 *
 * The keys are handled by the pane, because they must be caught before the
 * terminal sees them; this block only says them. It is an alert region and
 * does not take the focus, like the block of a disconnected device.
 */
export function LocalEnded({
  exitCode,
  busy,
  failure,
  onRestart,
  onClose,
}: {
  /** The exit code, or `null` when the system gave none. */
  exitCode: number | null;
  busy: boolean;
  /** A sentence for the last restart that did not work, or null. */
  failure: string | null;
  onRestart: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const key = <kbd className="srx-ended__key" />;
  const line = exitCode === null ? t("shell.ended.localExited") : t("shell.ended.localExitedCode", { code: exitCode });

  return (
    <div className="srx-ended">
      <div role="alert" aria-labelledby={titleId} className="srx-ended__card">
        <div className="srx-ended__title">
          <Icon name="warning" size={16} />
          <strong id={titleId}>{line}</strong>
        </div>
        <ul className="srx-ended__keys">
          <li>
            <Trans i18nKey="shell.ended.keyRestart" components={{ k: key }} />
          </li>
          <li>
            <Trans i18nKey="shell.ended.keyClose" components={{ k: key }} />
          </li>
        </ul>
        {failure !== null && <p className="srx-ended__fail">{failure}</p>}
        <div className="srx-ended__act">
          <button type="button" className="srx-ended__primary" disabled={busy} onClick={onRestart}>
            {busy ? t("shell.ended.restarting") : t("shell.ended.restart")}
          </button>
          <button type="button" onClick={onClose}>
            {t("shell.ended.close")}
          </button>
        </div>
      </div>
    </div>
  );
}
