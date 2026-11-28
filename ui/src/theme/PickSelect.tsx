import "./dialog.css";

import { useId, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";

import { usePlace } from "./SuggestInput";

export interface PickOption {
  value: string;
  label: string;
}

/**
 * A single choice from a short list, drawn by the app. It replaces `<select>`, whose list the
 * engine draws in its own grey and cannot be styled (maintainer 2026-11-28); the list is the one
 * of the device form's suggestions, with `--srx-*` colours (RL-19) and outside the dialog's
 * scrolling body. A combobox for assistive technology: the button names the choice and the list
 * is its popup.
 */
export function PickSelect({
  id,
  value,
  onChange,
  options,
}: {
  id: string;
  value: string;
  onChange: (next: string) => void;
  options: readonly PickOption[];
}) {
  const listId = useId();
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const place = usePlace(open, button);
  const chosen = options.find((o) => o.value === value) ?? options[0];

  const show = (next: boolean) => {
    setOpen(next);
    setActive(next ? Math.max(0, options.findIndex((o) => o.value === value)) : -1);
  };
  const pick = (at: number) => {
    const option = options[at];
    if (option !== undefined) {
      onChange(option.value);
    }
    show(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0) {
      event.preventDefault();
      if (!open) {
        show(true);
      } else {
        setActive((at) => (at + step + options.length) % options.length);
      }
    } else if (event.key === "Escape" && open) {
      // Esc belongs to the list while it is open; otherwise the dialog closes.
      event.preventDefault();
      event.stopPropagation();
      show(false);
    } else if (event.key === "Enter" && open && active >= 0) {
      event.preventDefault();
      event.stopPropagation();
      pick(active);
    }
  };

  return (
    <span className="srx-suggest srx-pick">
      <button
        ref={button}
        id={id}
        type="button"
        role="combobox"
        className="srx-pick__btn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={open && active >= 0 ? `${listId}-${active}` : undefined}
        onClick={() => show(!open)}
        onBlur={() => show(false)}
        onKeyDown={onKeyDown}
      >
        {chosen?.label ?? ""}
      </button>
      <span className="srx-pick__chev" aria-hidden="true" />
      {open &&
        createPortal(
          <div id={listId} role="listbox" className="srx-suggest__list" style={place} data-no-drag="">
            {options.map((o, i) => (
              <div
                key={o.value}
                id={`${listId}-${i}`}
                role="option"
                aria-selected={o.value === value}
                className={i === active ? "srx-suggest__item srx-suggest__item--on" : "srx-suggest__item"}
                // Mouse down, not click: the button keeps the focus, so its blur does not
                // close the list before the pick lands.
                onMouseDown={(e) => {
                  e.preventDefault();
                  pick(i);
                }}
                onMouseEnter={() => setActive(i)}
              >
                {o.label}
              </div>
            ))}
          </div>,
          document.body,
        )}
    </span>
  );
}
