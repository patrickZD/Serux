import { useMemo } from "react";

import type { Item } from "./api";
import type { RiskByCall } from "./currentTask";
import { timelineOf } from "./taskTimeline";
import { TaskTimelineList, type TimelineActs } from "./TaskTimelineList";

/**
 * The timeline of the turn in flight. It reads the items itself, so the work is done only while
 * the row is open: a folded timeline costs nothing on each streamed delta.
 */
export function LiveTimeline({
  items,
  awaiting,
  risks,
  ...acts
}: {
  items: readonly Item[];
  awaiting: ReadonlySet<string>;
  risks: RiskByCall;
} & TimelineActs) {
  const timeline = useMemo(() => timelineOf(items, { live: true, awaiting }, risks), [items, awaiting, risks]);
  return <TaskTimelineList timeline={timeline} {...acts} />;
}
