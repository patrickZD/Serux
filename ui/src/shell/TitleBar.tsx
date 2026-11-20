import "./shell.css";

import { useTranslation } from "react-i18next";

import { MenuBar } from "./MenuBar";
import { ResizeHandles } from "./ResizeHandles";
import type { WindowApi } from "./windowApi";
import { WindowControls } from "./WindowControls";

const SEARCH = "M7 12a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM11 11l3 3";
const COLLAPSE = "M2.5 3.5h11v9h-11zM6.5 3.5v9";
const GEAR =
  "M8 10.2a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4zM8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1";

function Glyph({ d }: { d: string }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.2" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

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
}: {
  api: WindowApi;
  actions: Readonly<Record<string, () => void>>;
  /** The keys of the menu items that have one, by item id. */
  hints?: Readonly<Record<string, string>>;
  /** Whether the device bar is collapsed, so the button says what it will do. */
  collapsed?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      <ResizeHandles api={api} />
      <header className="srx-titlebar">
        <div className="srx-titlebar__logo" data-part="logo">
          <span className="srx-titlebar__mark" aria-hidden="true" />
          <span>{t("app.title")}</span>
        </div>
        <div data-part="menu">
          <MenuBar actions={actions} hints={hints} />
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
        <button type="button" className="srx-titlebar__btn" data-part="search"
          aria-label={t("titlebar.search")}
          title={hints["tools.palette"] === undefined ? undefined : `${t("titlebar.search")} (${hints["tools.palette"]})`}
          disabled={actions["tools.palette"] === undefined}
          onClick={actions["tools.palette"]}
        >
          <Glyph d={SEARCH} />
        </button>
        <button type="button" className="srx-titlebar__btn" data-part="collapse"
          aria-label={collapsed ? t("shell.expand") : t("shell.collapse")}
          title={hints["titlebar.collapse"] === undefined ? undefined : `${collapsed ? t("shell.expand") : t("shell.collapse")} (${hints["titlebar.collapse"]})`}
          disabled={actions["titlebar.collapse"] === undefined}
          onClick={actions["titlebar.collapse"]}
        >
          <Glyph d={COLLAPSE} />
        </button>
        <button type="button" className="srx-titlebar__btn" data-part="settings"
          aria-label={t("titlebar.settings")}
          title={hints["file.settings"] === undefined ? undefined : `${t("titlebar.settings")} (${hints["file.settings"]})`}
          disabled={actions["file.settings"] === undefined}
          onClick={actions["file.settings"]}
        >
          <Glyph d={GEAR} />
        </button>
        <span className="srx-titlebar__divider" data-part="divider" aria-hidden="true" />
        <WindowControls api={api} />
      </header>
    </>
  );
}
