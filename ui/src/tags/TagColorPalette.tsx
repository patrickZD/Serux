import "./tags.css";

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { HUE_COUNT, type TagColor } from "../device/api";

/** Side of the ring's box in px; `tags.css` sets the same size. */
const RING_SIZE = 170;
const GAP = 8;

/** Where the ring goes: under the button, centered on it, and kept inside the window. */
function ringPlace(anchor: DOMRect): { top: number; left: number } {
  const room = (px: number, max: number) => Math.max(GAP, Math.min(px, max - RING_SIZE - GAP));
  const below = anchor.bottom + GAP;
  const top = below + RING_SIZE + GAP > window.innerHeight ? anchor.top - GAP - RING_SIZE : below;
  const middle = anchor.left + anchor.width / 2 - RING_SIZE / 2;
  return { top: room(top, window.innerHeight), left: room(middle, window.innerWidth) };
}

/**
 * The colour of a tag: a button showing the current hue that opens a ring of the
 * 24 hues, 15 degrees apart (ADR-0053). Arrow keys move round the ring, Enter
 * picks, Escape closes. The swatches read `--srx-tag-h<N>`, so no colour value is
 * written here (RL-19).
 */
export function TagColorPalette({
  label,
  value,
  onPick,
}: {
  /** The accessible name of the button, such as "Colour of ACME". */
  label: string;
  value: TagColor;
  onPick: (hue: TagColor) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(value);
  const [place, setPlace] = useState({ top: 0, left: 0 });
  const ring = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const swatches = useRef<Array<HTMLButtonElement | null>>([]);

  // On opening, the checked hue has the focus, so the arrows start from it.
  useEffect(() => {
    if (open) {
      swatches.current[at]?.focus();
    }
  }, [open, at]);

  // A press anywhere else closes the ring, as a menu does.
  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const away = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!ring.current?.contains(target) && !button.current?.contains(target)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };

  const pick = (hue: number) => {
    setOpen(false);
    button.current?.focus();
    onPick(hue);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (step !== undefined) {
      e.preventDefault();
      setAt((now) => (now + step + HUE_COUNT) % HUE_COUNT);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick(at);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };

  return (
    <span className="srx-huepick">
      <button
        ref={button}
        type="button"
        className="srx-huepick__current"
        aria-label={label}
        aria-haspopup="true"
        aria-expanded={open}
        style={{ "--tc": `var(--srx-tag-h${value})` } as React.CSSProperties}
        onClick={(e) => {
          setAt(value);
          setPlace(ringPlace(e.currentTarget.getBoundingClientRect()));
          setOpen(!open);
        }}
      />
      {open &&
        createPortal(
        <div
          ref={ring}
          role="radiogroup"
          aria-label={label}
          className="srx-huepick__ring"
          style={place}
          onKeyDown={onKeyDown}
        >
          {Array.from({ length: HUE_COUNT }, (_, hue) => (
            <button
              key={hue}
              ref={(el) => {
                swatches.current[hue] = el;
              }}
              type="button"
              role="radio"
              aria-checked={hue === value}
              aria-label={t("tags.hue", { degrees: hue * 15 })}
              tabIndex={hue === at ? 0 : -1}
              className="srx-huepick__swatch"
              style={
                {
                  "--tc": `var(--srx-tag-h${hue})`,
                  "--angle": `${hue * 15}deg`,
                } as React.CSSProperties
              }
              onClick={() => pick(hue)}
            />
          ))}
        </div>,
          document.body,
        )}
    </span>
  );
}
