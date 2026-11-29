import "./tags.css";

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import type { TagColor } from "../device/api";
import { HUE_DEGREES, SWATCH_COUNT, hueColor, swatchAt, swatchHue } from "./hue";

/** Size of the panel in px; `tags.css` sets the same size. */
const PANEL_WIDTH = 170;
const PANEL_HEIGHT = 214;
const GAP = 8;

/** Where the panel goes: under the button, centered on it, and kept inside the window. */
function panelPlace(anchor: DOMRect): { top: number; left: number } {
  const room = (px: number, size: number, max: number) => Math.max(GAP, Math.min(px, max - size - GAP));
  const below = anchor.bottom + GAP;
  const top = below + PANEL_HEIGHT + GAP > window.innerHeight ? anchor.top - GAP - PANEL_HEIGHT : below;
  const middle = anchor.left + anchor.width / 2 - PANEL_WIDTH / 2;
  return {
    top: room(top, PANEL_HEIGHT, window.innerHeight),
    left: room(middle, PANEL_WIDTH, window.innerWidth),
  };
}

/**
 * The colour of a tag: a button showing the current hue that opens a panel with a
 * ring of 24 swatches, 15 degrees apart, and a slider under it over every whole
 * degree from 0 to 359 (ADR-0054). Both choose the same value. Arrow keys move
 * round the ring, Enter picks, Escape closes. A swatch or Enter saves and closes;
 * the slider saves where it is left and stays open, so the hue can be tuned. The
 * colours come from `--srx-tag-l` and `--srx-tag-c`, so no colour value is written
 * here (RL-19).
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
  const [at, setAt] = useState(swatchAt(value));
  // The hue shown while the slider is dragged; it is saved when the drag ends.
  const [draft, setDraft] = useState(value);
  const [place, setPlace] = useState({ top: 0, left: 0 });
  const panel = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const slider = useRef<HTMLInputElement>(null);
  const swatches = useRef<Array<HTMLButtonElement | null>>([]);
  // Set by an arrow key, so the focus follows `at` only for that and not on opening.
  const arrowed = useRef(false);

  // On opening, the checked swatch has the focus, so the arrows start from it. A hue
  // between swatches checks none, and the slider has the focus instead.
  useEffect(() => {
    if (!open) {
      return;
    }
    if (swatchHue(swatchAt(value)) === value) {
      swatches.current[swatchAt(value)]?.focus();
    } else {
      slider.current?.focus();
    }
    // Only when the panel opens: the arrow keys move the focus themselves (below).
  }, [open]);

  // An arrow key on the ring moves `at`, and the swatch there takes the focus.
  useEffect(() => {
    if (arrowed.current) {
      arrowed.current = false;
      swatches.current[at]?.focus();
    }
  }, [at]);

  // A press anywhere else closes the panel, as a menu does.
  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const away = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!panel.current?.contains(target) && !button.current?.contains(target)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  // `change` is the browser's "the slider was let go" event; `input` fires all the way
  // through a drag. React's onChange hears both, so the save listens for `change` itself.
  useEffect(() => {
    const el = slider.current;
    if (!open || el === null) {
      return undefined;
    }
    const save = () => onPick(Number(el.value));
    el.addEventListener("change", save);
    return () => el.removeEventListener("change", save);
  }, [open, onPick]);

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
    if (e.target === slider.current) {
      // The slider keeps its own arrow keys; Enter and Escape close the panel.
      if (e.key === "Escape" || e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        close();
      }
      return;
    }
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (step !== undefined) {
      e.preventDefault();
      arrowed.current = true;
      setAt((now) => (now + step + SWATCH_COUNT) % SWATCH_COUNT);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick(swatchHue(at));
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
        style={{ "--tc": hueColor(open ? draft : value) } as React.CSSProperties}
        onClick={(e) => {
          setAt(swatchAt(value));
          setDraft(value);
          setPlace(panelPlace(e.currentTarget.getBoundingClientRect()));
          setOpen(!open);
        }}
      />
      {open &&
        createPortal(
          <div ref={panel} className="srx-huepick__panel" style={place} onKeyDown={onKeyDown}>
            <div role="radiogroup" aria-label={label} className="srx-huepick__ring">
              {Array.from({ length: SWATCH_COUNT }, (_, index) => {
                const hue = swatchHue(index);
                return (
                  <button
                    key={hue}
                    ref={(el) => {
                      swatches.current[index] = el;
                    }}
                    type="button"
                    role="radio"
                    aria-checked={hue === value}
                    aria-label={t("tags.hue", { degrees: hue })}
                    tabIndex={index === at ? 0 : -1}
                    className="srx-huepick__swatch"
                    style={{ "--tc": hueColor(hue), "--angle": `${hue}deg` } as React.CSSProperties}
                    onClick={() => pick(hue)}
                  />
                );
              })}
            </div>
            <input
              ref={slider}
              type="range"
              min={0}
              max={HUE_DEGREES - 1}
              step={1}
              value={draft}
              aria-label={t("tags.hueSlider")}
              aria-valuetext={t("tags.hue", { degrees: draft })}
              className="srx-huepick__slider"
              style={{ "--tc": hueColor(draft) } as React.CSSProperties}
              onChange={(e) => setDraft(Number(e.target.value))}
            />
          </div>,
          document.body,
        )}
    </span>
  );
}
