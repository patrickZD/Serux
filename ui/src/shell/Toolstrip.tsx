import "./shell.css";

import { useTranslation } from "react-i18next";

// Inline icons: 16x16, stroke follows the text colour so the theme sets it.
const PLUS = "M8 3v10M3 8h10";
const DEVICES = "M2 4h12v7H2zM5 14h6M8 11v3";

function Icon({ d }: { d: string }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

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
        <Icon d={PLUS} />
        <span className="srx-tool__label">{t("shell.newSession")}</span>
      </button>
      <button type="button" className="srx-tool" aria-label={t("app.devices")} onClick={onDevices}>
        <Icon d={DEVICES} />
        <span className="srx-tool__label">{t("app.devices")}</span>
      </button>
    </div>
  );
}
