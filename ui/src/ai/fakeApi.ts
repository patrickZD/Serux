import { AiOpError, type AiApi, type AiEvent, type AiEventBody, type EndpointBrief, type OpErrorCode, type Snapshot } from "./api";

/** An in-memory `AiApi` for tests and the preview: records calls, lets the test push events. */
export interface FakeAi extends AiApi {
  calls: string[];
  /** Attaches made so far, as `device`. */
  attaches: string[];
  /** Deliver an event to the newest attach. `seq` and `conversation` follow the snapshot. */
  emit: (body: AiEventBody) => void;
  /** Deliver a whole event as is (a lost or foreign one). */
  emitRaw: (event: AiEvent) => void;
  /** What the next `attach` returns. */
  setSnapshot: (snapshot: Snapshot) => void;
  /** The next operation (any) rejects with this code, once. */
  failNext: (code: OpErrorCode) => void;
  setEndpoint: (endpoint: EndpointBrief | null) => void;
  /** Events delivered before the attach call resolves, to test the buffering. */
  early: AiEventBody[];
}

export function blankSnapshot(over: Partial<Snapshot> = {}): Snapshot {
  return {
    conversation: "c1",
    seq: 0,
    phase: "idle",
    items: [],
    canRetry: false,
    endpoint: null,
    contextUsed: 0,
    contextLimit: 0,
    ...over,
  };
}

export function createFakeAi(initial: Snapshot = blankSnapshot()): FakeAi {
  let snapshot = initial;
  let sink: ((e: AiEvent) => void) | null = null;
  let seq = initial.seq;
  let conversation = initial.conversation;
  let failure: OpErrorCode | null = null;
  let endpoint: EndpointBrief | null = { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b" };

  const call = async (name: string): Promise<void> => {
    fake.calls.push(name);
    if (failure !== null) {
      const code = failure;
      failure = null;
      throw new AiOpError(code);
    }
  };

  const fake: FakeAi = {
    calls: [],
    attaches: [],
    early: [],
    emit: (body) => {
      seq += 1;
      sink?.({ seq, conversation, ...body } as AiEvent);
    },
    emitRaw: (event) => sink?.(event),
    setSnapshot: (s) => {
      snapshot = s;
    },
    failNext: (code) => {
      failure = code;
    },
    setEndpoint: (e) => {
      endpoint = e;
    },
    attach: async (device, onEvent) => {
      fake.attaches.push(device);
      sink = onEvent;
      seq = snapshot.seq;
      conversation = snapshot.conversation;
      for (const body of fake.early) {
        fake.emit(body);
      }
      const mine = onEvent;
      return {
        snapshot,
        detach: () => {
          if (sink === mine) {
            sink = null;
          }
        },
      };
    },
    send: (_d, text) => call(`send:${text}`),
    stop: () => call("stop"),
    retry: () => call("retry"),
    continueSteps: () => call("continue"),
    switchEndpoint: (_d, id) => call(`switch:${id}`),
    newChat: () => call("new"),
    defaultEndpoint: async () => endpoint,
  };
  return fake;
}
