// Suggested follow-up question buttons (DESIGN.md §4.9.18, T187).
// Shown after a completed turn when the model provided suggestions.
// A click sends the text as a user message through the normal path.

import { useTranslation } from "react-i18next";
import type { Conversation } from "./useConversation";

export function SuggestionBar({ conv }: { conv: Conversation }) {
  const { t } = useTranslation();
  const suggestions = conv.chat?.suggestions ?? [];
  if (suggestions.length === 0 || conv.running) return null;
  return (
    <div className="srx-ai__suggestions" aria-label={t("ai.suggestions.label")}>
      {suggestions.map((text, i) => (
        <button
          key={i}
          type="button"
          className="srx-ai__suggestion"
          onClick={() => void conv.send(text)}
        >
          {text}
        </button>
      ))}
    </div>
  );
}
