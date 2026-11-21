import "./shell.css";

import { useTranslation } from "react-i18next";

import { AppMark } from "../theme/AppMark";
import { Icon } from "../theme/Icon";
import { MenuBar } from "./MenuBar";
import { ResizeHandles } from "./ResizeHandles";
import type { WindowApi } from "./windowApi";
import { WindowControls } from "./WindowControls";

/**
 * The title bar the window draws for itself (DESIGN.md 3.1.4, AC-42), left to
 * right: logo, menu, drag area, search, collapse, settings, divider, then the
 * window buttons, with close against the right edge (ADR-0036). Search, collapse
 * and settings hold their place and are disabled until the features exist; the
 * settings button runs the same action as File, Settings once the app gives one.
 *
 * The drag area is only the gap: the buttons and menus are not in it, so a press
 * on them never moves the window. A double click on it maximizes.
 */
export function TitleBar({
  api,
  actions,
  hints = {},
  collapsed = false,
  checked = {},
}: {
  api: WindowApi;
  actions: Readonly<Record<string, () => void>>;
  /** The keys of the menu items that have one, by item id. */
  hints?: Readonly<Record<string, string>>;
  /** Whether the device bar is collapsed, so the button says what it will do. */
  collapsed?: boolean;
  /** The menu items that show a current state (a tick when on). */
  checked?: Readonly<Record<string, boolean>>;
}) {
  const { t } = useTranslation();
  return (
    <>
      <ResizeHandles api={api} />
      <header className="srx-titlebar">
        <div className="srx-titlebar__logo" data-part="logo">
          <AppMark size={18} />
          <span>{t("app.title")}</span>
        </div>
        <div data-part="menu">
          <MenuBar actions={actions} hints={hints} checked={checked} />
        </div>
        <div
          className="srx-titlebar__drag"
          data-part="drag"
          onMouseDown={(e) => {
            if (e.button !== 0) {
              return;
            }
            // A second press in quick succession is a double click: maximize, and
            // do not also start a drag.
            const call = e.detail >= 2 ? api.toggleMaximize : api.startDragging;
            call().catch(() => {});
          }}
        />
        <button type="button" className="srx-titlebar__btn srx-titlebar__search" data-part="search"
          aria-label={t("titlebar.search")}
          title={hints["tools.palette"] === undefined ? undefined : `${t("titlebar.search")} (${hints["tools.palette"]})`}
          disabled={actions["tools.palette"] === undefined}
          onClick={actions["tools.palette"]}
        >
          <Icon name="search" size={12} />
          <span className="srx-titlebar__prompt">{t("titlebar.searchPrompt")}</span>
          {hints["tools.palette"] !== undefined && <kbd className="srx-titlebar__hint">{hints["tools.palette"]}</kbd>}
        </button>
        <button type="button" className="srx-titlebar__btn" data-part="collapse"
          aria-label={collapsed ? t("shell.expand") : t("shell.collapse")}
          title={hints["titlebar.collapse"] === undefined ? undefined : `${collapsed ? t("shell.expand") : t("shell.collapse")} (${hints["titlebar.collapse"]})`}
          disabled={actions["titlebar.collapse"] === undefined}
          onClick={actions["titlebar.collapse"]}
        >
          <Icon name={collapsed ? "panelOpen" : "panelClose"} />
        </button>
        <button type="button" className="srx-titlebar__btn" data-part="settings"
          aria-label={t("titlebar.settings")}
          title={hints["file.settings"] === undefined ? undefined : `${t("titlebar.settings")} (${hints["file.settings"]})`}
          disabled={actions["file.settings"] === undefined}
          onClick={actions["file.settings"]}
        >
          <Icon name="settings" />
        </button>
        <span className="srx-titlebar__divider" data-part="divider" aria-hidden="true" />
        <WindowControls api={api} />
      </header>
    </>
  );
}
