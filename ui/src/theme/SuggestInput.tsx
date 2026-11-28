import "./dialog.css";

import { useId, useRef, useState, type KeyboardEvent } from "react";

/** The suggestions that contain `text`, ignoring case; all of them for an empty field. */
function matching(suggestions: readonly string[], text: string): string[] {
  const needle = text.trim().toLowerCase();
  return needle === "" ? [...suggestions] : suggestions.filter((s) => s.toLowerCase().includes(needle));
}

/** Whether the list is open, which row is highlighted, and the keys that move them. */
function useSuggest(suggestions: readonly string[], value: string, onChange: (next: string) => void) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const shown = open ? matching(suggestions, value) : [];
  const expanded = shown.length > 0;

  const show = (next: boolean) => {
    setOpen(next);
    setActive(-1);
  };
  const pick = (choice: string) => {
    onChange(choice);
    show(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0) {
      event.preventDefault();
      const count = matching(suggestions, value).length;
      setOpen(true);
      setActive((at) => (count === 0 ? -1 : (at + step + count) % count));
      return;
    }
    // Esc and Enter belong to the list only while it is open; otherwise the
    // dialog closes or the form submits as usual.
    if (event.key === "Escape" && expanded) {
      event.preventDefault();
      event.stopPropagation();
      show(false);
    } else if (event.key === "Enter" && expanded && shown[active] !== undefined) {
      event.preventDefault();
      event.stopPropagation();
      pick(shown[active]);
    }
  };
  return { shown, expanded, active, setActive, show, pick, onKeyDown };
}

function SuggestList({
  id,
  shown,
  active,
  onHover,
  onPick,
}: {
  id: string;
  shown: readonly string[];
  active: number;
  onHover: (at: number) => void;
  onPick: (choice: string) => void;
}) {
  return (
    <div id={id} role="listbox" className="srx-suggest__list">
      {shown.map((s, i) => (
        <div
          key={s}
          id={`${id}-${i}`}
          role="option"
          aria-selected={i === active}
          className={i === active ? "srx-suggest__item srx-suggest__item--on" : "srx-suggest__item"}
          // Mouse down, not click: the field keeps the focus, so its blur does not
          // close the list before the pick lands.
          onMouseDown={(e) => {
            e.preventDefault();
            onPick(s);
          }}
          onMouseEnter={() => onHover(i)}
        >
          {s}
        </div>
      ))}
    </div>
  );
}

/**
 * A text field with a list of earlier values under it. It replaces `<datalist>`,
 * whose list the engine draws in its own colours and cannot be styled
 * (maintainer 2026-11-28). The list is drawn with `--srx-*` variables (RL-19),
 * in the look of the model list. The field stays free text.
 */
export function SuggestInput({
  id,
  value,
  onChange,
  suggestions,
  toggleLabel,
}: {
  id: string;
  value: string;
  onChange: (next: string) => void;
  suggestions: readonly string[];
  /** Name of the chevron that opens the list, already translated. */
  toggleLabel: string;
}) {
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const s = useSuggest(suggestions, value, onChange);
  return (
    <span className="srx-suggest">
      <input
        ref={inputRef}
        id={id}
        type="text"
        role="combobox"
        autoComplete="off"
        aria-autocomplete="list"
        aria-expanded={s.expanded}
        aria-controls={listId}
        aria-activedescendant={s.expanded && s.active >= 0 ? `${listId}-${s.active}` : undefined}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
          s.show(true);
        }}
        onClick={() => s.show(true)}
        onBlur={() => s.show(false)}
        onKeyDown={s.onKeyDown}
      />
      <button
        type="button"
        className="srx-suggest__toggle"
        tabIndex={-1}
        aria-label={toggleLabel}
        onMouseDown={(e) => {
          e.preventDefault();
          inputRef.current?.focus();
          s.show(!s.expanded);
        }}
      />
      {s.expanded && (
        <SuggestList id={listId} shown={s.shown} active={s.active} onHover={s.setActive} onPick={s.pick} />
      )}
    </span>
  );
}
