import { useEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { findMatches, nextIndex, type Match } from "./search";

type Wrapped = "top" | "bottom" | null;

/** The three toggles inside the field, with their Alt shortcut letters. */
const TOGGLES = [
  { id: "case", key: "c" },
  { id: "word", key: "w" },
  { id: "regex", key: "r" },
] as const;

/**
 * Find in the terminal text (F-TERM-03, DESIGN.md 3.1.10): a small floating bar
 * with the field, three toggles inside its right end (case, whole word, regular
 * expression), the count, previous and next, and close. `lines` is the text to
 * search; `onReveal` is told which match is current so the terminal can scroll
 * to it and select it.
 */
export function SearchBar({
  lines,
  onReveal,
  onClose,
  onSearchRecord,
}: {
  lines: readonly string[];
  onReveal: (match: Match) => void;
  onClose: () => void;
  /**
   * Offered when nothing in the terminal matches: look in the session record
   * on disk for the same text (DESIGN.md 3.1.9). Left out when there is no record.
   * The record search is literal and ignores case, whatever the toggles say.
   */
  onSearchRecord?: (query: string) => void;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [options, setOptions] = useState({ case: false, word: false, regex: false });
  const [current, setCurrent] = useState(0);
  const [wrapped, setWrapped] = useState<Wrapped>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const result = useMemo(
    () =>
      findMatches(lines, query, {
        regex: options.regex,
        caseSensitive: options.case,
        wholeWord: options.word,
      }),
    [lines, query, options],
  );
  const matches = result.ok ? result.matches : [];

  // The latest callback, read through a ref so a new function from the parent
  // does not re-reveal the match.
  const revealRef = useRef(onReveal);
  revealRef.current = onReveal;

  // A new query or option starts again from the first match. Reveal it right away.
  useEffect(() => {
    setCurrent(0);
    setWrapped(null);
    const first = result.ok ? result.matches[0] : undefined;
    if (first !== undefined) {
      revealRef.current(first);
    }
  }, [result]);

  const step = (direction: 1 | -1) => {
    const next = nextIndex(current, matches.length, direction);
    const match = matches[next];
    if (match === undefined) {
      return;
    }
    // Going on past the last match, or back past the first, starts over from the
    // other end; one match wraps onto itself.
    const passed = direction === 1 ? next <= current : next >= current;
    setWrapped(passed ? (direction === 1 ? "top" : "bottom") : null);
    setCurrent(next);
    onReveal(match);
  };

  const toggle = (id: keyof typeof options) => setOptions((o) => ({ ...o, [id]: !o[id] }));

  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const key = e.key.toLowerCase();
    const toggled = e.altKey && !e.ctrlKey && !e.metaKey ? TOGGLES.find((x) => x.key === key) : undefined;
    if (toggled !== undefined) {
      e.preventDefault();
      toggle(toggled.id);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "F3" || (e.key === "Enter" && e.target === inputRef.current)) {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1);
    }
  };

  const none = query !== "" && result.ok && matches.length === 0;
  let count = "";
  if (query !== "" && result.ok) {
    count = none ? t("search.none") : `${current + 1}/${matches.length}`;
  }
  const wrapNote = wrapped === null ? null : t(wrapped === "top" ? "search.wrappedTop" : "search.wrappedBottom");

  return (
    <div role="search" className={`srx-find${none ? " srx-find--none" : ""}`} onKeyDown={onKeyDown}>
      <div className="srx-find__field">
        <input
          ref={inputRef}
          className="srx-find__input"
          placeholder={t("search.find")}
          aria-label={t("search.find")}
          aria-invalid={none || !result.ok}
          spellCheck={false}
          autoComplete="off"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <span className="srx-find__toggles">
          {TOGGLES.map(({ id }) => (
            <button
              key={id}
              type="button"
              className="srx-find__toggle"
              aria-label={t(`search.${id}`)}
              aria-pressed={options[id]}
              title={t(`search.${id}Tip`)}
              onClick={() => toggle(id)}
            >
              {t(`search.${id}Short`)}
            </button>
          ))}
        </span>
      </div>
      <span className="srx-find__status" role="status">
        {count}
        {wrapNote !== null && <span className="srx-find__wrap">{wrapNote}</span>}
      </span>
      <button
        type="button"
        className="srx-find__icon"
        aria-label={t("search.previous")}
        title={t("search.previousTip")}
        onClick={() => step(-1)}
      >
        <Icon name="chevronUp" size={14} />
      </button>
      <button
        type="button"
        className="srx-find__icon"
        aria-label={t("search.next")}
        title={t("search.nextTip")}
        onClick={() => step(1)}
      >
        <Icon name="chevronDown" size={14} />
      </button>
      <button
        type="button"
        className="srx-find__icon"
        aria-label={t("search.close")}
        title={t("search.closeTip")}
        onClick={onClose}
      >
        <Icon name="close" size={14} />
      </button>
      {onSearchRecord !== undefined && !options.regex && query.trim() !== "" && none && (
        <button
          type="button"
          className="srx-find__record"
          title={t("search.inRecordTip")}
          onClick={() => onSearchRecord(query)}
        >
          {t("search.inRecord")}
        </button>
      )}
      {!result.ok && (
        <div role="alert" className="srx-find__err">
          {t("search.invalid")}
        </div>
      )}
    </div>
  );
}
