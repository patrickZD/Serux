import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { findMatches, nextIndex, type Match } from "./search";

/**
 * Find in the terminal text (F-TERM-03), with an option for regular
 * expressions. `lines` is the text to search; `onReveal` is told which match is
 * current so the terminal can scroll to it and select it.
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
   */
  onSearchRecord?: (query: string) => void;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [regex, setRegex] = useState(false);
  const [current, setCurrent] = useState(0);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const result = useMemo(() => findMatches(lines, query, { regex }), [lines, query, regex]);
  const matches = result.ok ? result.matches : [];

  // The latest callback, read through a ref so a new function from the parent
  // does not re-reveal the match.
  const revealRef = useRef(onReveal);
  revealRef.current = onReveal;

  // A new query starts again from the first match. Reveal it right away.
  useEffect(() => {
    setCurrent(0);
    const first = result.ok ? result.matches[0] : undefined;
    if (first !== undefined) {
      revealRef.current(first);
    }
  }, [result]);

  const step = (direction: 1 | -1) => {
    const next = nextIndex(current, matches.length, direction);
    const match = matches[next];
    if (match !== undefined) {
      setCurrent(next);
      onReveal(match);
    }
  };

  let status = "";
  if (query !== "" && result.ok) {
    status = matches.length === 0 ? t("search.none") : `${current + 1} / ${matches.length}`;
  }

  return (
    <div role="search" className="srx-find">
      <input
        ref={inputRef}
        className="srx-find__input"
        placeholder={t("search.find")}
        aria-label={t("search.find")}
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          } else if (e.key === "Enter") {
            step(e.shiftKey ? -1 : 1);
          }
        }}
      />
      <label className="srx-find__opt">
        <input
          type="checkbox"
          aria-label={t("search.regex")}
          checked={regex}
          onChange={(e) => setRegex(e.target.checked)}
        />
        {t("search.regexShort")}
      </label>
      <span className="srx-find__status">{status}</span>
      <button type="button" className="srx-find__btn" aria-label={t("search.previous")} onClick={() => step(-1)}>
        {t("search.previousShort")}
      </button>
      <button type="button" className="srx-find__btn" aria-label={t("search.next")} onClick={() => step(1)}>
        {t("search.nextShort")}
      </button>
      <button type="button" className="srx-find__btn" aria-label={t("search.close")} onClick={onClose}>
        {t("search.closeShort")}
      </button>
      {onSearchRecord !== undefined && !regex && query.trim() !== "" && result.ok && matches.length === 0 && (
        <button type="button" className="srx-find__btn srx-find__btn--wide" onClick={() => onSearchRecord(query)}>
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
