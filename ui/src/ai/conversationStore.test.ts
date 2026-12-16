import { describe, expect, it, vi } from "vitest";

import type { Item } from "./api";
import type { OpenCard } from "./approval";
import { fromSnapshot, isRunning } from "./chatState";
import { conversationMark, createConversationStore, type ConversationView } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { ReferenceCard } from "./references";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });

const card = (id: string): ReferenceCard => ({
  id,
  deviceName: "Thor",
  connection: "com:n60",
  fromLine: 1,
  count: 1,
  fromTime: "",
  toTime: "",
  bytes: 1,
  lines: ["a"],
  firstRow: "a",
});

/** A store over a fake whose keys A and B start with their own snapshot. */
async function twoKeys() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 3, items: [user(1, "from A")] }), "A");
  api.setSnapshot(blankSnapshot({ conversation: "cb", seq: 7, items: [user(1, "from B")] }), "B");
  const store = createConversationStore(api);
  store.ensure("A");
  store.ensure("B");
  await vi.waitFor(() => {
    expect(store.get("A").chat).not.toBeNull();
    expect(store.get("B").chat).not.toBeNull();
  });
  return { api, store };
}

// ADR-0062, DESIGN.md 3.6 "窗口里的行为": one stream per tab, kept while the tab exists.
describe("conversation store", () => {
  it("two_keys_keep_separate_items_and_seq", async () => {
    const { api, store } = await twoKeys();

    api.emit({ type: "item_completed", item: user(2, "more A") }, "A");

    expect(store.get("A").chat?.items).toEqual([user(1, "from A"), user(2, "more A")]);
    expect(store.get("A").chat?.seq).toBe(4);
    expect(store.get("B").chat?.items).toEqual([user(1, "from B")]);
    expect(store.get("B").chat?.seq).toBe(7);
    expect(api.attachedKeys).toEqual(["A", "B"]);
  });

  it("events_for_a_hidden_key_update_its_state", async () => {
    const { api, store } = await twoKeys();
    const heard = vi.fn();
    store.subscribe(heard);

    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "B");
    api.emit({ type: "item_completed", item: user(2, "while hidden") }, "B");
    // The batch around `take` defers notification to a microtask.
    await Promise.resolve();

    expect(heard).toHaveBeenCalled();
    const chat = store.get("B").chat;
    expect(chat !== null && isRunning(chat)).toBe(true);
    expect(store.get("B").chat?.items.at(-1)).toEqual(user(2, "while hidden"));
  });

  it("a_seq_gap_resyncs_only_that_key", async () => {
    const { api, store } = await twoKeys();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 20, items: [user(1, "fresh A")] }), "A");

    api.emitRaw({ seq: 9, conversation: "ca", type: "reset" }, "A");

    await vi.waitFor(() => expect(store.get("A").chat?.items).toEqual([user(1, "fresh A")]));
    expect(api.attachedKeys).toEqual(["A", "B", "A"]);
    expect(api.detaches).toBe(1);
    expect(store.get("B").chat?.items).toEqual([user(1, "from B")]);
  });

  // The sender line shows time and model of every item the window saw arrive. A resync (a lost
  // event) rebuilds the chat from a snapshot, which has neither; items the window never saw live
  // must still get a time and the model of the turn, not role-only text.
  it("a_resync_keeps_time_and_model_and_stamps_items_it_never_saw_live", async () => {
    const { api, store } = await twoKeys();
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "model-x" }, "A");
    api.emit({ type: "item_completed", item: user(2, "seen live") }, "A");
    const seen = store.get("A").chat?.meta[2];
    expect(seen?.at).toEqual(expect.any(Number));
    api.setSnapshot(
      blankSnapshot({
        conversation: "ca",
        seq: 20,
        phase: "streaming",
        items: [user(1, "from A"), user(2, "seen live"), user(3, "missed in the gap")],
      }),
      "A",
    );

    api.emitRaw({ seq: 9, conversation: "ca", type: "reset" }, "A");

    await vi.waitFor(() => expect(store.get("A").chat?.items).toHaveLength(3));
    const meta = store.get("A").chat?.meta;
    expect(meta?.[2]).toEqual(seen);
    expect(meta?.[3]?.at).toEqual(expect.any(Number));
  });

  // Maintainer 2026-12-08: an answer in a snapshot the window never saw arrive showed no model.
  // The snapshot names the endpoint now in use; that is the best name there is for those answers.
  it("a_first_attach_names_the_snapshots_endpoint_on_its_answers_and_not_on_the_person", async () => {
    const api = createFakeAi();
    api.setSnapshot(
      blankSnapshot({
        conversation: "cm",
        seq: 3,
        endpoint: { id: "e1", name: "Lab", model: "claude-opus-5-5" },
        items: [user(1, "hi"), { kind: "assistant", itemId: 2, text: "hello", interrupted: false }],
      }),
      "M",
    );
    const store = createConversationStore(api);
    store.ensure("M");
    await vi.waitFor(() => expect(store.get("M").chat).not.toBeNull());

    const meta = store.get("M").chat?.meta;
    expect(meta?.[1]?.model).toBeNull();
    expect(meta?.[2]?.model).toBe("claude-opus-5-5");
  });

  // Maintainer 2026-12-10: a GLM endpoint (OpenAI-compatible, model "glm-5.3") showed no model
  // next to the AI label when the stream attached mid-turn. The snapshot carries the endpoint
  // and phase "streaming", but `turn_started` is already covered by its seq, so the window never
  // saw the event that set `turnModel`. Items that arrive after the snapshot must still get the
  // endpoint's model, not null.
  it("a_mid_turn_attach_stamps_later_items_with_the_endpoints_model", async () => {
    const api = createFakeAi();
    api.setSnapshot(
      blankSnapshot({
        conversation: "cg",
        seq: 5,
        phase: "streaming",
        endpoint: { id: "glm", name: "GLM", model: "glm-5.3" },
        items: [user(1, "diagnose the port")],
      }),
      "G",
    );
    const store = createConversationStore(api);
    store.ensure("G");
    await vi.waitFor(() => expect(store.get("G").chat).not.toBeNull());

    // An assistant item arrives after the snapshot: the turn is already in flight.
    api.emit(
      { type: "item_started", item: { kind: "assistant", itemId: 2, text: "", interrupted: false } },
      "G",
    );
    api.emit(
      { type: "item_delta", itemId: 2, delta: "Let me check" },
      "G",
    );

    const meta = store.get("G").chat?.meta;
    expect(meta?.[2]?.model).toBe("glm-5.3");
  });

  // The model switched to another protocol and the person sends: the backend replays the open
  // conversation (`reset`, `conversation_changed`, its items, a notice), then the new message,
  // the answer and the call that waits for approval. All of it must show, with time and model.
  it("a_send_after_a_cross_protocol_switch_shows_the_message_and_the_answer", async () => {
    const { api, store } = await twoKeys();
    api.emit({ type: "reset" }, "A");
    api.emit({ type: "conversation_changed", id: "ca2" }, "A");
    api.emit({ type: "item_completed", item: user(1, "from A") }, "A");
    api.emit({ type: "item_completed", item: { kind: "notice", itemId: 2, notice: "switched", text: "haiku" } }, "A");
    api.emit({ type: "turn_started", turn: 1, endpoint: "e2", model: "claude-haiku-5-5" }, "A");
    api.emit({ type: "item_completed", item: user(3, "capture the arp") }, "A");
    api.emit({ type: "item_started", item: { kind: "assistant", itemId: 4, text: "", interrupted: false } }, "A");
    api.emit({ type: "item_delta", itemId: 4, delta: "I will download tcpdump" }, "A");
    api.emit({ type: "item_completed", item: { kind: "assistant", itemId: 4, text: "I will download tcpdump", interrupted: false } }, "A");

    const chat = store.get("A").chat;
    expect(chat?.items.map((x) => x.itemId)).toEqual([1, 2, 3, 4]);
    expect(chat?.meta[3]?.at).toEqual(expect.any(Number));
    expect(chat?.meta[4]?.model).toBe("claude-haiku-5-5");
  });

  // The panel reads `get(key)`, which follows the tab's current chat. A chat the person opens
  // with "+" must therefore receive its own events where `get` looks, or the list stays empty
  // while the approval cards (a separate feed) still show.
  it("a_second_chat_shows_the_items_its_stream_delivers", async () => {
    const { api, store } = await twoKeys();
    const handle = await store.openChat("A");
    expect(store.currentChat("A")).toBe(handle);

    await vi.waitFor(() => expect(store.get("A").chat).not.toBeNull());
    api.emit({ type: "item_completed", item: user(2, "in the second chat") }, "A");

    expect(store.get("A").chat?.items.map((x) => x.itemId)).toContain(2);
  });

  it("close_detaches_and_calls_ai_close", async () => {
    const { api, store } = await twoKeys();
    store.patch("A", { draft: "half typed" });
    const realClose = api.close;
    let detachedBeforeClose = -1;
    api.close = async (key) => {
      detachedBeforeClose = api.detaches;
      await realClose(key);
    };

    await store.close("A");

    expect(api.closed).toEqual(["A"]);
    // DESIGN.md 3.6: `ai_close` first, then the stream goes.
    expect(detachedBeforeClose).toBe(0);
    expect(api.detaches).toBe(1);
    expect(store.get("A").chat).toBeNull();
    expect(store.get("A").draft).toBe("");
    expect(store.get("B").chat?.items).toEqual([user(1, "from B")]);
  });

  it("dispose_detaches_without_closing", async () => {
    const { api, store } = await twoKeys();
    store.ensure(null);
    await vi.waitFor(() => expect(store.get(null).chat).not.toBeNull());

    store.dispose();

    expect(api.detaches).toBe(3);
    expect(api.closed).toEqual([]);
  });

  it("attaches a key once however often it is shown, and again after a dispose", async () => {
    const { api, store } = await twoKeys();
    store.ensure("A");
    store.ensure("A");
    expect(api.attaches).toBe(2);

    store.dispose();
    store.ensure("A");

    await vi.waitFor(() => expect(store.get("A").chat).not.toBeNull());
    expect(api.attachedKeys).toEqual(["A", "B", "A"]);
  });

  it("keeps the draft, the cards, the stop list and the error of each key apart", async () => {
    const { store } = await twoKeys();

    store.patch("A", { draft: "for A", references: [card("k1")], opError: "busy" });
    store.patch("B", { draft: "for B", stopList: [{ group: "executed", command: "ls" }] });

    expect(store.get("A")).toMatchObject({ draft: "for A", references: [card("k1")], opError: "busy", stopList: null });
    expect(store.get("B")).toMatchObject({ draft: "for B", references: [], opError: null });
    expect(store.get("B").stopList).toHaveLength(1);
  });

  it("gives the same view until it changes, also for a key it does not know", async () => {
    const { api, store } = await twoKeys();
    const before = store.get("A");
    expect(store.get("A")).toBe(before);
    expect(store.get("nobody")).toBe(store.get("other"));

    api.emit({ type: "item_completed", item: user(2, "x") }, "A");

    expect(store.get("A")).not.toBe(before);
  });

  it("empties the cards of a key whose conversation is replaced, and only of that key", async () => {
    const { api, store } = await twoKeys();
    store.patch("A", { references: [card("k1")] });
    store.patch("B", { references: [card("k2")] });

    api.emit({ type: "reset" }, "A");
    api.emit({ type: "conversation_changed", id: "ca2" }, "A");

    expect(store.get("A").references).toEqual([]);
    expect(store.get("B").references).toEqual([card("k2")]);
  });

  it("keeps the events that arrive before the snapshot of a key", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 4 }), "A");
    api.early = [{ type: "item_completed", item: user(1, "early") }];
    const store = createConversationStore(api);

    store.ensure("A");

    await vi.waitFor(() => expect(store.get("A").chat?.items).toEqual([user(1, "early")]));
  });
});

const openCard = (key: string | null, actionId: string): OpenCard => ({
  key,
  actionId,
  nonce: `n-${actionId}`,
  callId: `call-${actionId}`,
  connection: key ?? "com:x",
  channel: "serial",
  risk: "R1",
  strong: false,
  command: `cmd ${actionId}`,
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: true,
  chat: null,
});

const ids = (cards: readonly { actionId: string }[]) => cards.map((c) => c.actionId);

// ADR-0062 B7, DESIGN.md 4.9.13 "审批卡片": a card belongs to the tab that raised it.
describe("approval cards in the conversation store", () => {
  it("keeps_each_card_with_the_key_of_its_tab", async () => {
    const { api, store } = await twoKeys();

    api.emitApproval({ kind: "open", ...openCard("A", "a1") });
    api.emitApproval({ kind: "open", ...openCard("B", "b1") });

    expect(ids(store.get("A").approvals)).toEqual(["a1"]);
    expect(ids(store.get("B").approvals)).toEqual(["b1"]);
    api.emitApproval({ kind: "closed", actionId: "a1", key: "A" });
    expect(store.get("A").approvals).toEqual([]);
    expect(ids(store.get("B").approvals)).toEqual(["b1"]);
  });

  it("answers_a_card_with_its_key_and_takes_it_away", async () => {
    const { api, store } = await twoKeys();
    api.emitApproval({ kind: "open", ...openCard("A", "a1") });

    store.answerApproval("A", "a1", { kind: "reject", reason: "" });

    expect(store.get("A").approvals).toEqual([]);
    expect(api.approvalAnswers).toEqual([{ key: "A", actionId: "a1", answer: { kind: "reject", reason: "" } }]);
  });

  it("reads_the_open_cards_of_a_key_when_its_stream_attaches", async () => {
    const api = createFakeAi();
    // Raised before this window's store existed, as after a reload.
    api.emitApproval({ kind: "open", ...openCard("A", "a1") });
    api.emitApproval({ kind: "open", ...openCard("B", "b1") });
    const store = createConversationStore(api);

    store.ensure("A");

    await vi.waitFor(() => expect(ids(store.get("A").approvals)).toEqual(["a1"]));
    expect(api.openApprovalKeys).toEqual(["A"]);
    expect(store.get("B").approvals).toEqual([]);
  });

  it("does_not_bring_back_a_card_closed_or_answered_while_the_open_cards_are_read", async () => {
    const fake = createFakeAi();
    let reply: (cards: OpenCard[]) => void = () => undefined;
    const api = { ...fake, openApprovals: () => new Promise<OpenCard[]>((done) => (reply = done)) };
    const store = createConversationStore(api);
    store.ensure("A");
    await vi.waitFor(() => expect(store.get("A").chat).not.toBeNull());

    fake.emitApproval({ kind: "open", ...openCard("A", "a3") });
    fake.emitApproval({ kind: "closed", actionId: "a1", key: "A" });
    store.answerApproval("A", "a3", { kind: "reject", reason: "" });
    reply([openCard("A", "a1"), openCard("A", "a2"), openCard("A", "a3")]);

    await vi.waitFor(() => expect(ids(store.get("A").approvals)).toEqual(["a2"]));
  });

  it("drops_the_cards_of_a_closed_tab", async () => {
    const { api, store } = await twoKeys();
    api.emitApproval({ kind: "open", ...openCard("A", "a1") });

    await store.close("A");

    expect(store.get("A").approvals).toEqual([]);
  });
});

const view = (over: Partial<ConversationView>): ConversationView => ({
  chat: null,
  opError: null,
  stopList: null,
  draft: "",
  references: [],
  approvals: [],
  ratings: {},
  ...over,
});

const asking: Item = {
  kind: "tool_call",
  itemId: 2,
  callId: "w1",
  name: "web_fetch",
  input: "{}",
  state: "asking",
  summary: "",
  ask: { kind: "domain", subject: "example.org" },
};

// ADR-0062 B7, DESIGN.md 3.6 "窗口里的行为": the dot after a tab's name.
describe("the mark of a tab's conversation", () => {
  const running = fromSnapshot(blankSnapshot({ phase: "running_tools", items: [user(1, "q")] }));

  it("is_none_without_a_conversation_or_while_it_is_idle", () => {
    expect(conversationMark(view({}))).toBeNull();
    expect(conversationMark(view({ chat: fromSnapshot(blankSnapshot({ items: [user(1, "q")] })) }))).toBeNull();
  });

  it("is_running_while_a_turn_runs", () => {
    expect(conversationMark(view({ chat: running }))).toBe("running");
  });

  it("is_waiting_while_an_approval_a_question_or_a_request_waits_and_waiting_wins", () => {
    expect(conversationMark(view({ chat: running, approvals: [openCard("A", "a1")] }))).toBe("waiting");
    expect(conversationMark(view({ chat: { ...running, items: [user(1, "q"), asking] } }))).toBe("waiting");
    const request: Item = { ...asking, ask: { kind: "user_action", subject: "press reset" } };
    expect(conversationMark(view({ chat: { ...running, items: [request] } }))).toBe("waiting");
    expect(conversationMark(view({ approvals: [openCard("A", "a1")] }))).toBe("waiting");
  });

  it("does_not_wait_on_a_question_left_in_a_turn_that_ended", () => {
    const ended = fromSnapshot(blankSnapshot({ items: [user(1, "q"), asking] }));
    expect(conversationMark(view({ chat: ended }))).toBeNull();
  });
});
