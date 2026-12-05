import "./shell.css";

import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

/**
 * The strip under the title bar (DESIGN.md 3.7). It has two buttons and nothing else (AC-179;
 * the search lives in the title bar only): session management, split view, broadcast input,
 * recording, export, Skills and AI are not here because they do not exist yet. The permission
 * mode is set in the AI panel, not here (2026-12-05).
 *
 * Below 1200px the stylesheet hides the text and keeps the icon. The accessible
 * name is therefore set on the button, not taken from the hidden text.
 */
export function Toolstrip({
  onNew,
  newRef,
  onDevices,
  devicesRef,
}: {
  /** Opens the session type dialog, and gets the button to return the focus to (DESIGN.md 3.1.17). */
  onNew: (anchor: HTMLElement) => void;
  /** The New session button: where the focus goes back to when a key opened the dialog from nowhere. */
  newRef?: Ref<HTMLButtonElement>;
  onDevices: () => void;
  /** The Devices button: where the focus goes back to when the device manager closes (AC-183). */
  devicesRef?: Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-toolstrip" role="toolbar" aria-label={t("shell.toolstrip")}>
      <button
        ref={newRef}
        type="button"
        className="srx-tool"
        aria-label={t("shell.newSession")}
        aria-haspopup="dialog"
        onClick={(e) => onNew(e.currentTarget)}
      >
        <Icon name="newSession" size={22} />
        <span className="srx-tool__label">{t("shell.newSession")}</span>
      </button>
      <button ref={devicesRef} type="button" className="srx-tool" aria-label={t("app.devices")} onClick={onDevices}>
        <Icon name="deviceHost" size={22} />
        <span className="srx-tool__label">{t("app.devices")}</span>
      </button>
    </div>
  );
}
