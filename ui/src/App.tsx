import { useState } from "react";

import { needsLanguageChoice } from "./i18n";
import { LanguagePrompt } from "./i18n/LanguagePrompt";
import { RecoveryNotice } from "./shell/RecoveryNotice";
import { TerminalPanel } from "./terminal/TerminalPanel";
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
  // v0.1 shows the demo connection until real device sessions arrive (T35).
  return (
    <>
      <RecoveryNotice />
      <TerminalPanel connectionId="com:demo" />
    </>
  );
}
