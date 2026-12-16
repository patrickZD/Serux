import { afterEach, describe, expect, it } from "vitest";

import type { Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";

// A listener is a React render answering a store change, and that render may write the store
// again. Each pass React sees inside one commit counts as a nested update, and the fiftieth
// throws "Maximum update depth exceeded". These tests pin the store's answer: a plain write
// notifies at once, a burst of channel frames notifies once, and neither recurses.

afterEach(() => {
  // Let any chain left by a test settle with no listener to call.
  return new Promise((done) => setTimeout(done, 10));
});

describe("store notification", () => {
  it("notifies synchronously for a plain write", () => {
    const store = createConversationStore(createFakeAi());
    let runs = 0;
    const stop = store.subscribe(() => {
      runs += 1;
    });

    store.patch("A", { draft: "first" });

    expect(runs).toBe(1);
    expect(store.get("A").draft).toBe("first");
    stop();
  });

  it("takes a write made while the listeners run once more, after the task", async () => {
    const store = createConversationStore(createFakeAi());
    let runs = 0;
    const stop = store.subscribe(() => {
      runs += 1;
      if (runs === 1) {
        store.patch("A", { draft: "second" });
      }
    });

    store.patch("A", { draft: "first" });

    // The inner write did not re-enter the listeners: one pass, then it waits.
    expect(runs).toBe(1);
    expect(store.get("A").draft).toBe("second");

    await Promise.resolve();

    // The second pass draws the newest state, and it does not run again.
    expect(runs).toBe(2);
    stop();
  });

  it("moves a chain that keeps writing off the current task", async () => {
    const store = createConversationStore(createFakeAi());
    let runs = 0;
    const stop = store.subscribe(() => {
      runs += 1;
      store.patch("A", { draft: `d${runs}` });
    });

    store.patch("A", { draft: "start" });

    // Nothing recurses synchronously.
    expect(runs).toBe(1);

    for (let i = 0; i < 20; i += 1) {
      await Promise.resolve();
    }
    expect(runs).toBeLessThanOrEqual(6);

    stop();
    const before = runs;
    await new Promise((done) => setTimeout(done, 10));
    expect(runs).toBe(before);
  });
});

describe("a synchronous burst of channel frames", () => {
  const assistant = (itemId: number): Item => ({ kind: "assistant", itemId, text: "", interrupted: false });

  it("collapses many frames into one listener pass, so React is never re-entered mid-burst", async () => {
    // `_Channel_deliver` hands over queued frames in one synchronous loop. Every frame is a
    // `take`, which writes the view; notifying per frame would re-enter React once per frame
    // and 50 of those trip the nested-update limit.
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [] }), "A");
    const store = createConversationStore(api);
    store.ensure("A");
    await Promise.resolve();
    await Promise.resolve();

    let notifies = 0;
    const stop = store.subscribe(() => {
      notifies += 1;
    });

    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "A");
    api.emit({ type: "item_started", item: assistant(2) }, "A");
    for (let i = 0; i < 100; i += 1) {
      api.emit({ type: "item_delta", itemId: 2, delta: `w${i} ` }, "A");
    }

    // Nothing ran yet: the whole burst is still one task, and the views are already current.
    expect(notifies).toBe(0);
    expect(store.get("A").chat?.items.length).toBeGreaterThanOrEqual(1);

    await Promise.resolve();

    // One pass for the whole burst.
    expect(notifies).toBe(1);
    stop();
  });
});
