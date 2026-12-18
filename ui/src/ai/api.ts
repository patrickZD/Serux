// AI conversation commands (T56, DESIGN.md 4.9.9). Types mirror
// `crates/serux-agent/src/events.rs` and `src-tauri/src/ai_commands.rs`.
//
// The window submits operations and reads events; it never runs the loop. No type
// here carries a credential (RL-03), and `message` fields are not shown: the
// window translates by `kind` or code (RL-19).
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { endpointList } from "../settings/endpointsApi";
import type { ApprovalAnswer, ApprovalEvent, OpenCard } from "./approval";
import type { Choice, Rating } from "./feedback";
import type { CardQuestion, QuestionReply } from "./question";
import type { SkillView } from "./skills";

export type ItemId = number;

/** A line range of a connection's record. The backend reads the text itself. */
export interface RecordReference {
  /** The device the card belongs to; the backend falls back to the sending device when absent. */
  device?: string;
  connection: string;
  fromLine: number;
  count: number;
}

/**
 * An attached file (DESIGN.md 4.17.5): only the token Rust gave it. The backend reads the first
 * lines itself; the window never sends file text or a path.
 */
export interface FileReference {
  kind: "file";
  id: string;
}

/** An attached image (ADR-0063): only the token Rust gave it; the pixels stay in the app. */
export interface ImageReference {
  kind: "image";
  id: string;
}

/** An attached PDF (ADR-0070): only the token Rust gave it; the model reads it with `read_pdf`. */
export interface PdfReference {
  kind: "pdf";
  id: string;
}

/** `OpenChats` in the backend: the handles of a tab's chats, in order, and the shown one. */
export interface OpenChats {
  handles: number[];
  current: number;
}

/** One card of `Send.refs` (`Card` in the backend). */
export type Reference = RecordReference | FileReference | ImageReference | PdfReference;

/** One line of the list of a turn's actions after Stop (DESIGN.md 4.7.5). */
export interface StopItem {
  group: "executed" | "not_executed" | "unknown";
  command: string;
}

export type ToolState = "generating" | "running" | "asking" | "done" | "failed";

/**
 * The question on a call that waits for the person: a web call's (DESIGN.md
 * 4.9.14), or a `request_user_action` card (4.9.2).
 */
export interface WebAsk {
  kind: "first_use" | "domain" | "user_action" | "questions" | "pdf_images" | "pdf_password";
  /** The service name or the domain, with no query and no address; for `user_action`, what to do; for `pdf_images`, the page range. */
  subject: string;
  /** For `user_action`: what the person should see afterwards. */
  detail?: string;
  /** The questions of an `ask_user` card (`kind` `questions`), shown as text (RL-15). */
  questions?: CardQuestion[];
  /** The pages of a `pdf_images` card; the window reads each one's pixels with its `id` (RL-15). */
  images?: { page: number; id: string }[];
}

/** `allow` and `deny` answer the first-use question; the other three the domain one. */
export type WebAnswer = "allow" | "allow_once" | "allow_domain" | "deny";
export type NoticeKind =
  | "stopped"
  | "compacted"
  | "switched"
  | "step_limit"
  | "context_near"
  | "resumed"
  | "resume_truncated"
  | "resume_partial"
  /** The model stream broke and is being retried; `text` is the attempt number. */
  | "stream_retry"
  /** A Skill was loaded for the person's message; `text` is name, version and source, tab-joined. */
  | "skill_loaded"
  /** The person ran a suggested command with its run button (AC-44); `text` is command, exit code (empty when none was seen) and milliseconds, tab-joined. */
  | "user_run"
  /** The answer was cut off by the output limit of one answer (DESIGN.md 4.9.1). */
  | "output_limit";

/** What the window shows and `chat.jsonl` records. Each has a stable `itemId`. */
export type Item =
  | { kind: "user"; itemId: ItemId; text: string; refs: Reference[] }
  | { kind: "assistant"; itemId: ItemId; text: string; interrupted: boolean }
  | { kind: "reasoning"; itemId: ItemId; summary: string; interrupted: boolean }
  | {
      kind: "tool_call";
      itemId: ItemId;
      callId: string;
      name: string;
      input: string;
      state: ToolState;
      summary: string;
      /** What went back to the model, redacted. Absent while the call runs. */
      result?: string;
      /** Present while `state` is `asking`. */
      ask?: WebAsk;
    }
  | { kind: "notice"; itemId: ItemId; notice: NoticeKind; text: string };

export type ErrorKind =
  | "network"
  | "timeout"
  | "unauthorized"
  | "rate_limited"
  | "server"
  | "refused"
  | "context_overflow"
  | "invalid_request"
  | "redaction"
  | "egress_denied"
  | "internal";

export interface TurnError {
  kind: ErrorKind;
  retryable: boolean;
  /** A fixed English sentence for the log. Not shown. */
  message: string;
  category: string | null;
}

export interface UsageView {
  inputTokens: number;
  outputTokens: number;
}

export type Phase =
  | "idle"
  | "preparing"
  | "streaming"
  | "running_tools"
  | "paused_at_step_limit"
  | "closed";

export type AiEventBody =
  | { type: "turn_started"; turn: number; endpoint: string; model: string }
  | { type: "item_started"; item: Item }
  | { type: "item_delta"; itemId: ItemId; delta: string }
  | { type: "item_completed"; item: Item }
  /** A resume sends this once before the restored items: when each was written. */
  | { type: "item_times"; times: { itemId: ItemId; atMs: number; model?: string }[] }
  | { type: "step_limit"; turn: number; steps: number }
  | {
      type: "turn_completed";
      turn: number;
      stopReason: string;
      usage: UsageView | null;
      elapsedMs: number;
    }
  | { type: "turn_failed"; turn: number; error: TurnError }
  | { type: "turn_stopped"; turn: number }
  | { type: "closed" }
  | { type: "reset" }
  | { type: "conversation_changed"; id: string }
  /** What waits in the queue now, and what left it unsent (retracted, or cut off by a stop). */
  | { type: "queue_changed"; queued: QueuedMessage[]; returned: QueuedMessage[] }
  | { type: "todos_changed"; todos: TodoItem[] }
  | { type: "endpoint_changed"; endpoint: EndpointBrief }
  | { type: "suggestions_changed"; suggestions: string[] };

/** A message typed while a turn runs, waiting in the backend's memory (DESIGN.md 4.9.17 (d)). */
export interface QueuedMessage {
  id: number;
  text: string;
  refs: Reference[];
}

/** One event of the stream. `seq` rises by one with every event of a conversation. */
export type AiEvent = { seq: number; conversation: string } & AiEventBody;

export interface EndpointBrief {
  id: string;
  name: string;
  model: string;
}

/** One configured endpoint, as the model picker lists it (DESIGN.md 3.6). */
export interface EndpointOption extends EndpointBrief {
  /** The protocol decides whether a switch keeps the history (same) or opens a new conversation. */
  protocol: "anthropic" | "openai";
  /** The endpoint does not call tools: it can only analyse what it is given. */
  analysisOnly: boolean;
}

/** Everything the window needs to draw the conversation again after a reload. */
/** One task of the list the model keeps with `update_todos` (DESIGN.md 4.9.17 (e)). Plain text (RL-15). */
export interface TodoItem {
  id: string;
  content: string;
  status: "pending" | "in_progress" | "completed";
}

export interface Snapshot {
  conversation: string;
  seq: number;
  phase: Phase;
  items: Item[];
  canRetry: boolean;
  endpoint: EndpointBrief | null;
  contextUsed: number;
  contextLimit: number;
  queued: QueuedMessage[];
  todos?: TodoItem[];
  suggestions?: string[];
}

/** What an operation returns instead of an event (`OpError` in the backend). */
export type OpErrorCode =
  | "busy"
  | "no_session"
  | "no_endpoint"
  | "endpoint_unusable"
  | "closed"
  | "too_large"
  | "quote_too_large"
  | "quote_empty"
  | "file_too_many"
  | "image_too_many"
  | "image_not_confirmed"
  | "image_unsupported"
  | "no_such_skill"
  | "not_retryable"
  | "not_paused"
  | "wrong_answer"
  | "question_audit"
  | "not_running"
  | "no_such_queued"
  | "unknown";

const OP_CODES: readonly OpErrorCode[] = [
  "busy",
  "no_session",
  "no_endpoint",
  "endpoint_unusable",
  "closed",
  "too_large",
  "quote_too_large",
  "quote_empty",
  "file_too_many",
  "image_too_many",
  "image_not_confirmed",
  "image_unsupported",
  "no_such_skill",
  "not_retryable",
  "not_paused",
  "wrong_answer",
  "question_audit",
  "not_running",
  "no_such_queued",
];

export class AiOpError extends Error {
  readonly code: OpErrorCode;

  constructor(code: OpErrorCode) {
    super(code);
    this.name = "AiOpError";
    this.code = code;
  }
}

/** The backend rejects with the bare code string; anything else is `unknown`. */
export function asOpError(reason: unknown): AiOpError {
  if (reason instanceof AiOpError) {
    return reason;
  }
  const code = OP_CODES.find((c) => c === reason);
  return new AiOpError(code ?? "unknown");
}

/** The redacted user message of a send and its size in bytes (`PreviewText` in the backend). */
export interface SendPreview {
  text: string;
  bytes: number;
}

/** Why there is nothing to preview: redaction failed (so a send would be refused), or a card could not be read. */
export class PreviewFailure extends Error {
  readonly kind: "redaction" | "unavailable";

  constructor(kind: "redaction" | "unavailable") {
    super(kind);
    this.name = "PreviewFailure";
    this.kind = kind;
  }
}

/** The backend rejects with `{ kind }`; anything it does not know is `unavailable`, never text. */
export function asPreviewFailure(reason: unknown): PreviewFailure {
  if (reason instanceof PreviewFailure) {
    return reason;
  }
  const kind = typeof reason === "object" && reason !== null ? (reason as { kind?: unknown }).kind : undefined;
  return new PreviewFailure(kind === "redaction" ? "redaction" : "unavailable");
}

/** The stream of one attach: the snapshot, then events, until `detach`. */
export interface Attachment {
  snapshot: Snapshot;
  /** Events after this are dropped and the backend stops sending to the channel (`ai_detach`). */
  detach: () => void;
}

// ---- Skill draft, save and export (T195, DESIGN.md 4.9.7, ADR-0074) -------------
// Types mirror `src-tauri/src/skill_draft.rs`. No type here carries file text
// beyond the draft being edited, and no failure carries a path (RL-03, RL-19).

/** Where an export copies a saved personal Skill (ADR-0074 D22). */
export type SkillExportTarget = "claude-code" | "codex" | "cursor" | "folder";

/** What a save or an export would replace. */
export type SkillExisting = "none" | "personal" | "builtin" | "target";

/** The draft the model returned and the head of its frontmatter, when it has one. */
export interface SkillDraftReply {
  text: string;
  name: string | null;
  version: string | null;
  /** How many finished turns the material held. */
  turns: number;
}

/** The live check of the editor text: every failed rule and the credential check. */
export interface SkillDraftCheck {
  problems: string[];
  name: string | null;
  version: string | null;
  /** What a save would replace: `none`, `personal` or `builtin`. */
  existing: "none" | "personal" | "builtin";
}

/** A saved personal Skill. */
export interface SkillSavedReply {
  name: string;
  version: string | null;
  replaced: "none" | "personal" | "builtin";
}

/** A copied export. */
export interface SkillExportedReply {
  name: string;
  target: SkillExportTarget;
  files: number;
  bytes: number;
  replaced: boolean;
}

/** Why a Skill command failed (`SkillError` in the backend). Never carries text or a path. */
export class SkillOpError extends Error {
  readonly kind: string;
  readonly existing: SkillExisting | null;
  /** Failed validation rules, when `kind` is `invalid`. */
  readonly problems: string[];

  constructor(kind: string, existing: SkillExisting | null = null, problems: string[] = []) {
    super(kind);
    this.name = "SkillOpError";
    this.kind = kind;
    this.existing = existing;
    this.problems = problems;
  }
}

const SKILL_EXISTING: readonly SkillExisting[] = ["none", "personal", "builtin", "target"];

/** The backend's `{ kind, existing?, problems? }` object; anything else is `failed`. */
export function asSkillError(reason: unknown): SkillOpError {
  if (reason instanceof SkillOpError) {
    return reason;
  }
  if (typeof reason !== "object" || reason === null) {
    return new SkillOpError("failed");
  }
  const r = reason as { kind?: unknown; existing?: unknown; problems?: unknown };
  const kind = typeof r.kind === "string" ? r.kind : "failed";
  const existing = SKILL_EXISTING.find((e) => e === r.existing) ?? null;
  const problems = Array.isArray(r.problems)
    ? r.problems.filter((p): p is string => typeof p === "string")
    : [];
  return new SkillOpError(kind, existing, problems);
}

/**
 * Which conversation a command is for (ADR-0062): the connection id of a serial or SSH tab, or
 * `null` for the general conversation (no tab, the welcome page, a local terminal).
 */
export type ConvKey = string | null;

/**
 * What the panel calls. Injected, so tests need no Tauri. Every conversation command takes the
 * key of the conversation first (DESIGN.md 4.9.13, "按终端标签管理").
 */
export interface AiApi {
  /**
   * Rate a final answer of the tab's conversation (T159). Rejects with an `AiOpError` when the
   * backend refused or could not write the audit event; nothing is stored then.
   */
  feedback: (key: ConvKey, itemId: number, choice: Choice) => Promise<void>;
  /** The ratings the tab's conversation holds, one per rated answer. */
  feedbackList: (key: ConvKey) => Promise<Rating[]>;
  /**
   * `chat` names one chat of the tab; without it the backend answers for the chat the tab shows.
   * A window that draws a chat other than that one must name it.
   */
  attach: (key: ConvKey, onEvent: (event: AiEvent) => void, chat?: number) => Promise<Attachment>;
  /**
   * `device` is the device of the selected tab, or `null` when there is no tab; the backend reads
   * it for the general conversation only. `refs` are the numbers of the reference cards; the
   * backend reads their text from the session record.
   */
  send: (
    key: ConvKey,
    device: string | null,
    text: string,
    refs: Reference[],
    confirmLarge?: boolean,
    /** The image tokens the person confirmed for this one message (ADR-0063 I2). */
    confirmedImages?: string[],
    /** The Skill the person chose with `/<name>`; its file goes with this one message (DESIGN.md 4.9.16). */
    skill?: string,
    /** The chat handle within the tab (T173); absent targets the current chat. */
    chat?: number,
  ) => Promise<void>;
  /**
   * A message typed while a turn runs: it waits in the backend and goes to the model at the
   * next tool-result boundary. Rejects with `not_running` when the turn ended meanwhile; the
   * window then sends it as usual. Resolves to the id `unqueue` takes.
   */
  enqueue: (
    key: ConvKey,
    text: string,
    refs: Reference[],
    confirmLarge?: boolean,
    confirmedImages?: string[],
  ) => Promise<number>;
  /** The person takes a queued message back; the text returns in the next `queue_changed`. */
  unqueue: (key: ConvKey, id: number) => Promise<void>;
  /** The Skills on disk now: both directories, loadable or not (`ai_skills`). Read only. */
  skills: () => Promise<SkillView[]>;
  /** Whether the tab's open conversation has a finished answer to draft a Skill from (T195). */
  skillDraftReady: (key: ConvKey) => Promise<boolean>;
  /** Generate one Skill draft from the finished turns of the tab's conversation. Sends one model request. */
  skillDraftGenerate: (key: ConvKey) => Promise<SkillDraftReply>;
  /** Stop the draft generation of the conversation `conversationId`, keeping the previous draft. */
  skillDraftStop: (conversationId: string) => Promise<void>;
  /** Validate the editor text with the loader rules and the credential list (`skill_draft_check`). */
  skillDraftCheck: (key: ConvKey, text: string) => Promise<SkillDraftCheck>;
  /** Save the editor text to the personal Skill directory; `replace` overwrites a same-named Skill. */
  skillDraftSave: (key: ConvKey, text: string, replace: boolean) => Promise<SkillSavedReply>;
  /** Pick a folder for one export: a one-time token, or `null` when the person cancelled. */
  skillExportPickFolder: () => Promise<string | null>;
  /** Copy a saved personal Skill to `target`; `folderToken` comes from `skillExportPickFolder`. */
  skillExport: (
    key: ConvKey,
    name: string,
    target: SkillExportTarget,
    folderToken: string | null,
    replace: boolean,
  ) => Promise<SkillExportedReply>;
  /**
   * The message `send` would carry, after redaction, and its size (T61). Sends nothing and records
   * nothing. Rejects with a `PreviewFailure`.
   */
  preview: (key: ConvKey, device: string | null, text: string, refs: Reference[]) => Promise<SendPreview>;
  /**
   * Stop the turn. With `interrupt` the running command also gets Ctrl-C. Resolves to the list
   * of the turn's actions, empty when it had none (T142).
   */
  stop: (key: ConvKey, interrupt?: boolean, chat?: number) => Promise<StopItem[]>;
  retry: (key: ConvKey) => Promise<void>;
  continueSteps: (key: ConvKey) => Promise<void>;
  switchEndpoint: (key: ConvKey, endpointId: string, chat?: number) => Promise<void>;
  newChat: (key: ConvKey, chat?: number) => Promise<void>;
  /**
   * Link another tab's connection to a chat of the tab (ADR-0069, `@`). Only the person calls
   * this. Rejects with an `AiOpError` when it is full or not linkable; nothing changes then.
   */
  link: (key: string, chat: number, connection: string) => Promise<void>;
  unlink: (key: string, chat: number, connection: string) => Promise<void>;
  /** The connections linked to a chat of the tab. */
  linked: (key: string, chat: number) => Promise<string[]>;
  /** Open a new chat in the tab of `key` (T173). Returns the chat handle. */
  openChat: (key: ConvKey) => Promise<number>;
  /** Tell the backend which chat of the tab is shown, so commands without a handle act on it. */
  setChat: (key: ConvKey, chat: number) => Promise<void>;
  /** Close one chat of the tab; its record stays in the history. */
  closeChat: (key: ConvKey, chat: number) => Promise<void>;
  /**
   * The chats the backend holds for the tab, in order, and the current one; `null` when it has
   * none. A reloaded window lost its own list and takes this one.
   */
  chatsOf: (key: ConvKey) => Promise<OpenChats | null>;
  /** The person's answer to the question on the card of `callId`. */
  answerWeb: (key: ConvKey, callId: string, answer: WebAnswer, chat?: number) => Promise<void>;
  /** The password for the PDF card of `callId`; `null` cancels. It travels in this call only (RL-03). */
  answerPdfPassword: (key: ConvKey, callId: string, password: string | null, chat?: number) => Promise<void>;
  /** The person's reply to the `request_user_action` card of `callId`. */
  answerUserAction: (key: ConvKey, callId: string, done: boolean, text: string, chat?: number) => Promise<void>;
  /** The person's reply to the `ask_user` card of `callId` (DESIGN.md 4.9.16). */
  answerQuestion: (key: ConvKey, callId: string, reply: QuestionReply, chat?: number) => Promise<void>;
  /**
   * The tab of `key` closed (`ai_close`): its conversation stops and is dropped; the record stays
   * in the history. Safe to call again.
   */
  close: (key: string) => Promise<void>;
  /**
   * Cards of commands that wait for the person (DESIGN.md 3.2), of every tab; each event names
   * the key of its tab. Resolves to the unsubscribe.
   */
  onApproval: (handler: (event: ApprovalEvent) => void) => Promise<() => void>;
  /**
   * The person's answer to the approval card of `actionId`, with the key of the tab the card
   * belongs to; another key is refused as an unknown card (ADR-0062 B7).
   */
  answerApproval: (key: ConvKey, actionId: string, answer: ApprovalAnswer) => Promise<void>;
  /** The cards still waiting in the tab of `key` (`ai_open_approvals`), sorted by action id. */
  openApprovals: (key: ConvKey) => Promise<OpenCard[]>;
  /** The endpoint a first message would use, or `null` when none is configured. */
  defaultEndpoint: () => Promise<EndpointBrief | null>;
  /** Every configured endpoint, for the model picker. */
  endpointOptions: () => Promise<EndpointOption[]>;
}

function isAiEvent(frame: unknown): frame is AiEvent {
  if (typeof frame !== "object" || frame === null) {
    return false;
  }
  const f = frame as { seq?: unknown; conversation?: unknown; type?: unknown };
  return typeof f.seq === "number" && typeof f.conversation === "string" && typeof f.type === "string";
}

async function op<T = void>(cmd: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (reason) {
    throw asOpError(reason);
  }
}

async function skillOp<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (reason) {
    throw asSkillError(reason);
  }
}

/** `attach` with the given arguments: the side panel's key, or none for the inline chat (T149). */
async function attachWith(
  attachCmd: string,
  detachCmd: string,
  args: Record<string, unknown>,
  onEvent: (event: AiEvent) => void,
): Promise<Attachment> {
  let live = true;
  const channel = new Channel<unknown>();
  channel.onmessage = (frame) => {
    if (live && isAiEvent(frame)) {
      onEvent(frame);
    }
  };
  const snapshot = await invoke<Snapshot>(attachCmd, { ...args, onEvent: channel });
  return {
    snapshot,
    detach: () => {
      if (!live) {
        return;
      }
      live = false;
      // Best effort: a failed detach leaves the backend sending to a channel nobody reads.
      void invoke<void>(detachCmd, { channelId: channel.id }).catch(() => undefined);
    },
  };
}

async function defaultEndpoint(): Promise<EndpointBrief | null> {
  const { endpoints } = await endpointList();
  const found = endpoints.find((e) => e.isDefault) ?? endpoints[0];
  return found === undefined ? null : { id: found.id, name: found.name, model: found.model };
}

async function endpointOptions(): Promise<EndpointOption[]> {
  const { endpoints } = await endpointList();
  return endpoints.map((e) => ({
    id: e.id,
    name: e.name,
    model: e.model,
    protocol: e.protocol,
    analysisOnly: e.tools === "no",
  }));
}

// The key goes with every command, `null` included: the backend reads it as the general conversation.
export const liveAiApi: AiApi = {
  attach: (key, onEvent, chat) =>
    attachWith("ai_attach", "ai_detach", { key, ...(chat === undefined ? {} : { chat }) }, onEvent),
  enqueue: (key, text, refs, confirmLarge = false, confirmedImages = []) =>
    op<number>("ai_enqueue", { key, text, refs, confirmLarge, confirmedImages }),
  unqueue: (key, id) => op("ai_unqueue", { key, id }),
  send: (key, device, text, refs, confirmLarge = false, confirmedImages = [], skill, chat) =>
    op("ai_send", {
      key,
      ...(device === null ? {} : { device }),
      text,
      refs,
      confirmLarge,
      confirmedImages,
      ...(skill === undefined ? {} : { skill }),
      ...(chat === undefined ? {} : { chat }),
    }),
  skills: () => invoke<SkillView[]>("ai_skills"),
  skillDraftReady: (key) => skillOp<boolean>("skill_draft_ready", { key }),
  skillDraftGenerate: (key) => skillOp<SkillDraftReply>("skill_draft_generate", { key }),
  skillDraftStop: async (conversationId) => {
    await invoke<void>("skill_draft_stop", { conversationId });
  },
  skillDraftCheck: (key, text) => skillOp<SkillDraftCheck>("skill_draft_check", { key, text }),
  skillDraftSave: (key, text, replace) => skillOp<SkillSavedReply>("skill_draft_save", { key, text, replace }),
  skillExportPickFolder: () => skillOp<string | null>("skill_export_pick_folder", {}),
  skillExport: (key, name, target, folderToken, replace) =>
    skillOp<SkillExportedReply>("skill_export", {
      key,
      name,
      target,
      ...(folderToken === null ? {} : { folderToken }),
      replace,
    }),
  preview: async (key, device, text, refs) => {
    try {
      return await invoke<SendPreview>("ai_preview", { key, ...(device === null ? {} : { device }), text, refs });
    } catch (reason) {
      throw asPreviewFailure(reason);
    }
  },
  stop: async (key, interrupt = false, chat?) => {
    try {
      return await invoke<StopItem[]>("ai_stop", { key, interrupt, ...(chat === undefined ? {} : { chat }) });
    } catch (reason) {
      throw asOpError(reason);
    }
  },
  retry: (key) => op("ai_retry", { key }),
  continueSteps: (key) => op("ai_continue", { key }),
  switchEndpoint: (key, endpointId, chat?) =>
    op("ai_switch_endpoint", { key, endpointId, ...(chat === undefined ? {} : { chat }) }),
  newChat: (key, chat?) => op("ai_new", { key, ...(chat === undefined ? {} : { chat }) }),
  link: (key, chat, connection) => op("ai_link", { key, chat, connection }),
  unlink: (key, chat, connection) => op("ai_unlink", { key, chat, connection }),
  linked: (key, chat) => op<string[]>("ai_linked", { key, chat }),
  openChat: (key) => op<number>("ai_open_chat", { key }),
  setChat: (key, chat) => op("ai_set_chat", { key, chat }),
  closeChat: (key, chat) => op("ai_close_chat", { key, chat }),
  chatsOf: (key) => op<OpenChats | null>("ai_chats", { key }),
  answerWeb: (key, callId, answer, chat?) =>
    op("ai_answer_web", { key, callId, answer, ...(chat === undefined ? {} : { chat }) }),
  answerPdfPassword: (key, callId, password, chat?) =>
    op("ai_answer_pdf_password", { key, callId, password, ...(chat === undefined ? {} : { chat }) }),
  answerUserAction: (key, callId, done, text, chat?) =>
    op("ai_answer_user_action", { key, callId, done, text, ...(chat === undefined ? {} : { chat }) }),
  answerQuestion: (key, callId, reply, chat?) =>
    op("ai_answer_question", { key, callId, reply, ...(chat === undefined ? {} : { chat }) }),
  feedback: (key, itemId, { state, tags, keyStep, note }) => op("ai_feedback", { key, itemId, state, tags, key_step: keyStep, note }),
  feedbackList: (key) => invoke<Rating[]>("ai_feedback_list", { key }),
  close: (key) => op("ai_close", { key }),
  onApproval: (handler) => listen<ApprovalEvent>("ai-approval", (e) => handler(e.payload)),
  answerApproval: (key, actionId, answer) => op("ai_answer_approval", { key, actionId, answer }),
  openApprovals: (key) => invoke<OpenCard[]>("ai_open_approvals", { key }),
  defaultEndpoint,
  endpointOptions,
};

// ---- the inline chat (T149, DESIGN.md 4.9.2) ----------------------------------
// A conversation of its own under a terminal selection, with the read and web
// tools only. What it cannot have (approvals, user actions, the preview, the step
// limit's "continue") is refused here rather than sent to the side panel's commands.
// It is one conversation for the window, so the key is not sent and `close` does nothing.

const notInline = async (): Promise<never> => {
  throw new AiOpError("unknown");
};

export const liveInlineApi: AiApi = {
  attach: (_key, onEvent) => attachWith("inline_attach", "inline_detach", {}, onEvent),
  // The key is the connection of the tab the selection came from: the chat is bound to it.
  send: (key, device, text, refs, confirmLarge = false) =>
    op("inline_send", {
      ...(device === null ? {} : { device }),
      ...(key === null ? {} : { connection: key }),
      text,
      refs,
      confirmLarge,
    }),
  // The inline chat has no queue: its box stays closed while it answers.
  enqueue: notInline,
  unqueue: notInline,
  // The inline chat has no Skills (DESIGN.md 4.9.16).
  skills: async () => [],
  // Neither does it draft, save or export them (DESIGN.md 4.9.7: the panel's conversation only).
  skillDraftReady: async () => false,
  skillDraftGenerate: notInline,
  skillDraftStop: async () => undefined,
  skillDraftCheck: notInline,
  skillDraftSave: notInline,
  skillExportPickFolder: notInline,
  skillExport: notInline,
  preview: notInline,
  stop: async () => {
    await op("inline_stop", {});
    return [];
  },
  retry: () => op("inline_retry", {}),
  link: notInline,
  unlink: notInline,
  linked: async () => [],
  continueSteps: notInline,
  switchEndpoint: (_key, endpointId) => op("inline_switch_endpoint", { endpointId }),
  newChat: () => op("inline_new", {}),
  openChat: notInline,
  setChat: async () => undefined,
  closeChat: async () => undefined,
  chatsOf: async () => null,
  answerWeb: (_key, callId, answer) => op("inline_answer_web", { callId, answer }),
  answerPdfPassword: notInline,
  answerUserAction: notInline,
  answerQuestion: notInline,
  feedback: notInline,
  feedbackList: async () => [],
  close: async () => undefined,
  onApproval: async () => () => undefined,
  answerApproval: notInline,
  openApprovals: async () => [],
  defaultEndpoint,
  endpointOptions,
};

/** Why "move to the side panel" did not happen (`MoveError` in `inline_chat.rs`). */
export type MoveFailure = "inline_busy" | "empty" | "panel_busy" | "in_use" | "failed";

/**
 * Open the inline chat's conversation in the side panel, in the tab `key` the selection came
 * from (ADR-0062 B10; `null` is the general conversation). Rejects with a `MoveFailure`.
 */
export async function inlineToPanel(key: string | null): Promise<void> {
  try {
    await invoke<unknown>("inline_to_panel", { key });
  } catch (reason) {
    const kind = (reason as { kind?: unknown } | null)?.kind;
    throw (["inline_busy", "empty", "panel_busy", "in_use"].includes(kind as string) ? kind : "failed") as MoveFailure;
  }
}

// ---- conversation history (T76, DESIGN.md 4.9.13) ---------------------------
// Types mirror `src-tauri/src/conversation_commands.rs` and `serux-store`'s
// `conversation_list`. The window sends ids and search words, never paths.
// Failures reject with the bare `{ kind }` object; `asConversationError` makes
// any other reason a `failed`.

export interface ConversationListItem {
  id: string;
  /** Redacted first message, shortened. Empty when only reference cards were sent. Show as text (RL-15). */
  title: string;
  deviceIds: string[];
  createdAt: string;
  updatedAt: string;
  lastModel: string | null;
  lastEndpointId: string | null;
  turns: number;
  /** `meta.json` cannot be read: show the id, offer delete only. */
  unreadable: boolean;
  /** Plain text around the first search hit. Only a search has one. Show as text (RL-15). */
  snippet?: string;
}

export interface ConversationQuery {
  /** Only conversations that touched this device. */
  device?: string;
  /** 1 to 200 characters after trimming. */
  query?: string;
  /** 1 to 50. */
  limit: number;
  cursor?: string;
  /** A newer request id makes the older search stop; its reply has `cancelled`. */
  requestId?: number;
}

export interface ConversationPage {
  items: ConversationListItem[];
  nextCursor?: string;
  /** Not everything was looked at: say "only the latest conversations were searched". */
  partial: boolean;
  /** A newer request replaced this one: drop the reply. */
  cancelled: boolean;
}

export interface ConversationMeta {
  id: string;
  title: string;
  deviceIds: string[];
  createdAt: string;
  updatedAt: string;
  lastEndpointId: string | null;
  lastModel: string | null;
  turns: number;
  resumedFrom?: { id: string; line: number };
  bytes: number;
}

export type ConversationErrorKind =
  | { kind: "invalid_id" }
  | { kind: "invalid_input"; field: string }
  | { kind: "not_found" }
  | { kind: "unreadable" }
  | { kind: "in_use" }
  | { kind: "failed" };

export type ResumeFailure =
  | { kind: "busy" }
  | { kind: "not_found" }
  | { kind: "unreadable" }
  | { kind: "endpoint_missing"; endpoint: string | null }
  | { kind: "not_portable" }
  | { kind: "redaction" }
  | { kind: "audit" }
  /** Another tab, the general conversation or the inline chat has it open (ADR-0062). */
  | { kind: "in_use" }
  /** The key is not an open serial or SSH connection. */
  | { kind: "unknown_connection" };

export interface ResumeOutcome {
  snapshot: Snapshot;
  /** Earliest turns left out of the context. */
  truncatedTurns: number;
}

export interface ClearResult {
  removed: number;
  /** Directory names only. */
  failed: string[];
}

function hasKind(reason: unknown): reason is { kind: string } {
  return (
    typeof reason === "object" &&
    reason !== null &&
    typeof (reason as { kind?: unknown }).kind === "string"
  );
}

/** The backend's `{ kind }` object, or `failed` for anything else. */
export function asConversationError(reason: unknown): ConversationErrorKind {
  return hasKind(reason)
    ? (reason as ConversationErrorKind)
    : { kind: "failed" };
}

/** The backend's resume error, or `unreadable` for anything else. */
export function asResumeFailure(reason: unknown): ResumeFailure {
  return hasKind(reason) ? (reason as ResumeFailure) : { kind: "unreadable" };
}

async function history<T>(
  cmd: string,
  args: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (reason) {
    throw asConversationError(reason);
  }
}

export function conversationList(
  q: ConversationQuery,
): Promise<ConversationPage> {
  const args: Record<string, unknown> = { limit: q.limit };
  for (const key of ["device", "query", "cursor", "requestId"] as const) {
    if (q[key] !== undefined) {
      args[key] = q[key];
    }
  }
  return history<ConversationPage>("conversation_list", args);
}

export function conversationGetMeta(id: string): Promise<ConversationMeta> {
  return history<ConversationMeta>("conversation_get_meta", { id });
}

/**
 * Resumes `id` into the conversation of `key`, the shown tab's (ADR-0062 B10). The event stream
 * also carries `reset`, `conversation_changed` and the items.
 */
export async function conversationResume(
  key: ConvKey,
  id: string,
  endpointId?: string,
): Promise<ResumeOutcome> {
  try {
    return await invoke<ResumeOutcome>("conversation_resume", {
      key,
      id,
      ...(endpointId === undefined ? {} : { endpointId }),
    });
  } catch (reason) {
    throw asResumeFailure(reason);
  }
}

/** `removed` is false when the conversation was already gone. The open conversation rejects with `in_use`. */
export function conversationDelete(id: string): Promise<{ removed: boolean }> {
  return history<{ removed: boolean }>("conversation_delete", { id });
}

export function conversationClearAll(): Promise<ClearResult> {
  return history<ClearResult>("conversation_clear_all", {});
}
