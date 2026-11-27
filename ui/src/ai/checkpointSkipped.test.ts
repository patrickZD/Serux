import { describe, expect, it } from "vitest";

import type { Item } from "./api";
import { point } from "./fakeCheckpoint";
import { foldFrom, pairUserMessages } from "./skipped";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const ai = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });
const texts = (items: readonly Item[]) =>
  items.map((x) => (x.kind === "user" || x.kind === "assistant" ? x.text : ""));

describe("checkpoint: folding what a rollback skipped", () => {
  const items = [user(1, "a"), ai(2, "A"), user(3, "b"), ai(4, "B")];

  it("keeps the items from the point on in one group at the point", () => {
    const groups = foldFrom([], items, 2);
    expect(groups).toHaveLength(1);
    expect(groups[0]?.at).toBe(2);
    expect(groups[0]?.items.map((x) => x.itemId)).toEqual([3, 4]);
  });

  it("folds an earlier group again when the new point is before it", () => {
    const first = foldFrom([], items, 2);
    // After the first rollback the window shows: a, A, then the new c, C.
    const now = [user(1, "a"), ai(2, "A"), user(3, "c"), ai(4, "C")];
    const second = foldFrom(first, now, 2);
    expect(second).toHaveLength(1);
    expect(texts(second[0]?.items ?? [])).toEqual(["b", "B", "c", "C"]);
  });

  it("leaves a group before the new point alone", () => {
    const first = foldFrom([], items, 2);
    const now = [user(1, "a"), ai(2, "A"), user(3, "c"), ai(4, "C"), user(5, "d")];
    const second = foldFrom(first, now, 4);
    expect(second.map((g) => g.at)).toEqual([2, 4]);
  });

  it("pairs user messages with their checkpoints from the newest end", () => {
    const list = [
      point("cp-1"),
      point("cp-2", { reason: "pending_action" }),
      point("cp-3"),
      point("cp-4", { skipped: true }),
    ];
    const paired = pairUserMessages(items, list);
    expect(paired.get(3)).toBe("cp-3");
    expect(paired.get(1)).toBe("cp-1");
    expect(paired.size).toBe(2);
  });

  it("gives the newest messages a point when the oldest checkpoints are gone", () => {
    const paired = pairUserMessages(items, [point("cp-9")]);
    expect(paired.get(3)).toBe("cp-9");
    expect(paired.has(1)).toBe(false);
  });
});
