import "./shell.css";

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
export function Toolstrip({ onNew, onDevices }: { onNew: () => void; onDevices: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="srx-toolstrip" role="toolbar" aria-label={t("shell.toolstrip")}>
      <button type="button" className="srx-tool" aria-label={t("shell.newSession")} onClick={onNew}>
        <Icon name="plus" size={22} />
        <span className="srx-tool__label">{t("shell.newSession")}</span>
      </button>
      <button type="button" className="srx-tool" aria-label={t("app.devices")} onClick={onDevices}>
        <Icon name="devices" size={22} />
        <span className="srx-tool__label">{t("app.devices")}</span>
      </button>
    </div>
  );
}
