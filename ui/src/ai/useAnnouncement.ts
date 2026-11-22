import { useState } from "react";

import type { ChatState } from "./chatState";

const MAX = 500;

/**
 * What a screen reader hears: the text of an assistant item once it is complete.
 * Not every token, not the thinking text, and nothing for items that were
 * already there when the window attached.
 */
export function useAnnouncement(chat: ChatState | null): string {
  const [said, setSaid] = useState("");
  const [previous, setPrevious] = useState<number | null>(null);
  const growing = chat?.growing ?? null;
  if (growing !== previous) {
    setPrevious(growing);
    const done = previous === null ? undefined : chat?.items.find((x) => x.itemId === previous);
    if (done?.kind === "assistant" && done.text !== "") {
      setSaid(done.text.length > MAX ? `${done.text.slice(0, MAX)}...` : done.text);
    }
  }
  return said;
}
