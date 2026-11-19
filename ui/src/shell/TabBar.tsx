import "./shell.css";

import { useTranslation } from "react-i18next";

import type { SessionView } from "./api";
import { StatusDot } from "./StatusDot";

/**
 * The tabs of the open connections (mockup figure 3). One tab per connection,
 * named by what the person called it, with the kind (COM or SSH) and a status
 * dot. Follows the ARIA tab list pattern: `aria-selected`, and the arrow keys
 * move between tabs, wrapping at the ends. The close button is a sibling of the
 * tab's label, not inside it, so a click on it never also selects the tab.
 * Names are text in text nodes (RL-15).
 */
export function TabBar({
  tabs,
  selected,
  onSelect,
  onClose,
  onNew,
}: {
  tabs: readonly SessionView[];
  selected: string | null;
  onSelect: (connectionId: string) => void;
  onClose: (connectionId: string) => void;
  onNew: () => void;
}) {
  const { t } = useTranslation();

  const move = (from: number, step: number) => {
    const next = tabs[(from + step + tabs.length) % tabs.length];
    if (next !== undefined) {
      onSelect(next.connectionId);
    }
  };

  return (
    <div className="srx-tabs" role="tablist" aria-label={t("shell.tabs")}>
      {tabs.map((tab, index) => (
        <span key={tab.connectionId} style={{ display: "inline-flex", alignItems: "center" }}>
          <span
            role="tab"
            className="srx-tab"
            aria-selected={tab.connectionId === selected}
            tabIndex={tab.connectionId === selected ? 0 : -1}
            onClick={() => onSelect(tab.connectionId)}
            onKeyDown={(e) => {
              if (e.key === "ArrowRight") {
                e.preventDefault();
                move(index, 1);
              } else if (e.key === "ArrowLeft") {
                e.preventDefault();
                move(index, -1);
              }
            }}
          >
            <StatusDot status={tab.status} />
            <span className={`srx-tab__kind srx-tab__kind--${tab.kind}`}>
              {t(`shell.kind.${tab.kind}`)}
            </span>
            <span>{tab.name}</span>
          </span>
          <button
            type="button"
            className="srx-tab__x"
            aria-label={t("shell.closeTab", { name: tab.name })}
            onClick={() => onClose(tab.connectionId)}
          >
            ×
          </button>
        </span>
      ))}
      <button
        type="button"
        className="srx-tabs__add"
        aria-label={t("shell.newSession")}
        onClick={onNew}
      >
        +
      </button>
    </div>
  );
}
