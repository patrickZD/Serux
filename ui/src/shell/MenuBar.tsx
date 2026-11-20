import "./shell.css";

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

/** The menus and their items, in the fixed order of DESIGN.md 3.1.1. */
export const MENUS = [
  { id: "file", items: ["file.export", "file.settings", "file.exit"] },
  { id: "edit", items: ["edit.copy", "edit.paste", "edit.find"] },
  {
    id: "view",
    items: ["view.sidebar", "view.text", "view.hex", "view.utf8", "view.gbk", "view.timestamps"],
  },
  {
    id: "session",
    items: [
      "session.new",
      "session.new-serial",
      "session.new-ssh",
      "session.next-tab",
      "session.close-tab",
      "session.break",
    ],
  },
  { id: "device", items: ["device.new", "device.manager"] },
  { id: "tools", items: ["tools.palette", "tools.stats"] },
  { id: "help", items: ["help.keys", "help.about"] },
] as const;

/**
 * The menu bar in the title bar. An item with no action is drawn disabled in its
 * place and does nothing: hiding it would move the others around, and a live-looking
 * item that does nothing is worse. No shortcut is shown, since none works yet.
 *
 * Follows the ARIA menubar pattern: left and right move between menus, up and
 * down between items (a disabled one can be focused), Enter runs, Escape closes
 * and returns the focus to the menu title.
 */
export function MenuBar({ actions }: { actions: Readonly<Record<string, () => void>> }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<number | null>(null);
  const [active, setActive] = useState(0);
  const root = useRef<HTMLDivElement>(null);
  const titles = useRef<Array<HTMLButtonElement | null>>([]);
  const items = useRef<Array<HTMLButtonElement | null>>([]);

  useEffect(() => {
    if (open === null) {
      return;
    }
    const away = (e: MouseEvent) => {
      if (root.current !== null && !root.current.contains(e.target as Node)) {
        setOpen(null);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  useEffect(() => {
    if (open !== null) {
      items.current[active]?.focus();
    }
  }, [open, active]);

  const openMenu = (index: number) => {
    setOpen(index);
    setActive(0);
  };

  const run = (id: string) => {
    const action = actions[id];
    if (action === undefined) {
      return;
    }
    setOpen(null);
    action();
  };

  const onKeyDown = (e: React.KeyboardEvent, menuIndex: number) => {
    const count = MENUS[menuIndex]?.items.length ?? 0;
    const move = (to: number) => {
      e.preventDefault();
      openMenu((to + MENUS.length) % MENUS.length);
    };
    if (e.key === "ArrowRight") {
      move(menuIndex + 1);
    } else if (e.key === "ArrowLeft") {
      move(menuIndex - 1);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => (a + 1) % count);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => (a - 1 + count) % count);
    } else if (e.key === "Escape") {
      e.preventDefault();
      setOpen(null);
      titles.current[menuIndex]?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      const id = MENUS[menuIndex]?.items[active];
      if (id !== undefined) {
        run(id);
      }
    }
  };

  return (
    <div className="srx-menubar" role="menubar" ref={root} aria-label={t("menu.bar")}>
      {MENUS.map((menu, mi) => (
        <div key={menu.id} className="srx-menu">
          <button
            type="button"
            role="menuitem"
            className="srx-menu__title"
            aria-haspopup="menu"
            aria-expanded={open === mi}
            ref={(el) => {
              titles.current[mi] = el;
            }}
            onClick={() => (open === mi ? setOpen(null) : openMenu(mi))}
            onMouseEnter={() => open !== null && open !== mi && openMenu(mi)}
          >
            {t(`menu.${menu.id}`)}
          </button>
          {open === mi && (
            <div
              role="menu"
              aria-label={t(`menu.${menu.id}`)}
              className="srx-menu__list"
              onKeyDown={(e) => onKeyDown(e, mi)}
            >
              {menu.items.map((id, ii) => {
                const enabled = actions[id] !== undefined;
                return (
                  <button
                    key={id}
                    type="button"
                    role="menuitem"
                    className="srx-menu__item"
                    aria-disabled={!enabled}
                    tabIndex={ii === active ? 0 : -1}
                    ref={(el) => {
                      items.current[ii] = el;
                    }}
                    onClick={() => run(id)}
                  >
                    {t(`menu.item.${id}`)}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
