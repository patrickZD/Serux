import i18next from "i18next";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { LANGUAGES, persistLanguage, type Language } from "./index";

/**
 * First-run language chooser. Selecting an option only highlights it. The
 * language is applied and stored when the user confirms, so the prompt comes
 * back on the next launch if they close the app first.
 */
export function LanguagePrompt({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation();
  const [selection, setSelection] = useState<Language>(i18next.language === "zh" ? "zh" : "en");

  const confirm = async () => {
    await i18next.changeLanguage(selection);
    persistLanguage(selection);
    onDone();
  };

  return (
    <div role="dialog" aria-modal="true" data-testid="language-prompt">
      <h2>{t("languagePrompt.title")}</h2>
      <p>{t("languagePrompt.subtitle")}</p>
      <div role="radiogroup">
        {LANGUAGES.map((lang) => (
          <button
            key={lang}
            type="button"
            role="radio"
            aria-checked={selection === lang}
            onClick={() => setSelection(lang)}
          >
            {t(lang === "zh" ? "language.chinese" : "language.english")}
          </button>
        ))}
      </div>
      <button type="button" onClick={() => void confirm()}>
        {t("languagePrompt.continue")}
      </button>
    </div>
  );
}
