// Suggested follow-up questions (DESIGN.md §4.9.18, T187).
// Shown after a completed turn when the model provided suggestions. Style B (maintainer
// 2026-12-05): a vertical list of full-width rows, a hairline between them, an arrow at the
// right end. A click sends the text as a user message through the normal path.

import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { Conversation } from "./useConversation";

export function SuggestionBar({ conv }: { conv: Conversation }) {
  const { t } = useTranslation();
  const suggestions = conv.chat?.suggestions ?? [];
  if (suggestions.length === 0 || conv.running) return null;
  return (
    <ul className="srx-ai__suggestions" aria-label={t("ai.suggestions.label")}>
      {suggestions.map((text, i) => (
        <li key={i}>
          <button type="button" className="srx-ai__suggestion" onClick={() => void conv.send(text)}>
            <span className="srx-ai__suggestion-text">{text}</span>
            <Icon name="arrowRight" size={14} />
          </button>
        </li>
      ))}
    </ul>
  );
}
