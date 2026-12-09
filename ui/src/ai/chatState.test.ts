import { afterEach, describe, expect, it, vi } from "vitest";

import type { AiEvent, AiEventBody, Item, Snapshot } from "./api";
import { applyEvent, emptyChat, fromSnapshot, isRunning, type ChatState } from "./chatState";

const snapshot = (over: Partial<Snapshot> = {}): Snapshot => ({
  conversation: "c1",
  seq: 3,
  phase: "idle",
  items: [],
  canRetry: false,
  endpoint: null,
  contextUsed: 0,
  contextLimit: 0,
  queued: [],
  ...over,
});

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string, interrupted = false): Item => ({
  kind: "assistant",
  itemId,
  text,
  interrupted,
});

/** Events in order from `seq`, all in conversation `c1`. */
function stream(from: number, bodies: AiEventBody[]): AiEvent[] {
  return bodies.map((body, i) => ({ seq: from + i, conversation: "c1", ...body }));
}

function run(start: ChatState, events: AiEvent[]): ChatState {
  let state = start;
  for (const e of events) {
    const next = applyEvent(state, e);
    if (next === "resync") {
      throw new Error(`unexpected resync at ${e.seq}`);
    }
    state = next;
  }
  return state;
}

describe("chat state from the event stream (DESIGN.md 4.9.9)", () => {
  it("starts from a snapshot", () => {
    const s = fromSnapshot(snapshot({ items: [user(1, "hi")], phase: "streaming", canRetry: true }));

    expect(s.items).toEqual([user(1, "hi")]);
    expect(s.phase).toBe("streaming");
    expect(s.canRetry).toBe(true);
    expect(isRunning(s)).toBe(true);
  });

  it("keeps items by id: a delta grows the text of the started item", () => {
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
        { type: "item_completed", item: user(1, "hello") },
        { type: "item_started", item: assistant(2, "") },
        { type: "item_delta", itemId: 2, delta: "Hel" },
        { type: "item_delta", itemId: 2, delta: "lo" },
      ]),
    );

    expect(s.items).toEqual([user(1, "hello"), assistant(2, "Hello")]);
    expect(isRunning(s)).toBe(true);
  });

  it("replaces an item completed a second time and keeps its place", () => {
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "item_started", item: assistant(2, "") },
        { type: "item_delta", itemId: 2, delta: "partial" },
        { type: "item_completed", item: assistant(2, "final answer") },
        { type: "item_completed", item: assistant(2, "final answer") },
      ]),
    );

    expect(s.items).toEqual([assistant(2, "final answer")]);
  });

  it("ignores a delta for an item it never saw", () => {
    const s = run(fromSnapshot(snapshot()), stream(4, [{ type: "item_delta", itemId: 9, delta: "x" }]));

    expect(s.items).toEqual([]);
  });

  it("ignores events the snapshot already covers", () => {
    const start = fromSnapshot(snapshot({ seq: 5, items: [user(1, "hi")] }));
    const old = stream(4, [{ type: "item_completed", item: user(1, "OLD") }]);

    expect(run(start, old).items).toEqual([user(1, "hi")]);
  });

  it("asks for a new snapshot when an event is missing", () => {
    const start = fromSnapshot(snapshot({ seq: 3 }));

    expect(applyEvent(start, { seq: 6, conversation: "c1", type: "reset" })).toBe("resync");
  });

  it("ignores events of another conversation", () => {
    const start = fromSnapshot(snapshot());
    const next = applyEvent(start, { seq: 4, conversation: "other", type: "reset" });

    expect(next).toBe(start);
  });

  it("ends a turn with usage and time", () => {
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
        {
          type: "turn_completed",
          turn: 1,
          stopReason: "end_turn",
          usage: { inputTokens: 10, outputTokens: 4 },
          elapsedMs: 1500,
        },
      ]),
    );

    expect(s.phase).toBe("idle");
    expect(s.outcome).toBe("completed");
    expect(s.usage).toEqual({ inputTokens: 10, outputTokens: 4, elapsedMs: 1500 });
  });

  it("keeps the failure and offers retry only when the error can be retried", () => {
    const error = { kind: "network", retryable: true, message: "x", category: null } as const;
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
        { type: "turn_failed", turn: 1, error },
      ]),
    );

    expect(s.phase).toBe("idle");
    expect(s.outcome).toBe("failed");
    expect(s.error).toEqual(error);
  });

  it("clears the last failure when the next turn starts", () => {
    const error = { kind: "server", retryable: true, message: "x", category: null } as const;
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "turn_failed", turn: 1, error },
        { type: "turn_started", turn: 2, endpoint: "e", model: "m" },
      ]),
    );

    expect(s.error).toBeNull();
    expect(s.outcome).toBeNull();
  });

  it("records a stop", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [{ type: "turn_stopped", turn: 1 }]),
    );

    expect(s.phase).toBe("idle");
    expect(s.outcome).toBe("stopped");
  });

  it("goes from turn_started straight to streaming, with no consent state (ADR-0048)", () => {
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [
        { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
        { type: "item_started", item: assistant(2, "") },
      ]),
    );

    expect(s.phase).toBe("streaming");
    expect(Object.keys(s)).not.toContain("consent");
  });

  it("pauses at the step limit", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [{ type: "step_limit", turn: 1, steps: 8 }]),
    );

    expect(s.phase).toBe("paused_at_step_limit");
    expect(isRunning(s)).toBe(true);
  });

  it("does not lock the chat when the backend says Closed: the chat is not tied to a connection", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming", items: [user(1, "hi"), assistant(2, "part")] })),
      stream(4, [{ type: "closed" }]),
    );

    expect(s.phase).toBe("idle");
    expect(s.items).toHaveLength(2);
    expect(isRunning(s)).toBe(false);
  });

  it("reads a snapshot taken after the backend ended the chat as idle", () => {
    expect(fromSnapshot(snapshot({ phase: "closed" })).phase).toBe("idle");
  });

  it("empties the list on reset", () => {
    const s = run(
      fromSnapshot(snapshot({ items: [user(1, "hi")], canRetry: true })),
      stream(4, [{ type: "reset" }]),
    );

    expect(s.items).toEqual([]);
    expect(s.canRetry).toBe(false);
    expect(s.outcome).toBeNull();
  });

  it("follows New: Reset under the old id, then conversation_changed under the new one (T69 to T74)", () => {
    const start = fromSnapshot(snapshot({ seq: 3, items: [user(1, "old")] }));
    const events: AiEvent[] = [
      { seq: 4, conversation: "c1", type: "reset" },
      { seq: 5, conversation: "c2", type: "conversation_changed", id: "c2" },
      { seq: 6, conversation: "c2", type: "item_completed", item: user(1, "new") },
    ];

    const s = run(start, events);

    expect(s.conversation).toBe("c2");
    expect(s.seq).toBe(6);
    expect(s.items).toEqual([user(1, "new")]);
  });

  // Maintainer 2026-11-29: picking another model left the picker on the old one.
  it("takes the endpoint a switch names, so the model picker shows it", () => {
    const start = fromSnapshot(snapshot({ seq: 3 }));
    const to = { id: "gpt", name: "GPT", model: "gpt-6" };
    const ev: AiEvent = { seq: 4, conversation: "c1", type: "endpoint_changed", endpoint: to };
    expect(run(start, [ev]).endpoint).toEqual(to);
  });

  it("takes the id of the first send's conversation_changed too, and keeps the items", () => {
    const start = fromSnapshot(snapshot({ seq: 3, items: [user(1, "hi")] }));

    const s = run(start, [{ seq: 4, conversation: "c9", type: "conversation_changed", id: "c9" }]);

    expect(s.conversation).toBe("c9");
    expect(s.items).toEqual([user(1, "hi")]);
  });

  it("still asks for a snapshot when conversation_changed skips a number", () => {
    const start = fromSnapshot(snapshot({ seq: 3 }));

    expect(applyEvent(start, { seq: 6, conversation: "c2", type: "conversation_changed", id: "c2" })).toBe("resync");
  });

  it("has an empty start state for a device with no attach yet", () => {
    expect(emptyChat().items).toEqual([]);
    expect(emptyChat().phase).toBe("idle");
  });
});

describe("which item is still growing (T58)", () => {
  const started = { type: "turn_started", turn: 1, endpoint: "e", model: "m" } as const;
  const begin = (): ChatState => run(fromSnapshot(snapshot()), stream(4, [started]));

  it("marks the started item as growing until it is completed", () => {
    const s = run(begin(), stream(5, [{ type: "item_started", item: assistant(2, "") }]));
    expect(s.growing).toBe(2);
    const done = run(s, stream(6, [{ type: "item_completed", item: assistant(2, "ok") }]));
    expect(done.growing).toBeNull();
  });

  it("leaves a user message out of it", () => {
    const s = run(begin(), stream(5, [{ type: "item_completed", item: user(1, "q") }]));
    expect(s.growing).toBeNull();
  });

  it("ends growing when the turn ends, and marks a stopped item as interrupted", () => {
    const s = run(
      begin(),
      stream(5, [
        { type: "item_started", item: assistant(2, "") },
        { type: "item_delta", itemId: 2, delta: "half" },
        { type: "turn_stopped", turn: 1 },
      ]),
    );
    expect(s.growing).toBeNull();
    expect(s.items).toEqual([assistant(2, "half", true)]);
  });

  it("takes nothing new once the turn is stopped, and the seq still moves", () => {
    const s = run(
      begin(),
      stream(5, [
        { type: "item_started", item: assistant(2, "") },
        { type: "item_delta", itemId: 2, delta: "half" },
        { type: "turn_stopped", turn: 1 },
        { type: "item_delta", itemId: 2, delta: " late" },
        { type: "item_started", item: assistant(3, "") },
        { type: "item_completed", item: assistant(2, "half late") },
      ]),
    );
    expect(s.items).toEqual([assistant(2, "half", true)]);
    expect(s.seq).toBe(10);
  });

  it("reads the last item of a streaming snapshot as growing", () => {
    const s = fromSnapshot(snapshot({ phase: "streaming", items: [user(1, "q"), assistant(2, "par")] }));
    expect(s.growing).toBe(2);
    expect(fromSnapshot(snapshot({ items: [assistant(2, "done")] })).growing).toBeNull();
  });
});

describe("window-side item metadata (time and model)", () => {
  afterEach(() => vi.useRealTimers());

  it("shows a restored item at the time it was written, not at the moment it arrived", () => {
    vi.useFakeTimers();
    vi.setSystemTime(9_999_000);
    const written = 1_795_341_605_250;
    let s = run(emptyChat(), [{ seq: 1, conversation: "c1", type: "conversation_changed", id: "c1" }]);

    s = run(
      s,
      stream(2, [
        { type: "item_times", times: [{ itemId: 1, atMs: written }, { itemId: 2, atMs: written + 4000 }] },
        { type: "item_completed", item: user(1, "hi") },
        { type: "item_completed", item: assistant(2, "yo") },
      ]),
    );

    expect(s.meta[1]?.at).toBe(written);
    expect(s.meta[2]?.at).toBe(written + 4000);
  });

  it("falls back to the arrival time for an item the record gave no time", () => {
    vi.useFakeTimers();
    vi.setSystemTime(777);
    let s = run(emptyChat(), [{ seq: 1, conversation: "c1", type: "conversation_changed", id: "c1" }]);

    s = run(
      s,
      stream(2, [
        { type: "item_times", times: [{ itemId: 1, atMs: 5000 }] },
        { type: "item_completed", item: user(1, "hi") },
        { type: "item_completed", item: assistant(2, "yo") },
      ]),
    );

    expect(s.meta[1]?.at).toBe(5000);
    expect(s.meta[2]?.at).toBe(777);
  });

  it("stamps a restored reply with the model its record named, with no turn_started seen", () => {
    let s = run(emptyChat(), [{ seq: 1, conversation: "c1", type: "conversation_changed", id: "c1" }]);
    s = run(
      s,
      stream(2, [
        {
          type: "item_times",
          times: [
            { itemId: 1, atMs: 5000 },
            { itemId: 2, atMs: 6000, model: "model-x" },
          ],
        },
        { type: "item_completed", item: user(1, "hi") },
        { type: "item_completed", item: assistant(2, "yo") },
      ]),
    );

    expect(s.meta[1]?.model).toBeNull();
    expect(s.meta[2]?.model).toBe("model-x");
  });

  it("uses a time only once: a later item with the same number is a new item", () => {
    vi.useFakeTimers();
    vi.setSystemTime(300);
    let s = run(emptyChat(), [{ seq: 1, conversation: "c1", type: "conversation_changed", id: "c1" }]);
    s = run(
      s,
      stream(2, [
        { type: "item_times", times: [{ itemId: 1, atMs: 5000 }] },
        { type: "item_completed", item: user(1, "hi") },
      ]),
    );

    s = run(s, [{ seq: 4, conversation: "c1", type: "reset" }]);
    s = run(s, [{ seq: 5, conversation: "c1", type: "item_started", item: user(1, "new chat") }]);

    expect(s.meta[1]?.at).toBe(300);
  });

  it("records the arrival time of an item and the model of the turn it belongs to", () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    let s = run(emptyChat(), [{ seq: 1, conversation: "c1", type: "conversation_changed", id: "c1" }]);
    s = run(s, stream(2, [{ type: "turn_started", turn: 1, endpoint: "e", model: "model-a" }]));
    vi.setSystemTime(2000);
    s = run(s, stream(3, [{ type: "item_started", item: assistant(5, "") }]));
    expect(s.meta[5]).toEqual({ at: 2000, model: "model-a" });
  });

  it("gives a user item a time and no model", () => {
    vi.useFakeTimers();
    vi.setSystemTime(500);
    const s = run(fromSnapshot(snapshot()), stream(4, [{ type: "item_started", item: user(1, "hi") }]));
    expect(s.meta[1]).toEqual({ at: 500, model: null });
  });

  it("keeps the first time when the same item is completed later, and does not touch other items", () => {
    vi.useFakeTimers();
    vi.setSystemTime(100);
    let s = run(fromSnapshot(snapshot()), stream(4, [
      { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
      { type: "item_started", item: assistant(2, "a") },
    ]));
    const first = s.meta[2];
    vi.setSystemTime(900);
    s = run(s, stream(6, [{ type: "item_completed", item: assistant(2, "ab") }]));
    expect(s.meta[2]).toBe(first);
  });

  it("leaves restored snapshot items without metadata", () => {
    const s = fromSnapshot(snapshot({ items: [user(1, "hi"), assistant(2, "yo")] }));
    expect(s.meta[1]).toBeUndefined();
    expect(s.meta[2]).toBeUndefined();
  });

  it("keeps item and meta references stable for deltas of other items", () => {
    vi.useFakeTimers();
    vi.setSystemTime(100);
    let s = run(fromSnapshot(snapshot()), stream(4, [
      { type: "turn_started", turn: 1, endpoint: "e", model: "m" },
      { type: "item_started", item: user(1, "q") },
      { type: "item_started", item: assistant(2, "") },
    ]));
    const userItem = s.items[0];
    const meta = s.meta;
    s = run(s, stream(7, [{ type: "item_delta", itemId: 2, delta: "x" }]));
    expect(s.items[0]).toBe(userItem);
    expect(s.meta).toBe(meta);
  });

  it("clears the metadata on reset", () => {
    let s = run(fromSnapshot(snapshot()), stream(4, [{ type: "item_started", item: user(1, "q") }]));
    s = run(s, stream(5, [{ type: "reset" }]));
    expect(s.meta).toEqual({});
  });
});

describe("the queue of messages typed while a turn runs (DESIGN.md 4.9.17 (d))", () => {
  const q = (id: number, text: string) => ({ id, text, refs: [] });

  it("takes the queue from a snapshot", () => {
    const s = fromSnapshot(snapshot({ phase: "streaming", queued: [q(1, "later")] }));
    expect(s.queued).toEqual([q(1, "later")]);
  });

  it("shows what the queue holds after each change", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [
        { type: "queue_changed", queued: [q(1, "a")], returned: [] },
        { type: "queue_changed", queued: [q(1, "a"), q(2, "b")], returned: [] },
        { type: "queue_changed", queued: [q(2, "b")], returned: [q(1, "a")] },
      ]),
    );
    expect(s.queued).toEqual([q(2, "b")]);
  });

  it("is empty after a stop hands the messages back", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming", queued: [q(1, "a")] })),
      stream(4, [
        { type: "queue_changed", queued: [], returned: [q(1, "a")] },
        { type: "turn_stopped", turn: 1 },
      ]),
    );
    expect(s.queued).toEqual([]);
    expect(s.outcome).toBe("stopped");
  });

  it("clears with a reset", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming", queued: [q(1, "a")] })),
      stream(4, [{ type: "reset" }]),
    );
    expect(s.queued).toEqual([]);
  });
});

describe("suggested follow-ups (§4.9.18)", () => {
  it("fromSnapshot picks up suggestions", () => {
    const s = fromSnapshot(snapshot({ suggestions: ["A", "B"] }));
    expect(s.suggestions).toEqual(["A", "B"]);
  });

  it("defaults to empty when snapshot has no suggestions", () => {
    const s = fromSnapshot(snapshot());
    expect(s.suggestions).toEqual([]);
  });

  it("suggestions_changed sets the list", () => {
    const s = run(
      fromSnapshot(snapshot()),
      stream(4, [{ type: "suggestions_changed", suggestions: ["X", "Y"] }]),
    );
    expect(s.suggestions).toEqual(["X", "Y"]);
  });

  it("turn_started clears suggestions", () => {
    let s = fromSnapshot(snapshot());
    s = run(s, stream(4, [{ type: "suggestions_changed", suggestions: ["X"] }]));
    expect(s.suggestions).toEqual(["X"]);
    s = run(s, stream(5, [{ type: "turn_started", turn: 2, endpoint: "e", model: "m" }]));
    expect(s.suggestions).toEqual([]);
  });

  it("turn_stopped clears suggestions", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [
        { type: "suggestions_changed", suggestions: ["Q"] },
        { type: "turn_stopped", turn: 1 },
      ]),
    );
    expect(s.suggestions).toEqual([]);
  });

  it("turn_failed clears suggestions", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [
        { type: "suggestions_changed", suggestions: ["Q"] },
        { type: "turn_failed", turn: 1, error: { retryable: false, kind: "network", message: "fail", category: null } },
      ]),
    );
    expect(s.suggestions).toEqual([]);
  });

  it("turn_completed keeps suggestions set by backend", () => {
    const s = run(
      fromSnapshot(snapshot({ phase: "streaming" })),
      stream(4, [
        { type: "suggestions_changed", suggestions: ["Follow up"] },
        { type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 100 },
      ]),
    );
    expect(s.suggestions).toEqual(["Follow up"]);
  });
});
