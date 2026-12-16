import "./dialog.css";

import { useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from "react";
import { createPortal } from "react-dom";

/** Gap between the field and the list, and between the list and the window edge. */
const GAP = 4;
const EDGE = 8;
const MAX_HEIGHT = 180;
/** Below this much room under the field, the list opens above it if there is more room there. */
const MIN_BELOW = 120;

type Box = { top: number; bottom: number; left: number; width: number };
export type ListPlace = { top?: number; bottom?: number; left: number; width: number; maxHeight: number };

/**
 * Where the list goes, in window coordinates (it is `position: fixed`). Under the
 * field and no taller than the room there; above it when the room under it is
 * short and the room above is larger.
 */
export function placeList(field: Box, viewportHeight: number): ListPlace {
  const below = viewportHeight - field.bottom - GAP - EDGE;
  const above = field.top - GAP - EDGE;
  const side = { left: field.left, width: field.width };
  if (below < MIN_BELOW && above > below) {
    return { bottom: viewportHeight - (field.top - GAP), ...side, maxHeight: Math.min(MAX_HEIGHT, above) };
  }
  return { top: field.bottom + GAP, ...side, maxHeight: Math.min(MAX_HEIGHT, Math.max(0, below)) };
}

/** Keeps the list next to the field while it is open: the dialog may scroll or the window resize. */
export function usePlace(open: boolean, field: RefObject<HTMLElement | null>): CSSProperties | undefined {
  const [place, setPlace] = useState<ListPlace | undefined>(undefined);
  useLayoutEffect(() => {
    const el = field.current;
    if (!open || el === null) {
      return;
    }
    const update = () => setPlace(placeList(el.getBoundingClientRect(), window.innerHeight));
    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [open, field]);
  return place;
}

/** The row that makes a new value, already translated. */
export interface CreateRow {
  /** The row's text: `typed` is the trimmed field text, empty when nothing was typed. */
  label: (typed: string) => string;
  /** Shown in the empty field after the row was taken there, asking for the value. */
  placeholder: string;
}

/** The suggestions that contain `text`, ignoring case; all of them for an empty field. */
function matching(suggestions: readonly string[], text: string): string[] {
  const needle = text.trim().toLowerCase();
  return needle === "" ? [...suggestions] : suggestions.filter((s) => s.toLowerCase().includes(needle));
}

/** Whether the "new" row belongs under the matches: not when the text is a value already. */
function offersNew(suggestions: readonly string[], text: string, create: CreateRow | undefined): boolean {
  const typed = text.trim().toLowerCase();
  return create !== undefined && !suggestions.some((s) => s.toLowerCase() === typed);
}

/** Whether the list is open, which row is highlighted, and the keys that move them. */
function useSuggest(suggestions: readonly string[], value: string, onChange: (next: string) => void, create?: CreateRow) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [asking, setAsking] = useState(false);
  const shown = matching(suggestions, value);
  const rows = shown.length + (offersNew(suggestions, value, create) ? 1 : 0);
  const expanded = open && rows > 0;

  // `onValue`: the list opens lit on the row equal to the field's value (a click or the toggle),
  // not while typing, where the list is a filter and no row is chosen yet.
  const show = (next: boolean, onValue = false) => {
    setOpen(next);
    setActive(next && onValue ? shown.findIndex((s) => s === value) : -1);
  };
  const take = (at: number) => {
    const choice = shown[at];
    if (choice !== undefined) {
      onChange(choice);
    } else if (value.trim() === "") {
      setAsking(true);
    } else {
      onChange(value.trim());
    }
    show(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step !== 0) {
      event.preventDefault();
      setOpen(true);
      setActive((at) => (rows === 0 ? -1 : (at + step + rows) % rows));
      return;
    }
    // Esc and Enter belong to the list only while it is open; otherwise the
    // dialog closes or the form submits as usual.
    if (event.key === "Escape" && expanded) {
      event.preventDefault();
      event.stopPropagation();
      show(false);
    } else if (event.key === "Enter" && expanded && active >= 0 && active < rows) {
      event.preventDefault();
      event.stopPropagation();
      take(active);
    }
  };
  const blur = () => {
    show(false);
    setAsking(false);
  };
  return { shown, rows, expanded, active, asking, setActive, show, take, blur, onKeyDown };
}

function SuggestList({
  id,
  shown,
  rows,
  active,
  value,
  newLabel,
  place,
  onHover,
  onTake,
}: {
  id: string;
  place: CSSProperties | undefined;
  shown: readonly string[];
  rows: number;
  active: number;
  /** The field's text: the row equal to it is the chosen one (bold). */
  value: string;
  /** Text of the last row, when there is one. */
  newLabel: string | null;
  onHover: (at: number) => void;
  onTake: (at: number) => void;
}) {
  const labels = rows > shown.length && newLabel !== null ? [...shown, newLabel] : shown;
  // In the body, not in the dialog: the dialog's scrolling body would cut the list
  // off. React still delivers its events through the field's tree.
  return createPortal(
    <div id={id} role="listbox" className="srx-suggest__list" style={place} data-no-drag="">
      {labels.map((label, i) => (
        <div
          key={i < shown.length ? label : "\u0000new"}
          id={`${id}-${i}`}
          role="option"
          aria-selected={i < shown.length && label === value}
          className={[
            "srx-suggest__item",
            i === active ? "srx-suggest__item--on" : "",
            i >= shown.length ? "srx-suggest__item--new" : "",
          ].join(" ").trim()}
          // Mouse down, not click: the field keeps the focus, so its blur does not
          // close the list before the choice lands.
          onMouseDown={(e) => {
            e.preventDefault();
            onTake(i);
          }}
          onMouseEnter={() => onHover(i)}
        >
          {label}
        </div>
      ))}
    </div>,
    document.body,
  );
}

/**
 * A text field with a list of earlier values under it. It replaces `<datalist>`,
 * whose list the engine draws in its own colours and cannot be styled
 * (maintainer 2026-11-28). The list is drawn with `--srx-*` variables (RL-19),
 * in the look of the model list. The field stays free text; with `create` the
 * last row says so, the way the tag picker offers a new tag.
 */
export function SuggestInput({
  id,
  value,
  onChange,
  suggestions,
  toggleLabel,
  create,
  placeholder,
}: {
  id: string;
  value: string;
  onChange: (next: string) => void;
  suggestions: readonly string[];
  /** Name of the chevron that opens the list, already translated. */
  toggleLabel: string;
  create?: CreateRow;
  /** Example shown while the field is empty; the create row's own hint wins while it is asking. */
  placeholder?: string;
}) {
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const s = useSuggest(suggestions, value, onChange, create);
  const place = usePlace(s.expanded, inputRef);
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
        placeholder={s.asking ? create?.placeholder : placeholder}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
          s.show(true);
        }}
        onClick={() => s.show(true, true)}
        onBlur={s.blur}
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
          s.show(!s.expanded, true);
        }}
      />
      {s.expanded && (
        <SuggestList
          id={listId}
          shown={s.shown}
          rows={s.rows}
          active={s.active}
          value={value}
          newLabel={create?.label(value.trim()) ?? null}
          place={place}
          onHover={s.setActive}
          onTake={s.take}
        />
      )}
    </span>
  );
}
