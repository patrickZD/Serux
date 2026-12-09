import type { AiEvent, EndpointBrief, ItemId, Item, Phase, QueuedMessage, Snapshot, TodoItem, TurnError } from "./api";

/** How the last turn ended, for the basic states of the panel. */
export type Outcome = "completed" | "stopped" | "failed";

export interface TurnUsage {
  inputTokens: number;
  outputTokens: number;
  elapsedMs: number;
}

/**
 * Window-side display data for one item: when this window saw it arrive and the
 * model of its turn. Not part of the item, so item identity (memo) is unaffected.
 * Restored items have none: nothing is made up for them.
 */
export interface ItemMeta {
  at: number;
  model: string | null;
}

/**
 * What the panel draws: chat items only. Terminal bytes never come here (CLAUDE.md).
 * Items stay in the order they first appeared; a later event for the same id
 * replaces or grows the one already there.
 */
export interface ChatState {
  conversation: string | null;
  /** The last event applied; the next must be one more. */
  seq: number;
  phase: Phase;
  items: readonly Item[];
  canRetry: boolean;
  endpoint: EndpointBrief | null;
  outcome: Outcome | null;
  error: TurnError | null;
  usage: TurnUsage | null;
  stepLimit: number | null;
  /** The item still being written by the model; the view shows a caret on it. */
  growing: ItemId | null;
  /** Arrival time and model per item id, only for items this window saw start. */
  meta: Readonly<Record<ItemId, ItemMeta>>;
  /**
   * Times a resume announced for items that have not arrived yet. An item takes its
   * entry when it shows up, so a restored conversation shows when it was written.
   */
  pendingTimes: Readonly<Record<ItemId, number>>;
  /** Models a resume recorded for items that have not arrived yet; used like `pendingTimes`. */
  pendingModels: Readonly<Record<ItemId, string>>;
  /** Model of the turn in flight; stamped onto model items that start in it. */
  turnModel: string | null;
  /** Messages typed while a turn runs, oldest first. The backend owns them (AC-222). */
  queued: readonly QueuedMessage[];
  /** The task list of the conversation; empty when the model keeps none. */
  todos: readonly TodoItem[];
  /** Suggested follow-up questions from the last completed turn (§4.9.18). */
  suggestions: readonly string[];
}

export function emptyChat(): ChatState {
  return {
    conversation: null,
    seq: 0,
    phase: "idle",
    items: [],
    canRetry: false,
    endpoint: null,
    outcome: null,
    error: null,
    usage: null,
    stepLimit: null,
    growing: null,
    meta: {},
    pendingTimes: {},
    pendingModels: {},
    turnModel: null,
    queued: [],
    todos: [],
    suggestions: [],
  };
}

export function fromSnapshot(s: Snapshot): ChatState {
  return {
    ...emptyChat(),
    conversation: s.conversation,
    seq: s.seq,
    phase: s.phase === "closed" ? "idle" : s.phase,
    items: s.items,
    canRetry: s.canRetry,
    endpoint: s.endpoint,
    growing: growingOf(s),
    queued: s.queued ?? [],
    todos: s.todos ?? [],
    suggestions: s.suggestions ?? [],
  };
}

/** A snapshot of a streaming turn: the last model item is the one still growing. */
function growingOf(s: Snapshot): ItemId | null {
  const last = s.items[s.items.length - 1];
  return s.phase === "streaming" && last !== undefined && isModelItem(last) ? last.itemId : null;
}

function isModelItem(item: Item): boolean {
  return item.kind === "assistant" || item.kind === "reasoning" || item.kind === "tool_call";
}

/** After a stop nothing the model still sends is added: the turn ended with what was shown. */
function sealed(s: ChatState): boolean {
  return s.phase === "idle" && s.outcome === "stopped";
}

/** A turn is in flight or paused: the composer is closed and "Stop" shows. */
export function isRunning(s: ChatState): boolean {
  return s.phase !== "idle";
}

function put(items: readonly Item[], item: Item): Item[] {
  const at = items.findIndex((x) => x.itemId === item.itemId);
  if (at < 0) {
    return [...items, item];
  }
  return items.map((x, i) => (i === at ? item : x));
}

function grow(items: readonly Item[], id: ItemId, delta: string): readonly Item[] {
  const at = items.findIndex((x) => x.itemId === id);
  const old = items[at];
  if (old === undefined) {
    return items;
  }
  let next: Item;
  switch (old.kind) {
    case "assistant":
      next = { ...old, text: old.text + delta };
      break;
    case "reasoning":
      next = { ...old, summary: old.summary + delta };
      break;
    case "tool_call":
      next = { ...old, input: old.input + delta };
      break;
    default:
      return items;
  }
  return items.map((x, i) => (i === at ? next : x));
}

/** The state after one event, without the sequence check. */
function reduce(s: ChatState, e: AiEvent): ChatState {
  switch (e.type) {
    case "turn_started":
      return {
        ...s,
        phase: "streaming",
        outcome: null,
        error: null,
        usage: null,
        canRetry: false,
        stepLimit: null,
        growing: null,
        turnModel: e.model,
        suggestions: [],
      };
    case "item_started":
    case "item_completed":
      return reduceItem(s, e);
    case "item_times":
      return {
        ...s,
        pendingTimes: Object.fromEntries(e.times.map((t) => [t.itemId, t.atMs])),
        pendingModels: Object.fromEntries(
          e.times.flatMap((t) => (t.model === undefined ? [] : [[t.itemId, t.model]])),
        ),
      };
    case "item_delta":
      return sealed(s) ? s : { ...s, items: grow(s.items, e.itemId, e.delta) };
    case "step_limit":
      return { ...s, phase: "paused_at_step_limit", stepLimit: e.steps };
    case "turn_completed":
      return finish(s, "completed", null, e.usage === null ? null : { ...e.usage, elapsedMs: e.elapsedMs });
    case "turn_failed":
      return { ...finish(s, "failed", e.error, null), canRetry: e.error.retryable };
    case "turn_stopped":
      return { ...finish(s, "stopped", null, null), items: interrupt(s.items, s.growing) };
    case "closed":
      // The conversation is not tied to the connection (DESIGN.md 3.6): a backend
      // that still ends it on close does not lock the window.
      return { ...s, phase: "idle", stepLimit: null };
    case "reset":
      return { ...emptyChat(), conversation: s.conversation, seq: s.seq, endpoint: s.endpoint };
    case "conversation_changed":
      return { ...s, conversation: e.id };
    case "queue_changed":
      return { ...s, queued: e.queued };
    case "todos_changed":
      return { ...s, todos: e.todos };
    case "endpoint_changed":
      return { ...s, endpoint: e.endpoint };
    case "suggestions_changed":
      return { ...s, suggestions: e.suggestions };
  }
}

function reduceItem(s: ChatState, e: Extract<AiEvent, { type: "item_started" | "item_completed" }>): ChatState {
  if (sealed(s) && isModelItem(e.item)) {
    return s;
  }
  const growing = !isModelItem(e.item) ? s.growing : e.type === "item_started" ? e.item.itemId : s.growing === e.item.itemId ? null : s.growing;
  return { ...s, items: put(s.items, e.item), growing, ...stamp(s, e.item) };
}

/**
 * Records time and model on first sight of an item; later events keep the first
 * record. A time the record announced (`item_times`) is used and used up; any other
 * item gets the moment it arrived.
 */
function stamp(
  s: ChatState,
  item: Item,
): Pick<ChatState, "meta" | "pendingTimes" | "pendingModels"> {
  if (s.meta[item.itemId] !== undefined) {
    return { meta: s.meta, pendingTimes: s.pendingTimes, pendingModels: s.pendingModels };
  }
  const recorded = s.pendingModels[item.itemId];
  // A model the record named wins over the turn in flight: a restored item has no turn here.
  const model = item.kind === "user" || item.kind === "notice" ? null : (recorded ?? s.turnModel);
  const written = s.pendingTimes[item.itemId];
  const rest = { ...s.pendingTimes };
  delete rest[item.itemId];
  const restModels = { ...s.pendingModels };
  delete restModels[item.itemId];
  return {
    meta: { ...s.meta, [item.itemId]: { at: written ?? Date.now(), model } },
    pendingTimes: written === undefined ? s.pendingTimes : rest,
    pendingModels: recorded === undefined ? s.pendingModels : restModels,
  };
}

/** The growing item of a stopped turn keeps what arrived and says it was cut. */
function interrupt(items: readonly Item[], id: ItemId | null): readonly Item[] {
  return items.map((x) => (x.itemId === id && (x.kind === "assistant" || x.kind === "reasoning") ? { ...x, interrupted: true } : x));
}

function finish(s: ChatState, outcome: Outcome, error: TurnError | null, usage: TurnUsage | null): ChatState {
  // Suggestions are set by the backend before TurnCompleted; clear them on stop/fail (§4.9.18).
  const suggestions = outcome === "completed" ? s.suggestions : [];
  return { ...s, phase: "idle", outcome, error, usage, stepLimit: null, growing: null, suggestions };
}

/**
 * Apply one event. Events of another conversation, and events the snapshot
 * already covers, change nothing. A gap in `seq` means an event was lost: the
 * caller attaches again for a new snapshot.
 */
export function applyEvent(s: ChatState, e: AiEvent): ChatState | "resync" {
  // `conversation_changed` carries the new id, so the window follows it (`New`, first send)
  // instead of dropping every later event as foreign. `Reset` before it still has the old id.
  const follows = e.type === "conversation_changed";
  if ((!follows && e.conversation !== s.conversation) || e.seq <= s.seq) {
    return s;
  }
  if (e.seq !== s.seq + 1) {
    return "resync";
  }
  return { ...reduce(s, e), seq: e.seq };
}
