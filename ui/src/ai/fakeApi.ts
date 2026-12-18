import type { Choice } from "./feedback";
import type { SkillView } from "./skills";
import { applyApproval, type ApprovalAnswer, type ApprovalEvent, type OpenCard } from "./approval";
import {
  AiOpError,
  PreviewFailure,
  SkillOpError,
  type AiApi,
  type AiEvent,
  type AiEventBody,
  type ConvKey,
  type EndpointBrief,
  type EndpointOption,
  type OpenChats,
  type OpErrorCode,
  type Reference,
  type SendPreview,
  type SkillDraftCheck,
  type SkillDraftReply,
  type SkillExportedReply,
  type SkillExportTarget,
  type SkillSavedReply,
  type Snapshot,
  type StopItem,
} from "./api";

/**
 * An in-memory `AiApi` for tests and the preview: records calls, lets the test push events. It
 * keeps one conversation per key (ADR-0062), each with its own snapshot, `seq`, failure and stop
 * list. Every helper that takes a key defaults to the general conversation (`null`).
 */
export interface FakeAi extends AiApi {
  /** Every conversation call, in order, without its key. */
  calls: string[];
  /** The same calls, with the key each was made for. */
  keyedCalls: Array<{ key: ConvKey; call: string }>;
  /** Attaches made so far, of any key. */
  attaches: number;
  /** The key of every attach, in order. */
  attachedKeys: ConvKey[];
  /** The chat handle of every attach, in order; `undefined` when it named none. */
  attachedChats: Array<number | undefined>;
  /** Detaches made so far (`ai_detach`). */
  detaches: number;
  /** The keys given to `close` (`ai_close`), in order. */
  closed: string[];
  /** The `device` of every send, in order; `null` when there was no tab. */
  sentDevices: (string | null)[];
  /** The key of every send, in order. */
  sentKeys: ConvKey[];
  /** Every message queued while a turn ran, in order. */
  enqueued: Array<{ key: ConvKey; text: string }>;
  /** The `refs` of every send, in order. */
  sentRefs: Reference[][];
  /** The `confirmLarge` of every send, in order. */
  sentConfirm: boolean[];
  /** The confirmed image tokens of every send, in order. */
  sentImages: string[][];
  /** The Skill of every send, in order; `null` when the message had none. */
  sentSkills: (string | null)[];
  /** What `chatsOf` answers for `key`: the chats, or `"fail"` to reject. */
  openChatsOf: (key: ConvKey, answer: OpenChats | "fail") => void;
  /** What `skills` answers. */
  setSkills: (skills: SkillView[]) => void;
  /** What `skillDraftReady` answers. */
  setDraftReady: (ready: boolean) => void;
  /** What `skillDraftGenerate` answers; `"hang"` waits until `skillDraftStop`. */
  setDraft: (answer: DraftAnswer) => void;
  /** What `skillDraftCheck` answers. */
  setDraftCheck: (answer: DraftCheckAnswer) => void;
  /** What `skillDraftSave` answers. */
  setSkillSave: (answer: SaveAnswer) => void;
  /** What `skillExport` answers. */
  setSkillExport: (answer: ExportAnswer) => void;
  /** The token `skillExportPickFolder` answers; `null` is a cancelled dialog. */
  setPickFolder: (token: string | null) => void;
  /** The key of every draft generation, in order. */
  draftGenerates: ConvKey[];
  /** The conversation ids given to `skillDraftStop`, in order. */
  draftStops: string[];
  /** Every `skillDraftCheck` call, in order. */
  draftChecks: Array<{ key: ConvKey; text: string }>;
  /** Every `skillDraftSave` call, in order. */
  draftSaves: Array<{ key: ConvKey; text: string; replace: boolean }>;
  /** Every `skillExport` call, in order. */
  skillExports: Array<{
    key: ConvKey;
    name: string;
    target: SkillExportTarget;
    folderToken: string | null;
    replace: boolean;
  }>;
  /** How many times the folder dialog was opened. */
  pickFolders: number;
  /** The `[text, refs]` of every preview call, in order. */
  previewCalls: Array<{ text: string; refs: Reference[] }>;
  /** What `preview` answers: a result, or a failure kind to reject with. */
  setPreview: (answer: SendPreview | PreviewFailure) => void;
  /** Deliver an event to the newest attach of `key`. `seq` and `conversation` follow its snapshot. */
  emit: (body: AiEventBody, key?: ConvKey) => void;
  /** Deliver a whole event as is (a lost or foreign one) to the attach of `key`. */
  emitRaw: (event: AiEvent, key?: ConvKey) => void;
  /** What the next `attach` of `key` returns. */
  setSnapshot: (snapshot: Snapshot, key?: ConvKey) => void;
  /** The next operation (any) of `key` rejects with this code, once. */
  failNext: (code: OpErrorCode, key?: ConvKey) => void;
  /** What `defaultEndpoint` answers; one for the window. */
  setEndpoint: (endpoint: EndpointBrief | null) => void;
  /** The endpoints the model picker lists. */
  setOptions: (options: EndpointOption[]) => void;
  /** What the next `stop` of `key` resolves to. */
  setStopList: (list: StopItem[], key?: ConvKey) => void;
  /**
   * Deliver an approval event to every subscriber. The fake also keeps the cards still open, per
   * key, as the backend does: `openApprovals` lists them and an answer takes one away.
   */
  emitApproval: (event: ApprovalEvent) => void;
  /** The answers given to approval cards, in order, with the key each was sent with. */
  approvalAnswers: Array<{ key: ConvKey; actionId: string; answer: ApprovalAnswer }>;
  /** The key of every `openApprovals` call, in order. */
  openApprovalKeys: ConvKey[];
  /** Events delivered to every attach before it resolves, to test the buffering. */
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
    queued: [],
    suggestions: [],
    ...over,
  };
}

/** One key's conversation in the fake. */
interface FakeConversation {
  snapshot: Snapshot;
  sink: ((e: AiEvent) => void) | null;
  seq: number;
  conversation: string;
  failure: OpErrorCode | null;
  stopList: StopItem[];
  /** The ratings the backend would hold, by item id. */
  ratings: Map<number, Choice>;
}

function freshConversation(snapshot: Snapshot): FakeConversation {
  return { snapshot, sink: null, seq: snapshot.seq, conversation: snapshot.conversation, failure: null, stopList: [], ratings: new Map() };
}

/** What a draft generation call answers: a draft, a failure, or a request that waits for Stop. */
export type DraftAnswer = SkillDraftReply | SkillOpError | "hang";
export type DraftCheckAnswer =
  | SkillDraftCheck
  | SkillOpError
  | ((text: string) => SkillDraftCheck | SkillOpError);
export type SaveAnswer =
  | SkillSavedReply
  | SkillOpError
  | ((text: string, replace: boolean) => SkillSavedReply | SkillOpError);
export type ExportAnswer =
  | SkillExportedReply
  | SkillOpError
  | ((name: string, target: SkillExportTarget, replace: boolean) => SkillExportedReply | SkillOpError);

type Records = Pick<
  FakeAi,
  | "calls"
  | "keyedCalls"
  | "attaches"
  | "attachedKeys"
  | "attachedChats"
  | "detaches"
  | "closed"
  | "sentDevices"
  | "sentKeys"
  | "enqueued"
  | "sentRefs"
  | "sentConfirm"
  | "sentImages"
  | "sentSkills"
  | "previewCalls"
  | "approvalAnswers"
  | "openApprovalKeys"
  | "early"
  | "draftGenerates"
  | "draftStops"
  | "draftChecks"
  | "draftSaves"
  | "skillExports"
  | "pickFolders"
>;

/** The conversation of a key, made blank the first time the key is used. */
type ConversationOf = (key: ConvKey) => FakeConversation;

function emptyRecords(): Records {
  return {
    calls: [],
    keyedCalls: [],
    attaches: 0,
    attachedKeys: [],
    attachedChats: [],
    detaches: 0,
    closed: [],
    sentDevices: [],
    sentKeys: [],
    enqueued: [],
    sentRefs: [],
    sentConfirm: [],
    sentImages: [],
    sentSkills: [],
    previewCalls: [],
    approvalAnswers: [],
    openApprovalKeys: [],
    early: [],
    draftGenerates: [],
    draftStops: [],
    draftChecks: [],
    draftSaves: [],
    skillExports: [],
    pickFolders: 0,
  };
}

/** Records the call; rejects once when a failure was set for its key. */
function caller(rec: Records, of: ConversationOf) {
  return async (key: ConvKey, name: string): Promise<void> => {
    rec.calls.push(name);
    rec.keyedCalls.push({ key, call: name });
    const conv = of(key);
    if (conv.failure !== null) {
      const code = conv.failure;
      conv.failure = null;
      throw new AiOpError(code);
    }
  };
}

/** The event side: attach, detach and what the test pushes. */
function streamPart(rec: Records, of: ConversationOf): Pick<FakeAi, "attach" | "emit" | "emitRaw" | "setSnapshot"> {
  const emit = (body: AiEventBody, key: ConvKey = null) => {
    const conv = of(key);
    conv.seq += 1;
    if (body.type === "conversation_changed") {
      conv.conversation = body.id;
    }
    conv.sink?.({ seq: conv.seq, conversation: conv.conversation, ...body } as AiEvent);
  };
  return {
    emit,
    emitRaw: (event, key = null) => of(key).sink?.(event),
    setSnapshot: (snapshot, key = null) => {
      of(key).snapshot = snapshot;
    },
    attach: async (key, onEvent, chat) => {
      rec.attaches += 1;
      rec.attachedKeys.push(key);
      rec.attachedChats.push(chat);
      const conv = of(key);
      conv.sink = onEvent;
      conv.seq = conv.snapshot.seq;
      conv.conversation = conv.snapshot.conversation;
      for (const body of rec.early) {
        emit(body, key);
      }
      return {
        snapshot: conv.snapshot,
        detach: () => {
          rec.detaches += 1;
          if (conv.sink === onEvent) {
            conv.sink = null;
          }
        },
      };
    },
  };
}

type ConversationOps =
  | "send"
  | "enqueue"
  | "unqueue"
  | "stop"
  | "retry"
  | "continueSteps"
  | "switchEndpoint"
  | "newChat"
  | "link"
  | "unlink"
  | "linked"
  | "answerWeb"
  | "answerPdfPassword"
  | "answerUserAction"
  | "answerQuestion"
  | "feedback"
  | "feedbackList"
  | "close"
  | "openChat"
  | "setChat"
  | "closeChat"
  | "chatsOf"
  | "openChatsOf"
  | "failNext"
  | "setStopList";

/** The operations on one key's conversation. `close` drops it: the key opened again is a new one. */
function opsPart(rec: Records, of: ConversationOf, drop: (key: string) => void): Pick<FakeAi, ConversationOps> {
  const links = new Map<string, string[]>();
  const call = caller(rec, of);
  let nextChatHandle = 0;
  const chats = new Map<ConvKey, OpenChats | "fail">();
  return {
    send: (key, device, text, refs, confirmLarge = false, confirmedImages = [], skill) => {
      rec.sentImages.push(confirmedImages);
      rec.sentSkills.push(skill ?? null);
      rec.sentKeys.push(key);
      rec.sentDevices.push(device);
      rec.sentRefs.push(refs);
      rec.sentConfirm.push(confirmLarge);
      return call(key, `send:${text}`);
    },
    // The backend numbers what it queues; the fake counts the calls of the key.
    enqueue: async (key, text) => {
      rec.enqueued.push({ key, text });
      await call(key, `enqueue:${text}`);
      return rec.enqueued.length;
    },
    unqueue: (key, id) => call(key, `unqueue:${id}`),
    stop: async (key, interrupt = false) => {
      await call(key, interrupt ? "stop:interrupt" : "stop");
      return of(key).stopList;
    },
    retry: (key) => call(key, "retry"),
    continueSteps: (key) => call(key, "continue"),
    switchEndpoint: (key, id) => call(key, `switch:${id}`),
    newChat: (key) => call(key, "new"),
    link: async (key, chat, connection) => {
      await call(key, `link:${connection}`);
      const set = links.get(`${key}|${chat}`) ?? [];
      if (set.length >= 4) {
        throw new AiOpError("too_large");
      }
      links.set(`${key}|${chat}`, [...set, connection]);
    },
    unlink: async (key, chat, connection) => {
      await call(key, `unlink:${connection}`);
      links.set(`${key}|${chat}`, (links.get(`${key}|${chat}`) ?? []).filter((c) => c !== connection));
    },
    linked: async (key, chat) => links.get(`${key}|${chat}`) ?? [],
    answerWeb: (key, callId, answer) => call(key, `answer:${callId}:${answer}`),
    answerPdfPassword: (key, callId, password) => call(key, `password:${callId}:${password === null ? "cancel" : "given"}`),
    answerUserAction: (key, callId, done, text) => call(key, `reply:${callId}:${done ? "done" : "declined"}:${text}`),
    answerQuestion: (key, callId, reply) => call(key, `question:${callId}:${reply.action}`),
    feedback: async (key, itemId, choice) => {
      await call(key, `feedback:${itemId}:${choice.state}:${choice.keyStep}:${choice.tags.join(",")}:${choice.note}`);
      of(key).ratings.set(itemId, choice);
    },
    feedbackList: async (key) => [...of(key).ratings].map(([itemId, c]) => ({ itemId, ...c })),
    close: async (key) => {
      rec.closed.push(key);
      drop(key);
    },
    openChat: async (_key) => {
      rec.calls.push("openChat");
      rec.keyedCalls.push({ key: _key, call: "openChat" });
      return ++nextChatHandle;
    },
    setChat: async (key, chat) => {
      rec.calls.push(`setChat:${chat}`);
      rec.keyedCalls.push({ key, call: `setChat:${chat}` });
    },
    closeChat: async (key, chat) => {
      rec.calls.push(`closeChat:${chat}`);
      rec.keyedCalls.push({ key, call: `closeChat:${chat}` });
    },
    chatsOf: async (key) => {
      const answer = chats.get(key);
      if (answer === "fail") {
        throw new Error("chatsOf failed");
      }
      return answer ?? null;
    },
    openChatsOf: (key, answer) => {
      chats.set(key, answer);
    },
    failNext: (code, key = null) => {
      of(key).failure = code;
    },
    setStopList: (list, key = null) => {
      of(key).stopList = list;
    },
  };
}

type WindowParts =
  | "preview"
  | "setPreview"
  | "setEndpoint"
  | "setOptions"
  | "defaultEndpoint"
  | "endpointOptions"
  | "skills"
  | "setSkills"
  | "emitApproval"
  | "onApproval"
  | "answerApproval"
  | "openApprovals"
  | SkillPart;

type SkillPart =
  | "skillDraftReady"
  | "setDraftReady"
  | "skillDraftGenerate"
  | "setDraft"
  | "skillDraftStop"
  | "skillDraftCheck"
  | "setDraftCheck"
  | "skillDraftSave"
  | "setSkillSave"
  | "skillExportPickFolder"
  | "setPickFolder"
  | "skillExport"
  | "setSkillExport";

const STUB_DRAFT = "---\nname: uart-boot\ndescription: Draft from the conversation.\n---\n# Draft\n";

/** The Skill draft, save and export commands; each answer is set by the test. */
function skillPart(rec: Records): Pick<FakeAi, SkillPart> {
  let ready = false;
  let draft: DraftAnswer = { text: STUB_DRAFT, name: "uart-boot", version: null, turns: 1 };
  let check: DraftCheckAnswer = { problems: [], name: "uart-boot", version: null, existing: "none" };
  let save: SaveAnswer = { name: "uart-boot", version: null, replaced: "none" };
  let exported: ExportAnswer = (name, target, replace) => ({
    name,
    target,
    files: 1,
    bytes: 64,
    replaced: replace,
  });
  let folder: string | null = null;
  let hanging: ((error: SkillOpError) => void) | null = null;
  return {
    skillDraftReady: async () => ready,
    setDraftReady: (next) => {
      ready = next;
    },
    skillDraftGenerate: async (key) => {
      rec.draftGenerates.push(key);
      if (draft === "hang") {
        return new Promise<SkillDraftReply>((_, reject) => {
          hanging = reject;
        });
      }
      if (draft instanceof SkillOpError) {
        throw draft;
      }
      return draft;
    },
    setDraft: (answer) => {
      draft = answer;
    },
    skillDraftStop: async (conversationId) => {
      rec.draftStops.push(conversationId);
      const reject = hanging;
      hanging = null;
      reject?.(new SkillOpError("cancelled"));
    },
    skillDraftCheck: async (key, text) => {
      rec.draftChecks.push({ key, text });
      const answer = typeof check === "function" ? check(text) : check;
      if (answer instanceof SkillOpError) {
        throw answer;
      }
      return answer;
    },
    setDraftCheck: (answer) => {
      check = answer;
    },
    skillDraftSave: async (key, text, replace) => {
      rec.draftSaves.push({ key, text, replace });
      const answer = typeof save === "function" ? save(text, replace) : save;
      if (answer instanceof SkillOpError) {
        throw answer;
      }
      return answer;
    },
    setSkillSave: (answer) => {
      save = answer;
    },
    skillExportPickFolder: async () => {
      rec.pickFolders += 1;
      return folder;
    },
    setPickFolder: (token) => {
      folder = token;
    },
    skillExport: async (key, name, target, folderToken, replace) => {
      rec.skillExports.push({ key, name, target, folderToken, replace });
      const answer = typeof exported === "function" ? exported(name, target, replace) : exported;
      if (answer instanceof SkillOpError) {
        throw answer;
      }
      return answer;
    },
    setSkillExport: (answer) => {
      exported = answer;
    },
  };
}

/** What is one for the window: the preview answer, the endpoints, the approval cards. */
function windowPart(rec: Records, of: ConversationOf): Pick<FakeAi, WindowParts> {
  const call = caller(rec, of);
  let previewAnswer: SendPreview | PreviewFailure | null = null;
  let options: EndpointOption[] = [];
  let skills: SkillView[] = [];
  let endpoint: EndpointBrief | null = { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b" };
  return {
    preview: async (_key, _device, text, refs) => {
      rec.previewCalls.push({ text, refs });
      if (previewAnswer instanceof PreviewFailure) {
        throw previewAnswer;
      }
      return previewAnswer ?? { text: `redacted:${text}`, bytes: text.length };
    },
    setPreview: (answer) => {
      previewAnswer = answer;
    },
    setEndpoint: (e) => {
      endpoint = e;
    },
    setOptions: (o) => {
      options = o;
    },
    defaultEndpoint: async () => endpoint,
    endpointOptions: async () => options,
    skills: async () => skills,
    setSkills: (list) => {
      skills = list;
    },
    ...approvalPart(rec, call),
    ...skillPart(rec),
  };
}

/** The approval cards: every tab's events go to every subscriber; a card answers to its own key. */
function approvalPart(
  rec: Records,
  call: ReturnType<typeof caller>,
): Pick<FakeAi, "emitApproval" | "onApproval" | "answerApproval" | "openApprovals"> {
  const handlers = new Set<(event: ApprovalEvent) => void>();
  let open: OpenCard[] = [];
  return {
    emitApproval: (event) => {
      open = open.filter((c) => c.actionId !== event.actionId);
      const [card] = applyApproval([], event);
      if (card !== undefined) {
        open.push({ key: event.key, chat: event.kind === "open" ? event.chat : null, ...card });
      }
      handlers.forEach((h) => h(event));
    },
    onApproval: async (handler) => {
      handlers.add(handler);
      return () => void handlers.delete(handler);
    },
    answerApproval: async (key, actionId, answer) => {
      rec.approvalAnswers.push({ key, actionId, answer });
      // Another tab's answer is refused like an unknown card, and the card keeps waiting.
      if (!open.some((c) => c.actionId === actionId && c.key === key)) {
        throw new AiOpError("unknown");
      }
      open = open.filter((c) => c.actionId !== actionId);
      await call(key, `approval:${actionId}:${answer.kind}`);
    },
    openApprovals: async (key) => {
      rec.openApprovalKeys.push(key);
      return open.filter((c) => c.key === key).sort((a, b) => a.actionId.localeCompare(b.actionId));
    },
  };
}

export function createFakeAi(initial: Snapshot = blankSnapshot()): FakeAi {
  const byKey = new Map<ConvKey, FakeConversation>();
  const of: ConversationOf = (key) => {
    const found = byKey.get(key);
    if (found !== undefined) {
      return found;
    }
    // Another key's conversation has an id of its own, as in the backend.
    const made = freshConversation(key === null ? initial : blankSnapshot({ conversation: `c1-${key}` }));
    byKey.set(key, made);
    return made;
  };
  const rec = emptyRecords();
  const drop = (key: string) => void byKey.delete(key);
  // `rec` is the object handed out, so the counters the parts raise are the ones the test reads.
  return Object.assign(rec, streamPart(rec, of), opsPart(rec, of, drop), windowPart(rec, of));
}
