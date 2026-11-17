import { useState } from "react";

import { needsLanguageChoice } from "./i18n";
import { LanguagePrompt } from "./i18n/LanguagePrompt";
import { TerminalView } from "./terminal/Terminal";

export function App() {
  const [promptOpen, setPromptOpen] = useState(needsLanguageChoice);

  if (promptOpen) {
    return <LanguagePrompt onDone={() => setPromptOpen(false)} />;
  }
  return <TerminalView />;
}
