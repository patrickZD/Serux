// Folded entries of a rollback (T147, DESIGN.md 4.9.2). The backend keeps the
// folded lines in `chat.jsonl` but leaves them out of the rebuilt items, so the
// window keeps what it showed: a group sits before the item that is now at
// `at`, and holds the items that were there before the fold.
import type { Item } from "./api";
import type { CheckpointView } from "./checkpointApi";

export interface SkippedGroup {
  /** The group is drawn before the item at this index; `items.length` means at the end. */
  at: number;
  /** In the order they were shown. Item numbers are not reused as keys. */
  items: readonly Item[];
}

/** How many entries a list of groups holds. */
export function skippedCount(group: SkippedGroup): number {
  return group.items.length;
}

/**
 * The groups after a rollback that folds `items` from index `from` on.
 * A group that sat at or after `from` was in the way of the new fold: its
 * entries are folded again, in the place they were shown.
 */
export function foldFrom(
  groups: readonly SkippedGroup[],
  items: readonly Item[],
  from: number,
): SkippedGroup[] {
  const kept = groups.filter((g) => g.at < from);
  const merged: Item[] = [];
  for (let i = from; i <= items.length; i += 1) {
    for (const g of groups) {
      if (g.at === i && g.at >= from) {
        merged.push(...g.items);
      }
    }
    const item = items[i];
    if (item !== undefined) {
      merged.push(item);
    }
  }
  if (merged.length === 0) {
    return kept;
  }
  return [...kept, { at: from, items: merged }];
}

/**
 * The checkpoint of each user message, by item id. Both lists are paired from
 * the newest end: the oldest checkpoints may be gone (the cap is 50), the
 * newest user message always has one.
 */
export function pairUserMessages(
  items: readonly Item[],
  checkpoints: readonly CheckpointView[],
): Map<number, string> {
  const users = items.filter((x) => x.kind === "user");
  const points = checkpoints.filter((c) => c.reason === "user_message" && !c.skipped);
  const out = new Map<number, string>();
  for (let k = 1; k <= Math.min(users.length, points.length); k += 1) {
    const user = users[users.length - k];
    const point = points[points.length - k];
    if (user !== undefined && point !== undefined) {
      out.set(user.itemId, point.id);
    }
  }
  return out;
}
