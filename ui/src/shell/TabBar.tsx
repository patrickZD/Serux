import "./shell.css";

import { useTranslation } from "react-i18next";

import type { SessionView } from "./api";
import { Icon } from "../theme/Icon";
import { kindIcon } from "./kindIcon";
import { StatusDot } from "./StatusDot";

/**
 * The tabs of the open connections (mockup figure 5). One tab per connection,
 * named by what the person called it, with a status dot and an icon for the
 * kind (DESIGN.md 3.1.14); the word COM or SSH is there for screen readers. Follows the ARIA tab list pattern: `aria-selected`, and the arrow keys
 * move between tabs, wrapping at the ends. The close button sits inside the
 * drawn tab, at its right end, but it is a sibling of the element with the tab
 * role, not inside it: a click on it never also selects the tab, and a tab holds
 * no other control (ARIA). The bar is not drawn when there is no tab.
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
  /** Opens the session type dialog, and gets the button to return the focus to (DESIGN.md 3.1.17). */
  onNew: (anchor: HTMLElement) => void;
}) {
  const { t } = useTranslation();

  const move = (from: number, step: number) => {
    const next = tabs[(from + step + tabs.length) % tabs.length];
    if (next !== undefined) {
      onSelect(next.connectionId);
    }
  };

  if (tabs.length === 0) {
    return null;
  }
  return (
    <div className="srx-tabs" role="tablist" aria-label={t("shell.tabs")}>
      {tabs.map((tab, index) => (
        <span
          key={tab.connectionId}
          className={tab.kind === "local" ? "srx-tab srx-tab--local" : "srx-tab"}
          data-selected={tab.connectionId === selected ? "true" : undefined}
        >
          <span
            role="tab"
            className="srx-tab__main"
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
            <span className="srx-tab__kind" title={t(`shell.kind.${tab.kind}`)}>
              <Icon name={kindIcon(tab.kind)} size={14} />
              <span className="srx-vh">{t(`shell.kind.${tab.kind}`)}</span>
            </span>
            <span className="srx-tab__name">{tab.name}</span>
          </span>
          <button
            type="button"
            className="srx-tab__x"
            aria-label={t("shell.closeTab", { name: tab.name })}
            onClick={() => onClose(tab.connectionId)}
          >
            <Icon name="close" size={12} />
          </button>
        </span>
      ))}
      <button
        type="button"
        className="srx-tabs__add"
        aria-label={t("shell.newSession")}
        title={t("shell.newSession")}
        aria-haspopup="dialog"
        onClick={(e) => onNew(e.currentTarget)}
      >
        <Icon name="plus" size={14} />
      </button>
    </div>
  );
}
