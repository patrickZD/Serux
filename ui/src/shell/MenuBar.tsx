import "./shell.css";

import { Fragment, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

/** The menus and their items, in the fixed order of DESIGN.md 3.1.1. */
export const MENUS = [
  { id: "file", items: ["file.export", "file.settings", "file.exit"] },
  { id: "edit", items: ["edit.copy", "edit.paste", "edit.find"] },
  {
    id: "view",
    items: ["view.sidebar", "view.ai-sidebar", "view.text", "view.hex", "view.utf8", "view.gbk", "view.timestamps"],
  },
  {
    id: "session",
    items: [
      "session.new",
      "session.next-tab",
      "session.close-tab",
    ],
  },
  { id: "device", items: ["device.new", "device.manager"] },
  { id: "tools", items: ["tools.palette"] },
  { id: "help", items: ["help.keys", "help.whats-new", "help.about"] },
] as const;

/**
 * Where a new group starts in a menu (mockup figure 3): a line is drawn before
 * these items. Only the look changes; the items and their order are DESIGN.md 3.1.1.
 */
const GROUP_STARTS: ReadonlySet<string> = new Set([
  "file.settings",
  "file.exit",
  "edit.find",
  "view.text",
  "view.utf8",
  "view.timestamps",
  "session.next-tab",
  "help.about",
]);

/** `Ctrl+T` as the ARIA shortcut form, `Control+T`. */
const ariaKeys = (keys: string) =>
  keys
    .split("+")
    .map((part) => (part === "Ctrl" ? "Control" : part))
    .join("+");

/**
 * The menu bar in the title bar. An item with no action is drawn disabled in its
 * place and does nothing: hiding it would move the others around, and a live-looking
 * item that does nothing is worse. A key is shown only beside an item whose command
 * works, since a key that does nothing is worse than none.
 *
 * Follows the ARIA menubar pattern: left and right move between menus, up and
 * down between items (a disabled one can be focused), Enter runs, Escape closes
 * and returns the focus to the menu title.
 */
export function MenuBar({
  actions,
  hints = {},
  checked = {},
}: {
  actions: Readonly<Record<string, () => void>>;
  /** The keys of the items that have one, by item id. Only for commands that work. */
  hints?: Readonly<Record<string, string>>;
  /** The items that show a current state, by item id: true is on. Others are plain items. */
  checked?: Readonly<Record<string, boolean>>;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<number | null>(null);
  // `active` is the item that takes Tab (roving tabindex). `lit` is the one item drawn
  // highlighted, or none: the pointer, the arrow keys and focus all move this one value, so
  // two items can never look selected at once. A click that opens the menu lights nothing.
  const [active, setActive] = useState(0);
  const [lit, setLit] = useState<number | null>(null);
  const list = useRef<HTMLDivElement>(null);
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
    if (open === null) {
      return;
    }
    // With nothing lit the list itself holds the focus, so the arrow keys still work.
    (lit === null ? list.current : items.current[lit])?.focus();
  }, [open, lit]);

  const openMenu = (index: number, byKeyboard = true) => {
    setOpen(index);
    setActive(0);
    setLit(byKeyboard ? 0 : null);
  };

  const light = (index: number) => {
    setActive(index);
    setLit(index);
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
      light(lit === null ? active : (lit + 1) % count);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      light(lit === null ? active : (lit - 1 + count) % count);
    } else if (e.key === "Escape") {
      e.preventDefault();
      setOpen(null);
      titles.current[menuIndex]?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      const id = MENUS[menuIndex]?.items[lit ?? active];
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
            onClick={(e) => (open === mi ? setOpen(null) : openMenu(mi, e.detail === 0))}
            onMouseEnter={() => open !== null && open !== mi && openMenu(mi, false)}
          >
            {t(`menu.${menu.id}`)}
          </button>
          {open === mi && (
            <div
              role="menu"
              aria-label={t(`menu.${menu.id}`)}
              className="srx-menu__list"
              ref={list}
              tabIndex={-1}
              onKeyDown={(e) => onKeyDown(e, mi)}
              onMouseLeave={() => setLit(null)}
            >
              {menu.items.map((id, ii) => {
                const enabled = actions[id] !== undefined;
                const state = checked[id];
                return (
                  <Fragment key={id}>
                    {GROUP_STARTS.has(id) && <div role="separator" className="srx-menu__sep" />}
                    <button
                      type="button"
                      role={state === undefined ? "menuitem" : "menuitemcheckbox"}
                      aria-checked={state}
                      className="srx-menu__item"
                      aria-disabled={!enabled}
                      data-lit={lit === ii ? "" : undefined}
                      tabIndex={ii === active ? 0 : -1}
                      onMouseMove={() => lit !== ii && light(ii)}
                      onFocus={() => lit !== ii && light(ii)}
                      ref={(el) => {
                        items.current[ii] = el;
                      }}
                      aria-label={t(`menu.item.${id}`)}
                      aria-keyshortcuts={hints[id] === undefined ? undefined : ariaKeys(hints[id])}
                      onClick={() => run(id)}
                    >
                      {t(`menu.item.${id}`)}
                      {hints[id] !== undefined && <kbd className="srx-menu__key">{hints[id]}</kbd>}
                    </button>
                  </Fragment>
                );
              })}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
