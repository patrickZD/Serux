import { useMemo } from "react";

import type { Item } from "./api";
import type { RiskByCall } from "./currentTask";
import { timelineOf } from "./taskTimeline";
import { TaskTimelineList } from "./TaskTimelineList";

/**
 * The timeline of the turn in flight. It reads the items itself, so the work is done only while
 * the row is open: a folded timeline costs nothing on each streamed delta.
 */
export function LiveTimeline({
  items,
  awaiting,
  risks,
  onJumpChat,
  onJumpTerminal,
  onCopy,
}: {
  items: readonly Item[];
  awaiting: ReadonlySet<string>;
  risks: RiskByCall;
  onJumpChat: (itemId: number) => void;
  onJumpTerminal?: (command: string) => void;
  onCopy?: (command: string) => void;
}) {
  const timeline = useMemo(() => timelineOf(items, { live: true, awaiting }, risks), [items, awaiting, risks]);
  return <TaskTimelineList timeline={timeline} onJumpChat={onJumpChat} onJumpTerminal={onJumpTerminal} onCopy={onCopy} />;
}
