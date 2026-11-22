import "./shell.css";

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";

export type NewSessionKind = "serial" | "ssh";

// The local terminal is not listed until it exists (ROADMAP v0.2.5).
const ITEMS: ReadonlyArray<{ kind: NewSessionKind; icon: IconName }> = [
  { kind: "serial", icon: "serial" },
  { kind: "ssh", icon: "ssh" },
];

const GAP = 4;

/**
 * The small menu that asks what kind of session to make (DESIGN.md 3.1.17).
 * It hangs under `anchor`, the control that opened it, and is fixed to the
 * window so no scrolling or clipped ancestor cuts it off.
 *
 * ARIA menu: up and down move and wrap, Enter or a click picks, Escape and Tab
 * close. A press anywhere outside closes it; a press on the anchor is left to the
 * anchor, which toggles. The caller gives the focus back to the anchor on close.
 */
export function NewSessionMenu({
  anchor,
  onPick,
  onClose,
}: {
  anchor: HTMLElement;
  onPick: (kind: NewSessionKind) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const root = useRef<HTMLDivElement>(null);
  const items = useRef<Array<HTMLButtonElement | null>>([]);
  const [active, setActive] = useState(0);
  const [place, setPlace] = useState(() => {
    const box = anchor.getBoundingClientRect();
    return { left: box.left, top: box.bottom + GAP };
  });

  useEffect(() => {
    items.current[active]?.focus();
  }, [active]);

  // Moved inside the window when it would not fit at the right or bottom edge.
  useEffect(() => {
    const el = root.current;
    if (el === null) {
      return;
    }
    const box = anchor.getBoundingClientRect();
    const left = Math.max(GAP, Math.min(box.left, window.innerWidth - el.offsetWidth - GAP));
    const top = Math.max(GAP, Math.min(box.bottom + GAP, window.innerHeight - el.offsetHeight - GAP));
    setPlace({ left, top });
  }, [anchor]);

  useEffect(() => {
    const away = (e: MouseEvent) => {
      const target = e.target as Node;
      if (root.current !== null && !root.current.contains(target) && !anchor.contains(target)) {
        onClose();
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [anchor, onClose]);

  const move = (step: 1 | -1) => setActive((i) => (i + step + ITEMS.length) % ITEMS.length);

  return (
    <div
      ref={root}
      role="menu"
      aria-label={t("shell.newSession")}
      className="srx-newmenu"
      style={{ left: place.left, top: place.top }}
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
      {ITEMS.map((item, i) => (
        <button
          key={item.kind}
          ref={(el) => {
            items.current[i] = el;
          }}
          type="button"
          role="menuitem"
          className="srx-newmenu__item"
          tabIndex={i === active ? 0 : -1}
          onClick={() => onPick(item.kind)}
        >
          <Icon name={item.icon} size={14} />
          <span>{t(`shell.newSessionKind.${item.kind}`)}</span>
        </button>
      ))}
    </div>
  );
}
