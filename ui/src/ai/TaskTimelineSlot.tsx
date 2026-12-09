import type { RefObject } from "react";

import type { Item } from "./api";
import type { RiskByCall } from "./currentTask";
import { LiveTimeline } from "./LiveTimeline";

/**
 * The task timeline under the current task row (DESIGN.md 3.6.4, AC-208), with the three jumps
 * bound to this panel: the step row in the conversation, the terminal of the tab, and the mirror
 * bar of an SSH tab. A jump the window cannot do is left out, so its button is not drawn.
 */
export function TaskTimelineSlot({
  items,
  awaiting,
  risks,
  panelRef,
  convKey,
  onJumpTerminal,
  onViewMirror,
  connectionName,
}: {
  items: readonly Item[];
  awaiting: ReadonlySet<string>;
  risks: RiskByCall;
  panelRef: RefObject<HTMLElement | null>;
  convKey: string | null;
  onJumpTerminal?: (connection: string, text: string) => boolean;
  onViewMirror?: (connection: string, callId: string) => void;
  connectionName?: (id: string) => string | null;
}) {
  // The step row of an item carries `data-item` (ToolCard, MessageList); optional call: jsdom has none.
  const jumpChat = (itemId: number) =>
    panelRef.current?.querySelector(`[data-item="${itemId}"]`)?.scrollIntoView?.({ block: "center" });
  return (
    <LiveTimeline
      items={items}
      awaiting={awaiting}
      risks={risks}
      onJumpChat={jumpChat}
      connectionName={connectionName}
      onCopy={(command) => void navigator.clipboard?.writeText(command)}
      onJumpTerminal={
        onJumpTerminal === undefined || convKey === null ? undefined : (command) => void onJumpTerminal(convKey, command)
      }
      onViewMirror={
        onViewMirror === undefined || convKey === null ? undefined : (callId) => onViewMirror(convKey, callId)
      }
    />
  );
}
