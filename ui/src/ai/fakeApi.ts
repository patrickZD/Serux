import type { ApprovalAnswer, ApprovalEvent } from "./approval";
import { AiOpError, type StopItem, PreviewFailure, type SendPreview, type AiApi, type AiEvent, type AiEventBody, type EndpointBrief, type EndpointOption, type OpErrorCode, type Reference, type Snapshot } from "./api";

/** An in-memory `AiApi` for tests and the preview: records calls, lets the test push events. */
export interface FakeAi extends AiApi {
  calls: string[];
  /** Attaches made so far. */
  attaches: number;
  /** Detaches made so far (`ai_detach`). */
  detaches: number;
  /** The `device` of every send, in order; `null` when there was no tab. */
  sentDevices: (string | null)[];
  /** The `refs` of every send, in order. */
  sentRefs: Reference[][];
  /** The `confirmLarge` of every send, in order. */
  sentConfirm: boolean[];
  /** The `[text, refs]` of every preview call, in order. */
  previewCalls: Array<{ text: string; refs: Reference[] }>;
  /** What `preview` answers: a result, or a failure kind to reject with. */
  setPreview: (answer: SendPreview | PreviewFailure) => void;
  /** Deliver an event to the newest attach. `seq` and `conversation` follow the snapshot. */
  emit: (body: AiEventBody) => void;
  /** Deliver a whole event as is (a lost or foreign one). */
  emitRaw: (event: AiEvent) => void;
  /** What the next `attach` returns. */
  setSnapshot: (snapshot: Snapshot) => void;
  /** The next operation (any) rejects with this code, once. */
  failNext: (code: OpErrorCode) => void;
  setEndpoint: (endpoint: EndpointBrief | null) => void;
  /** The endpoints the model picker lists. */
  setOptions: (options: EndpointOption[]) => void;
  /** What the next `stop` resolves to. */
  setStopList: (list: StopItem[]) => void;
  /** Deliver an approval event to every subscriber. */
  emitApproval: (event: ApprovalEvent) => void;
  /** The answers given to approval cards, in order. */
  approvalAnswers: Array<{ actionId: string; answer: ApprovalAnswer }>;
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
  let previewAnswer: SendPreview | PreviewFailure | null = null;
  let options: EndpointOption[] = [];
  let stopList: StopItem[] = [];
  const approvalHandlers = new Set<(event: ApprovalEvent) => void>();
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
    attaches: 0,
    detaches: 0,
    sentDevices: [],
    sentRefs: [],
    sentConfirm: [],
    previewCalls: [],
    setPreview: (answer) => {
      previewAnswer = answer;
    },
    early: [],
    approvalAnswers: [],
    setStopList: (list) => {
      stopList = list;
    },
    emitApproval: (event) => approvalHandlers.forEach((h) => h(event)),
    emit: (body) => {
      seq += 1;
      if (body.type === "conversation_changed") {
        conversation = body.id;
      }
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
    setOptions: (o) => {
      options = o;
    },
    attach: async (onEvent) => {
      fake.attaches += 1;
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
          fake.detaches += 1;
          if (sink === mine) {
            sink = null;
          }
        },
      };
    },
    send: (device, text, refs, confirmLarge = false) => {
      fake.sentDevices.push(device);
      fake.sentRefs.push(refs);
      fake.sentConfirm.push(confirmLarge);
      return call(`send:${text}`);
    },
    preview: async (_device, text, refs) => {
      fake.previewCalls.push({ text, refs });
      if (previewAnswer instanceof PreviewFailure) {
        throw previewAnswer;
      }
      return previewAnswer ?? { text: `redacted:${text}`, bytes: text.length };
    },
    stop: async (interrupt = false) => {
      await call(interrupt ? "stop:interrupt" : "stop");
      return stopList;
    },
    retry: () => call("retry"),
    continueSteps: () => call("continue"),
    switchEndpoint: (id) => call(`switch:${id}`),
    newChat: () => call("new"),
    answerWeb: (callId, answer) => call(`answer:${callId}:${answer}`),
    answerUserAction: (callId, done, text) => call(`reply:${callId}:${done ? "done" : "declined"}:${text}`),
    onApproval: async (handler) => {
      approvalHandlers.add(handler);
      return () => void approvalHandlers.delete(handler);
    },
    answerApproval: (actionId, answer) => {
      fake.approvalAnswers.push({ actionId, answer });
      return call(`approval:${actionId}:${answer.kind}`);
    },
    defaultEndpoint: async () => endpoint,
    endpointOptions: async () => options,
  };
  return fake;
}
