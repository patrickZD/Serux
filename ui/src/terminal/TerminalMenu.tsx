import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";

export type MenuAction = "copy" | "paste" | "selectAll" | "clear" | "find";

const ITEMS: ReadonlyArray<{ action: MenuAction; icon: IconName; keys: string }> = [
  { action: "copy", icon: "copy", keys: "Ctrl+Shift+C" },
  { action: "paste", icon: "paste", keys: "Ctrl+V" },
  { action: "selectAll", icon: "selectAll", keys: "" },
  { action: "clear", icon: "clearScreen", keys: "" },
  { action: "find", icon: "search", keys: "Ctrl+F" },
];

/**
 * The terminal's right-click menu (DESIGN.md 3.1.10). A right click never sends
 * anything to the device by itself: pasting is a choice in the menu, so a stray
 * click cannot run a command.
 *
 * ARIA menu: up and down move, Enter runs, Escape closes. It closes on any click
 * outside it, and hands the focus back to the terminal through `onClose`.
 */
export function TerminalMenu({
  x,
  y,
  canCopy,
  onAction,
  onClose,
}: {
  /** Where the click was, inside the terminal panel. */
  x: number;
  y: number;
  canCopy: boolean;
  onAction: (action: MenuAction) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const root = useRef<HTMLDivElement>(null);
  const items = useRef<Array<HTMLButtonElement | null>>([]);
  const enabled = (a: MenuAction) => a !== "copy" || canCopy;
  const first = ITEMS.findIndex((i) => enabled(i.action));
  const [active, setActive] = useState(first < 0 ? 0 : first);
  // Kept inside the panel: a menu opened near the right or bottom edge moves in.
  const [place, setPlace] = useState({ left: x, top: y });

  useEffect(() => {
    items.current[active]?.focus();
  }, [active]);

  useEffect(() => {
    const el = root.current;
    const box = el?.offsetParent;
    if (el !== null && el !== undefined && box instanceof HTMLElement) {
      const left = Math.max(4, Math.min(x, box.clientWidth - el.offsetWidth - 4));
      const top = Math.max(4, Math.min(y, box.clientHeight - el.offsetHeight - 4));
      setPlace({ left, top });
    }
  }, [x, y]);

  useEffect(() => {
    const away = (e: MouseEvent) => {
      if (root.current !== null && !root.current.contains(e.target as Node)) {
        onClose();
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);

  const move = (step: 1 | -1) => {
    for (let i = 1; i <= ITEMS.length; i += 1) {
      const next = (active + step * i + ITEMS.length) % ITEMS.length;
      const item = ITEMS[next];
      if (item !== undefined && enabled(item.action)) {
        setActive(next);
        return;
      }
    }
  };

  return (
    <div
      ref={root}
      role="menu"
      aria-label={t("termMenu.label")}
      className="srx-tmenu"
      style={{ left: place.left, top: place.top }}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        if (e.key === "ArrowDown") {
          e.preventDefault();
          move(1);
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          move(-1);
        } else if (e.key === "Escape" || e.key === "Tab") {
          e.preventDefault();
          onClose();
        }
      }}
    >
      {ITEMS.map((item, i) => [
        item.action === "clear" ? <div key="sep" role="separator" className="srx-tmenu__sep" /> : null,
        <button
          key={item.action}
          ref={(el) => {
            items.current[i] = el;
          }}
          type="button"
          role="menuitem"
          className="srx-tmenu__item"
          tabIndex={i === active ? 0 : -1}
          disabled={!enabled(item.action)}
          aria-keyshortcuts={item.keys === "" ? undefined : item.keys.replace("Ctrl", "Control")}
          onClick={() => onAction(item.action)}
        >
          <Icon name={item.icon} size={14} />
          <span className="srx-tmenu__label">{t(`termMenu.${item.action}`)}</span>
          {item.keys !== "" && <kbd className="srx-tmenu__key">{item.keys}</kbd>}
        </button>,
      ])}
    </div>
  );
}
