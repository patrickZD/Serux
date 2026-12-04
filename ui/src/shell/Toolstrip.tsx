import "./shell.css";

import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import type { ModeName } from "../ai/modeApi";
import { Icon } from "../theme/Icon";
import { ModeButton } from "./ModeButton";

/**
 * The strip under the title bar (DESIGN.md 3.7). It has two buttons and, in a tab with a
 * device, the permission button at the end (T141, figure 5). Nothing else (AC-179; the
 * search lives in the title bar only): session management, split view, broadcast input,
 * recording, export, Skills and AI are not here because they do not exist yet. Without a
 * device (the welcome page, the home page, a local terminal) the permission button is not
 * drawn at all: there is nothing for the AI to act on and nothing to set (2026-12-04).
 *
 * Below 1200px the stylesheet hides the text and keeps the icon. The accessible
 * name is therefore set on the button, not taken from the hidden text.
 */
export function Toolstrip({
  onNew,
  newRef,
  onDevices,
  devicesRef,
  mode = null,
  onMode,
}: {
  /** Opens the session type dialog, and gets the button to return the focus to (DESIGN.md 3.1.17). */
  onNew: (anchor: HTMLElement) => void;
  /** The New session button: where the focus goes back to when a key opened the dialog from nowhere. */
  newRef?: Ref<HTMLButtonElement>;
  onDevices: () => void;
  /** The Devices button: where the focus goes back to when the device manager closes (AC-183). */
  devicesRef?: Ref<HTMLButtonElement>;
  /** The permission mode of the selected tab's device; `null` when there is none. */
  mode?: ModeName | null;
  onMode?: (mode: ModeName) => void;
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
      {onMode !== undefined && mode !== null && <ModeButton mode={mode} onPick={onMode} />}
    </div>
  );
}
