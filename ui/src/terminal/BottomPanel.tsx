import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { ConversationStore } from "../ai/conversationStore";
import { Icon } from "../theme/Icon";
import { readWidth, writeWidth } from "../shell/paneLayout";
import { Splitter } from "../shell/Splitter";
import { MirrorStrip, type Reveal } from "./MirrorStrip";
import type { MirrorApi } from "./mirrorApi";
import { mirrorTurnsOf } from "./mirrorRows";
import "./bottomPanel.css";

// DESIGN.md 3.1.20: the height is kept in the window's localStorage like the side bars' widths.
export const BOTTOM_HEIGHT_KEY = "serux.layout.bottomHeight";
export const BOTTOM_RANGE = { min: 80, max: 480, def: 160 } as const;

type Page = "ai" | "local";

/**
 * Whether the connection has any Agent action on the exec channel. The Agent page
 * appears only then (DESIGN.md 3.1.20), so a session only the person drives shows
 * just the local terminal page.
 */
function useHasAgentActions(connectionId: string | null, store: ConversationStore): boolean {
  const view = useSyncExternalStore(store.subscribe, () =>
    connectionId === null ? null : store.get(connectionId),
  );
  const chat = view?.chat ?? null;
  return useMemo(
    () =>
      connectionId !== null &&
      chat !== null &&
      mirrorTurnsOf(chat.items, { connection: connectionId, live: false, awaiting: new Set() }).length > 0,
    [chat, connectionId],
  );
}

/** One entry from the launch items list (DESIGN.md 4.17.1). */
export interface LaunchItem {
  id: string;
  label: string;
}

export interface BottomPanelProps {
  /** The connection id of the current tab, or null when there is none (welcome/home). */
  connectionId: string | null;
  /** The kind of the current tab. The Agent page shows for serial and SSH once an Agent action exists. */
  tabKind: "serial" | "ssh" | "local" | null;
  store: ConversationStore;
  api: MirrorApi;
  /** The same command as the sidebar's stop (`ai.stop`, RL-05). */
  onStop: () => void;
  /** "View in mirror bar": open the panel and show this call (DESIGN.md 3.6.4). */
  reveal?: Reveal | null;
  /** Whether the panel is open (controlled by parent, toggled via Ctrl+`). */
  open: boolean;
  /** Tell the parent to change `open`. */
  onOpenChange: (next: boolean) => void;
  /** Content rendered on the "本机终端" page (ADR-0071 D1). */
  localContent?: ReactNode;
  /**
   * When true no device terminal sits above the panel. It keeps the same height as
   * under a device terminal and is pushed to the bottom of the column, above the status bar.
   */
  standalone?: boolean;
  // --- ADR-0071 D2: dock controls for the local terminal page ---
  /** Display name of the currently selected local shell (e.g. "PowerShell 7"). */
  localShellLabel?: string;
  /** Available shell launch items for the "+" dropdown. */
  launchItems?: readonly LaunchItem[];
  /** Open a new local terminal with the given launch item id. */
  onNewLocal?: (itemId: string) => void;
  /** Close/kill the currently selected local terminal. */
  onKillLocal?: () => void;
  /** Open local terminals, for the shell-label dropdown to switch between. */
  localTerminals?: readonly { id: string; name: string; active: boolean }[];
  /** Select a local terminal by its connection id. */
  onSelectLocal?: (id: string) => void;
}
/**
 * The panel under the terminal (DESIGN.md 3.1.20, ADR-0071, figure 5). Fully
 * hidden by default, opened via Ctrl+` or auto-opened when AI activity starts.
 *
 * Layout: an outer fragment is always mounted. It contains:
 * 1. A hidden sensor div that keeps the MirrorStrip alive for activity
 *    detection even when the panel is visually closed.
 * 2. The visible panel UI (splitter, dock bar, body) only when `open`.
 *
 * Body is a flex row: main content (flex:1) + optional right sidebar listing
 * open local terminals (140 px, figure 5 `.dkb .sl`).
 */
export function BottomPanel({
  connectionId,
  tabKind,
  store,
  api,
  onStop,
  reveal = null,
  open,
  onOpenChange,
  localContent,
  standalone = false,
  localShellLabel,
  launchItems,
  onNewLocal,
  onKillLocal,
  localTerminals,
  onSelectLocal,
}: BottomPanelProps) {
  const { t } = useTranslation();
  const hasActions = useHasAgentActions(connectionId, store);
  const aiTab = tabKind === "ssh" || tabKind === "serial";
  const showAi = aiTab && hasActions;
  const [page, setPage] = useState<Page>(showAi ? "ai" : "local");
  const [height, setHeight] = useState(
    () => readWidth(BOTTOM_HEIGHT_KEY, BOTTOM_RANGE),
  );
  const wasBusy = useRef(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [maximized, setMaximized] = useState(false);
  // Height saved before maximizing so restore goes back to it.
  const preMaxHeight = useRef(height);

  useEffect(() => {
    if (!showAi && page === "ai") setPage("local");
  }, [showAi, page]);

  // The first Agent action of a session brings its page forward, so the panel that
  // opens for it shows the action and not the local terminal.
  const hadActions = useRef(hasActions);
  useEffect(() => {
    if (hasActions && !hadActions.current && aiTab) setPage("ai");
    hadActions.current = hasActions;
  }, [hasActions, aiTab]);

  useEffect(() => {
    if (reveal !== null) {
      setPage("ai");
      onOpenChange(true);
    }
  }, [reveal, onOpenChange]);

  const onActive = useCallback(
    (busy: boolean) => {
      if (busy && !wasBusy.current) onOpenChange(true);
      wasBusy.current = busy;
    },
    [onOpenChange],
  );

  const onHeight = useCallback((value: number) => {
    setHeight(value);
    writeWidth(BOTTOM_HEIGHT_KEY, value);
    // Manual resize exits maximized state.
    setMaximized(false);
  }, []);

  /** Toggle between maximized (fills main area) and normal height. */
  const toggleMaximize = useCallback(() => {
    setMaximized((prev) => {
      if (prev) {
        // Restore to the height saved before maximizing.
        setHeight(preMaxHeight.current);
        writeWidth(BOTTOM_HEIGHT_KEY, preMaxHeight.current);
        return false;
      }
      preMaxHeight.current = height;
      return true;
    });
  }, [height]);

  const aiPageVisible = open && page === "ai";
  const localPageVisible = open && page === "local";
  // When maximized, use CSS calc to fill the viewport minus the title bar.
  const bodyHeight = maximized ? "calc(100vh - 90px)" : height;

  return (
    <>
      {/* Always-mounted sensor: keeps the MirrorStrip alive for activity
          detection while the panel is closed. Hidden, zero layout cost. */}
      {aiTab && connectionId !== null && !aiPageVisible && (
        <div hidden aria-hidden="true" className="srx-bottom__sensor">
          <MirrorStrip
            connectionId={connectionId}
            store={store}
            api={api}
            onStop={onStop}
            onActive={onActive}
            reveal={reveal}
          />
        </div>
      )}
      {open && (
        <section
          className="srx-bottom"
          aria-label={t("bottom.title")}
          style={standalone ? { marginTop: "auto" } : undefined}
        >
          <Splitter
            value={height}
            min={BOTTOM_RANGE.min}
            max={BOTTOM_RANGE.max}
            defaultValue={BOTTOM_RANGE.def}
            direction={-1}
            orientation="horizontal"
            onChange={onHeight}
            label={t("mirror.resize")}
          />
          {/* Dock bar — figure 5 `.dk` */}
          <div className="srx-bottom__dock">
            {showAi && (
              <button
                type="button"
                className={`srx-bottom__tab${page === "ai" ? " srx-bottom__tab--on" : ""}`}
                onClick={() => setPage("ai")}
              >
                {t("bottom.ai")}
                {/* Activity dot, like figure 5 `.dk .tb i` */}
                {wasBusy.current && <i className="srx-bottom__dot" />}
              </button>
            )}
            <button
              type="button"
              className={`srx-bottom__tab${page === "local" ? " srx-bottom__tab--on" : ""}`}
              onClick={() => setPage("local")}
            >
              {t("bottom.local")}
            </button>
            <span className="srx-bottom__sep" />
            {/* ADR-0071 D2: dock controls for the local terminal page. */}
            {localPageVisible && (
              <LocalDock
                shellLabel={localShellLabel}
                launchItems={launchItems}
                menuOpen={menuOpen}
                onMenuToggle={() => setMenuOpen((v) => !v)}
                onMenuClose={() => setMenuOpen(false)}
                onNewLocal={onNewLocal}
                onKillLocal={onKillLocal}
                localTerminals={localTerminals}
                onSelectLocal={onSelectLocal}
              />
            )}
            {/* Maximize / collapse — figure 5 chevron-up icon */}
            <button
              type="button"
              className="srx-bottom__act"
              title={t(maximized ? "bottom.collapse" : "bottom.maximize")}
              aria-label={t(maximized ? "bottom.collapse" : "bottom.maximize")}
              onClick={toggleMaximize}
            >
              <Icon name={maximized ? "chevronDown" : "chevronUp"} size={14} />
            </button>
            {/* Hide panel — figure 5 × icon */}
            <button
              type="button"
              className="srx-bottom__act"
              title={t("bottom.hide")}
              aria-label={t("bottom.hide")}
              onClick={() => onOpenChange(false)}
            >
              <Icon name="close" size={14} />
            </button>
          </div>
          {/* Body — figure 5 `.dkb`: flex row with content + sidebar */}
          <div className="srx-bottom__body" style={{ height: bodyHeight }}>
            {aiPageVisible && connectionId !== null && (
              <div className="srx-bottom__content srx-bottom__content--ai">
                <MirrorStrip
                  connectionId={connectionId}
                  store={store}
                  api={api}
                  onStop={onStop}
                  onActive={onActive}
                  reveal={reveal}
                />
              </div>
            )}
            {page === "local" && (
              <div className="srx-bottom__content">
                {localContent ?? (
                  <div className="srx-bottom__local-placeholder">
                    <p className="srx-bottom__empty">{t("bottom.localEmpty")}</p>
                  </div>
                )}
              </div>
            )}
          </div>
        </section>
      )}
    </>
  );
}

/**
 * ADR-0071 D2: the dock controls shown on the right when the "本机终端" page
 * is active. Figure 5 `.dk` right side: terminal-icon + shell name, +dropdown,
 * split, kill, more.
 */
function LocalDock({
  shellLabel,
  launchItems,
  menuOpen,
  onMenuToggle,
  onMenuClose,
  onNewLocal,
  onKillLocal,
  localTerminals,
  onSelectLocal,
}: {
  shellLabel?: string;
  launchItems?: readonly LaunchItem[];
  menuOpen: boolean;
  onMenuToggle: () => void;
  onMenuClose: () => void;
  onNewLocal?: (itemId: string) => void;
  onKillLocal?: () => void;
  localTerminals?: readonly { id: string; name: string; active: boolean }[];
  onSelectLocal?: (id: string) => void;
}) {
  const { t } = useTranslation();
  const menuRef = useRef<HTMLDivElement>(null);
  const [shellMenuOpen, setShellMenuOpen] = useState(false);
  const shellRef = useRef<HTMLDivElement>(null);

  // Close dropdowns when clicking outside.
  useEffect(() => {
    if (!menuOpen && !shellMenuOpen) return;
    const handler = (e: MouseEvent) => {
      if (menuOpen && menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onMenuClose();
      }
      if (shellMenuOpen && shellRef.current && !shellRef.current.contains(e.target as Node)) {
        setShellMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [menuOpen, shellMenuOpen, onMenuClose]);

  const hasMultiple = localTerminals !== undefined && localTerminals.length > 1;

  return (
    <>
      {/* Shell icon + label — clickable dropdown when multiple terminals open */}
      {shellLabel !== undefined && (
        <div className="srx-bottom__shell-wrap" ref={shellRef}>
          <button
            type="button"
            className="srx-bottom__shell"
            onClick={hasMultiple ? () => setShellMenuOpen((v) => !v) : undefined}
            style={hasMultiple ? undefined : { cursor: "default" }}
          >
            <Icon name="terminal" size={14} />
            {shellLabel}
            {hasMultiple && <Icon name="chevronDown" size={10} />}
          </button>
          {shellMenuOpen && localTerminals !== undefined && onSelectLocal !== undefined && (
            <ul className="srx-bottom__menu" role="menu">
              {localTerminals.map((lt) => (
                <li key={lt.id} role="none">
                  <button
                    type="button"
                    role="menuitem"
                    className={`srx-bottom__menu-item${lt.active ? " srx-bottom__menu-item--on" : ""}`}
                    onClick={() => {
                      onSelectLocal(lt.id);
                      setShellMenuOpen(false);
                    }}
                  >
                    <Icon name="terminal" size={14} />
                    {lt.name}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {/* "+" dropdown: new terminal from available shells — figure 5 `.dk .ib.dd` */}
      {onNewLocal !== undefined && launchItems !== undefined && launchItems.length > 0 && (
        <div className="srx-bottom__new" ref={menuRef}>
          <button
            type="button"
            className="srx-bottom__act srx-bottom__act--dd"
            title={t("bottom.newTerminal")}
            aria-label={t("bottom.newTerminal")}
            aria-expanded={menuOpen}
            onClick={onMenuToggle}
          >
            <Icon name="plus" size={14} />
            <Icon name="chevronDown" size={10} />
          </button>
          {menuOpen && (
            <ul className="srx-bottom__menu" role="menu">
              {launchItems.map((item) => (
                <li key={item.id} role="none">
                  <button
                    type="button"
                    role="menuitem"
                    className="srx-bottom__menu-item"
                    onClick={() => {
                      onNewLocal(item.id);
                      onMenuClose();
                    }}
                  >
                    <Icon name="terminal" size={14} />
                    {item.label}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {/* Split — figure 5 columns icon */}
      <button
        type="button"
        className="srx-bottom__act"
        title={t("bottom.split")}
        aria-label={t("bottom.split")}
      >
        <Icon name="columns" size={14} />
      </button>
      {/* Kill/close — figure 5 trash icon */}
      {onKillLocal !== undefined && (
        <button
          type="button"
          className="srx-bottom__act"
          title={t("bottom.killTerminal")}
          aria-label={t("bottom.killTerminal")}
          onClick={onKillLocal}
        >
          <Icon name="trash" size={14} />
        </button>
      )}
      {/* More — figure 5 three dots */}
      <button
        type="button"
        className="srx-bottom__act"
        title={t("bottom.more")}
        aria-label={t("bottom.more")}
      >
        <Icon name="moreH" size={14} />
      </button>
    </>
  );
}
