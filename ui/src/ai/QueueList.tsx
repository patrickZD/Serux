import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { QueuedMessage } from "./api";

/**
 * The messages typed while a turn runs, above the box, oldest first (DESIGN.md 4.9.17 (d)).
 * Plain text only (RL-15): the words are the person's, but they are shown as text, never as
 * markup. Each can be taken back; its words return to the box.
 */
export function QueueList({ queued, onTakeBack }: { queued: readonly QueuedMessage[]; onTakeBack: (id: number) => void }) {
  const { t } = useTranslation();
  if (queued.length === 0) {
    return null;
  }
  return (
    <ul className="srx-ai__queue" aria-label={t("ai.queue.title")}>
      {queued.map((m) => (
        <li key={m.id} className="srx-ai__queued">
          <span className="srx-ai__queued-text">{m.text}</span>
          <button
            type="button"
            className="srx-ai__queued-back"
            aria-label={t("ai.queue.takeBack")}
            title={t("ai.queue.takeBack")}
            onClick={() => onTakeBack(m.id)}
          >
            <Icon name="close" size={12} />
          </button>
        </li>
      ))}
    </ul>
  );
}
