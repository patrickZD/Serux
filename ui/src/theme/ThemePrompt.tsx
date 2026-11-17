import { useState } from "react";
import { useTranslation } from "react-i18next";

import {
  applyTheme,
  DEFAULT_PREFERENCE,
  persistPreference,
  readStoredPreference,
  resolveTheme,
  systemPrefersDarkNow,
  THEME_PREFERENCES,
  type ThemePreference,
} from "./useTheme";

/**
 * First-run theme chooser. Picking an option previews it at once but stores
 * nothing, so the prompt comes back on the next launch if the user closes the
 * app before confirming.
 */
export function ThemePrompt({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation();
  const [selection, setSelection] = useState<ThemePreference>(
    () => readStoredPreference() ?? DEFAULT_PREFERENCE,
  );

  const choose = (next: ThemePreference) => {
    setSelection(next);
    applyTheme(resolveTheme(next, systemPrefersDarkNow()));
  };

  const confirm = () => {
    persistPreference(selection);
    onDone();
  };

  return (
    <div role="dialog" aria-modal="true" data-testid="theme-prompt">
      <h2>{t("themePrompt.title")}</h2>
      <p>{t("themePrompt.subtitle")}</p>
      <div role="radiogroup">
        {THEME_PREFERENCES.map((preference) => (
          <button
            key={preference}
            type="button"
            role="radio"
            aria-checked={selection === preference}
            onClick={() => choose(preference)}
          >
            {t(`theme.${preference}`)}
          </button>
        ))}
      </div>
      <button type="button" onClick={confirm}>
        {t("themePrompt.continue")}
      </button>
    </div>
  );
}
