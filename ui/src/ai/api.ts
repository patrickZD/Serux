// AI conversation commands (T56, DESIGN.md 4.9.9). Types mirror
// `crates/serux-agent/src/events.rs` and `src-tauri/src/ai_commands.rs`.
//
// The window submits operations and reads events; it never runs the loop. No type
// here carries a credential (RL-03), and `message` fields are not shown: the
// window translates by `kind` or code (RL-19).
import { Channel, invoke } from "@tauri-apps/api/core";

import { endpointList } from "../settings/endpointsApi";

export type ItemId = number;

export interface Reference {
  connection: string;
  fromLine: number;
  count: number;
}

export type ToolState = "generating" | "running" | "done" | "failed";
export type NoticeKind = "stopped" | "compacted" | "switched" | "step_limit" | "context_near";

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
  | "declined"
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

export interface Preview {
  text: string;
  /** Size of the whole redacted content, not of `text`. */
  bytes: number;
  truncated: boolean;
}

export type Phase =
  | "idle"
  | "preparing"
  | "awaiting_consent"
  | "streaming"
  | "running_tools"
  | "paused_at_step_limit"
  | "closed";

export type AiEventBody =
  | { type: "turn_started"; turn: number; endpoint: string; model: string }
  | { type: "item_started"; item: Item }
  | { type: "item_delta"; itemId: ItemId; delta: string }
  | { type: "item_completed"; item: Item }
  | { type: "need_consent"; endpointId: string; endpointName: string; preview: Preview }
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
  | { type: "conversation_changed"; id: string };

/** One event of the stream. `seq` rises by one with every event of a conversation. */
export type AiEvent = { seq: number; conversation: string } & AiEventBody;

export interface EndpointBrief {
  id: string;
  name: string;
  model: string;
}

/** Everything the window needs to draw the conversation again after a reload. */
export interface Snapshot {
  conversation: string;
  seq: number;
  phase: Phase;
  items: Item[];
  canRetry: boolean;
  endpoint: EndpointBrief | null;
  contextUsed: number;
  contextLimit: number;
}

/** What an operation returns instead of an event (`OpError` in the backend). */
export type OpErrorCode =
  | "busy"
  | "no_session"
  | "no_endpoint"
  | "closed"
  | "too_large"
  | "not_retryable"
  | "not_paused"
  | "not_waiting"
  | "consent_not_saved"
  | "unknown";

const OP_CODES: readonly OpErrorCode[] = [
  "busy",
  "no_session",
  "no_endpoint",
  "closed",
  "too_large",
  "not_retryable",
  "not_paused",
  "not_waiting",
  "consent_not_saved",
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

/** The stream of one attach: the snapshot, then events, until `detach`. */
export interface Attachment {
  snapshot: Snapshot;
  /** Events after this are dropped and the backend stops sending to the channel (`ai_detach`). */
  detach: () => void;
}

/** What the panel calls. Injected, so tests need no Tauri. The conversation is the app's, not a device's. */
export interface AiApi {
  attach: (onEvent: (event: AiEvent) => void) => Promise<Attachment>;
  /** `device` is the device of the selected tab, or `null` when there is no tab. */
  send: (device: string | null, text: string) => Promise<void>;
  stop: () => Promise<void>;
  retry: () => Promise<void>;
  continueSteps: () => Promise<void>;
  switchEndpoint: (endpointId: string) => Promise<void>;
  newChat: () => Promise<void>;
  /** The endpoint a first message would use, or `null` when none is configured. */
  defaultEndpoint: () => Promise<EndpointBrief | null>;
}

function isAiEvent(frame: unknown): frame is AiEvent {
  if (typeof frame !== "object" || frame === null) {
    return false;
  }
  const f = frame as { seq?: unknown; conversation?: unknown; type?: unknown };
  return typeof f.seq === "number" && typeof f.conversation === "string" && typeof f.type === "string";
}

async function op(cmd: string, args: Record<string, unknown>): Promise<void> {
  try {
    await invoke<void>(cmd, args);
  } catch (reason) {
    throw asOpError(reason);
  }
}

async function attach(onEvent: (event: AiEvent) => void): Promise<Attachment> {
  let live = true;
  const channel = new Channel<unknown>();
  channel.onmessage = (frame) => {
    if (live && isAiEvent(frame)) {
      onEvent(frame);
    }
  };
  const snapshot = await invoke<Snapshot>("ai_attach", { onEvent: channel });
  return {
    snapshot,
    detach: () => {
      if (!live) {
        return;
      }
      live = false;
      // Best effort: a failed detach leaves the backend sending to a channel nobody reads.
      void invoke<void>("ai_detach", { channelId: channel.id }).catch(() => undefined);
    },
  };
}

async function defaultEndpoint(): Promise<EndpointBrief | null> {
  const { endpoints } = await endpointList();
  const found = endpoints.find((e) => e.isDefault) ?? endpoints[0];
  return found === undefined ? null : { id: found.id, name: found.name, model: found.model };
}

export const liveAiApi: AiApi = {
  attach,
  send: (device, text) =>
    op("ai_send", { ...(device === null ? {} : { device }), text, refs: [], confirmLarge: false }),
  stop: () => op("ai_stop", {}),
  retry: () => op("ai_retry", {}),
  continueSteps: () => op("ai_continue", {}),
  switchEndpoint: (endpointId) => op("ai_switch_endpoint", { endpointId }),
  newChat: () => op("ai_new", {}),
  defaultEndpoint,
};
