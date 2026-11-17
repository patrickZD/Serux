import { useState } from "react";

import { needsLanguageChoice } from "./i18n";
import { LanguagePrompt } from "./i18n/LanguagePrompt";
import { TerminalView } from "./terminal/Terminal";
import { ThemePrompt } from "./theme/ThemePrompt";
import { needsThemeChoice, useTheme } from "./theme/useTheme";

export function App() {
  const [languageOpen, setLanguageOpen] = useState(needsLanguageChoice);
  const [themeOpen, setThemeOpen] = useState(needsThemeChoice);
  // Applies the stored theme, or dark on a fresh install, before first paint.
  useTheme();

  if (languageOpen) {
    return <LanguagePrompt onDone={() => setLanguageOpen(false)} />;
  }
  if (themeOpen) {
    return <ThemePrompt onDone={() => setThemeOpen(false)} />;
  }
  return <TerminalView />;
}
