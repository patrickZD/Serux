import "./dialog.css";

import { useId, useRef, useState, type KeyboardEvent, type MouseEvent, type SelectHTMLAttributes } from "react";
import { createPortal } from "react-dom";

import { usePlace } from "./SuggestInput";

interface Item {
  value: string;
  label: string;
  disabled: boolean;
}

/** Reads the choices from the live `<select>`, so callers keep writing plain `<option>` children. */
function readItems(select: HTMLSelectElement): Item[] {
  return Array.from(select.options).map((o) => ({ value: o.value, label: o.text, disabled: o.disabled }));
}

/** Next enabled index from `from` in direction `step`, wrapping; `from` itself when none is enabled. */
function nextEnabled(items: readonly Item[], from: number, step: 1 | -1): number {
  for (let n = 1; n <= items.length; n += 1) {
    const at = (from + step * n + items.length * n) % items.length;
    if (items[at]?.disabled === false) {
      return at;
    }
  }
  return from;
}

/**
 * Sets the value the way a user pick would: through the element's own setter, then a bubbling
 * `change`, so the caller's `onChange` (React) runs with `e.target.value` as before.
 */
function commit(select: HTMLSelectElement, value: string): void {
  if (select.value === value) {
    return;
  }
  const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value")?.set;
  setter?.call(select, value);
  select.dispatchEvent(new Event("change", { bubbles: true }));
}

/**
 * A `<select>` whose open list is drawn by the app (UI kit scheme A), because the engine draws
 * its own in grey and it cannot be styled. The element underneath stays a real select: the
 * caller's `<option>` children, `value`, `onChange`, label association and form behaviour are
 * unchanged. Only the opening is taken over: a press or ArrowDown/Enter/Space opens the app
 * list instead of the engine one, and a pick sets the value and fires `change`. The arrow is
 * drawn by the wrapper (dialog.css). RL-19: colours there are `--srx-*` variables.
 */
export function Select({
  className,
  auto = false,
  children,
  onBlur,
  onKeyDown,
  onMouseDown,
  ...rest
}: SelectHTMLAttributes<HTMLSelectElement> & { auto?: boolean }) {
  const listId = useId();
  const select = useRef<HTMLSelectElement>(null);
  const [items, setItems] = useState<Item[] | null>(null);
  const [active, setActive] = useState(-1);
  const place = usePlace(items !== null, select);
  const open = items !== null;

  const show = () => {
    const el = select.current;
    if (el === null || el.disabled) {
      return;
    }
    const list = readItems(el);
    setItems(list);
    setActive(Math.max(0, el.selectedIndex));
  };
  const hide = () => {
    setItems(null);
    setActive(-1);
  };
  const pick = (at: number) => {
    const item = items?.[at];
    if (item !== undefined && !item.disabled && select.current !== null) {
      commit(select.current, item.value);
    }
    hide();
  };

  const press = (event: MouseEvent<HTMLSelectElement>) => {
    onMouseDown?.(event);
    if (event.button !== 0 || event.defaultPrevented) {
      return;
    }
    // Stops the engine list from opening; the focus is kept by hand.
    event.preventDefault();
    select.current?.focus();
    if (open) {
      hide();
    } else {
      show();
    }
  };
  const key = (event: KeyboardEvent<HTMLSelectElement>) => {
    onKeyDown?.(event);
    if (event.defaultPrevented) {
      return;
    }
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0 || ((event.key === "Enter" || event.key === " ") && !open)) {
      event.preventDefault();
      if (!open) {
        show();
      } else if (items !== null) {
        setActive((at) => nextEnabled(items, at, step === 1 ? 1 : -1));
      }
    } else if (event.key === "Escape" && open) {
      // Esc belongs to the list while it is open; otherwise the dialog closes.
      event.preventDefault();
      event.stopPropagation();
      hide();
    } else if ((event.key === "Enter" || event.key === "Tab") && open) {
      if (event.key === "Enter") {
        event.preventDefault();
        event.stopPropagation();
        pick(active);
      } else {
        hide();
      }
    }
  };

  return (
    <span className={auto ? "srx-select srx-select--auto" : "srx-select"}>
      <select
        ref={select}
        className={className}
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-activedescendant={open && active >= 0 ? `${listId}-${active}` : undefined}
        onMouseDown={press}
        onKeyDown={key}
        onBlur={(e) => {
          onBlur?.(e);
          hide();
        }}
        {...rest}
      >
        {children}
      </select>
      {items !== null &&
        createPortal(
          <div id={listId} role="listbox" className="srx-suggest__list" style={place} data-no-drag="">
            {items.map((o, i) => (
              <div
                key={`${o.value}-${i}`}
                id={`${listId}-${i}`}
                role="option"
                aria-selected={o.value === select.current?.value}
                aria-disabled={o.disabled || undefined}
                className={i === active ? "srx-suggest__item srx-suggest__item--on" : "srx-suggest__item"}
                // Mouse down, not click: the select keeps the focus, so its blur does not
                // close the list before the pick lands.
                onMouseDown={(e) => {
                  e.preventDefault();
                  pick(i);
                }}
                onMouseEnter={() => !o.disabled && setActive(i)}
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
