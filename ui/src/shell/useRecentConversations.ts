// Recent conversations for the welcome page (Plan B, DESIGN.md 3.7).
// Fetches the 5 most recent conversations once when it mounts. The list is
// shown as-is; resuming a conversation from here is not supported (no tab is
// open), so the rows are informational and "查看全部" opens the history later.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { TFunction } from "i18next";

import { conversationList, type ConversationListItem } from "../ai/api";
import { agoLabel } from "../ai/history";
import type { RecentConversation } from "./Welcome";

const MAX_WELCOME_CONVERSATIONS = 5;

/** Short model label from the full model id: "claude-3-opus" → "Opus". */
function shortModel(id: string | null): string | null {
  if (id === null || id === "") return null;
  const lower = id.toLowerCase();
  // Anthropic models
  if (lower.includes("opus")) return "Opus";
  if (lower.includes("sonnet")) return "Sonnet";
  if (lower.includes("haiku")) return "Haiku";
  if (lower.includes("fable")) return "Fable";
  // OpenAI / compatible
  if (lower.includes("gpt")) return "GPT";
  if (lower.includes("o1") || lower.includes("o3") || lower.includes("o4")) return "OpenAI";
  // DeepSeek
  if (lower.includes("deepseek")) return "DS";
  // Fallback: take the last segment and capitalize
  const parts = id.split(/[-_/]/);
  const last = parts.at(-1) ?? id;
  return last.charAt(0).toUpperCase() + last.slice(1);
}

function toRecent(
  item: ConversationListItem,
  t: TFunction,
  now: Date,
  deviceName?: (id: string) => string | null,
): RecentConversation {
  const ago = agoLabel(item.updatedAt, now);
  const timeText = ago !== null ? t(ago.key, ago.options) : "";
  const firstDevice = item.deviceIds[0];
  const device = firstDevice !== undefined
    ? (deviceName?.(firstDevice) ?? firstDevice)
    : null;
  return {
    id: item.id,
    title: item.title,
    modelLabel: shortModel(item.lastModel),
    device: device ?? null,
    timeText,
  };
}

export function useRecentConversations(
  deviceName?: (id: string) => string | null,
): readonly RecentConversation[] {
  const { t } = useTranslation();
  const [items, setItems] = useState<RecentConversation[]>([]);

  useEffect(() => {
    let cancelled = false;
    conversationList({ limit: MAX_WELCOME_CONVERSATIONS })
      .then((page) => {
        if (cancelled) return;
        const now = new Date();
        setItems(
          page.items
            .filter((i) => !i.unreadable)
            .map((i) => toRecent(i, t, now, deviceName)),
        );
      })
      .catch(() => {
        // Silently ignore — the welcome page works without conversations.
      });
    return () => { cancelled = true; };
  }, [t, deviceName]);

  return items;
}
