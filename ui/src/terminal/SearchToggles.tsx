import { useTranslation } from "react-i18next";

/** How a query is read: the three toggles of the find bar and of the record viewer. */
export interface SearchOptionsState {
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
}

export const NO_OPTIONS: SearchOptionsState = { caseSensitive: false, wholeWord: false, regex: false };

/** The toggles, in order, with the i18n id of each and its Alt shortcut letter. */
export const TOGGLES = [
  { id: "case", field: "caseSensitive", key: "c" },
  { id: "word", field: "wholeWord", key: "w" },
  { id: "regex", field: "regex", key: "r" },
] as const;

export type ToggleField = (typeof TOGGLES)[number]["field"];

/**
 * The three small toggles (Aa, ab, .*), pressed state through `aria-pressed`
 * (DESIGN.md 3.1.10). Styled by `.srx-find__toggle` in terminal.css.
 */
export function SearchToggles({
  options,
  onToggle,
  fields,
}: {
  options: SearchOptionsState;
  onToggle: (field: ToggleField) => void;
  /** Which toggles to show; all three when left out. */
  fields?: readonly ToggleField[];
}) {
  const { t } = useTranslation();
  return (
    <span className="srx-find__toggles">
      {TOGGLES.filter(({ field }) => fields === undefined || fields.includes(field)).map(({ id, field }) => (
        <button
          key={id}
          type="button"
          className="srx-find__toggle"
          aria-label={t(`search.${id}`)}
          aria-pressed={options[field]}
          title={t(`search.${id}Tip`)}
          onClick={() => onToggle(field)}
        >
          {t(`search.${id}Short`)}
        </button>
      ))}
    </span>
  );
}
