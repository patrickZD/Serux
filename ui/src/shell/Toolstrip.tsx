import "./shell.css";

import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

/**
 * The strip under the title bar (DESIGN.md 3.7). v0.1 has two buttons and no
 * others: session management, split view, broadcast input, recording, export,
 * Skills and AI are not here because they do not exist yet.
 *
 * Below 1200px the stylesheet hides the text and keeps the icon. The accessible
 * name is therefore set on the button, not taken from the hidden text.
 */
export function Toolstrip({
  onNew,
  newRef,
  onDevices,
  onSearch,
  current,
}: {
  /** Opens the session type dialog, and gets the button to return the focus to (DESIGN.md 3.1.17). */
  onNew: (anchor: HTMLElement) => void;
  /** The New session button: where the focus goes back to when a key opened the dialog from nowhere. */
  newRef?: Ref<HTMLButtonElement>;
  onDevices: () => void;
  /** Opens the search (the command palette). The field is shown only when there is one. */
  onSearch?: () => void;
  /**
   * The device and target of the selected tab (prototype figure 5). The field says
   * what is current and is still the way into the search, so its name stays "Search sessions".
   */
  current?: { device: string; target: string };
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
      <button type="button" className="srx-tool" aria-label={t("app.devices")} onClick={onDevices}>
        <Icon name="deviceHost" size={22} />
        <span className="srx-tool__label">{t("app.devices")}</span>
      </button>
      {onSearch !== undefined && (
        <>
          <span className="srx-toolstrip__grow" />
          <button
            type="button"
            className="srx-toolstrip__search"
            aria-label={t("shell.searchSessions")}
            title={t("shell.searchSessions")}
            onClick={onSearch}
          >
            <Icon name="search" size={12} />
            {current === undefined
              ? t("shell.searchSessions")
              : t("shell.current", { device: current.device, target: current.target })}
          </button>
        </>
      )}
    </div>
  );
}
