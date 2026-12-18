// Model endpoint commands (T52, DESIGN.md 4.10.3). Types mirror
// `src-tauri/src/endpoint_commands.rs` and `endpoint_test.rs`.
//
// The key goes to the backend once, inside `endpoint_save`, and is stored by the
// system credential store. No type here can carry it back: a view says only
// whether a key is saved (RL-03, RL-15).
import { Channel, invoke } from "@tauri-apps/api/core";

export type Protocol = "anthropic" | "openai";
export type Location = "cloud" | "private";
/** What the endpoint does with tools. `unknown` counts as `no` until it is tested. */
export type ToolsState = "unknown" | "yes" | "no";

export interface EndpointView {
  id: string;
  name: string;
  protocol: Protocol;
  baseUrl: string;
  model: string;
  location: Location;
  /** A key is saved. The key itself never comes back. */
  hasKey: boolean;
  effort: string | null;
  proxy: string | null;
  contextTokens: number | null;
  /** The most tokens one answer may have; `null` uses the default of the protocol. */
  maxOutputTokens: number | null;
  tools: ToolsState;
  /** The model takes images (ADR-0063). */
  vision: boolean;
  isDefault: boolean;
}

export interface EndpointList {
  endpoints: EndpointView[];
  default: string | null;
  /** Why `endpoints.toml` was not used, when it was not. */
  problem: string | null;
}

/** What to do with the key: leave it, store this one, or delete the saved one. */
export type KeyChange = { kind: "keep" } | { kind: "set"; value: string } | { kind: "remove" };

export interface EndpointInput {
  /** `null` for a new endpoint; the backend makes the id from the name. */
  id: string | null;
  name: string;
  protocol: Protocol;
  baseUrl: string;
  model: string;
  location: Location;
  effort: string | null;
  proxy: string | null;
  contextTokens: number | null;
  maxOutputTokens: number | null;
  vision: boolean;
  key: KeyChange;
}

export type TestEvent =
  | { kind: "text"; text: string }
  | { kind: "toolsProbed"; tools: "yes" | "no" }
  | { kind: "done"; inputTokens: number | null; outputTokens: number | null; elapsedMs: number };

/** The backend rejects with a code the window translates and a message for the log. */
export interface EndpointFailure {
  code: string;
  message: string;
}

export function asEndpointFailure(reason: unknown): EndpointFailure {
  if (typeof reason === "object" && reason !== null && "code" in reason && "message" in reason) {
    const { code, message } = reason as { code: unknown; message: unknown };
    if (typeof code === "string" && typeof message === "string") {
      return { code, message };
    }
  }
  if (reason instanceof Error) {
    return { code: "unknown", message: reason.message };
  }
  return { code: "unknown", message: typeof reason === "string" ? reason : "" };
}

export const endpointList = (): Promise<EndpointList> => invoke<EndpointList>("endpoint_list");

export const endpointSave = (input: EndpointInput): Promise<EndpointView> =>
  invoke<EndpointView>("endpoint_save", { input });

export const endpointDelete = (id: string): Promise<void> => invoke<void>("endpoint_delete", { id });

export const endpointSetDefault = (id: string): Promise<void> =>
  invoke<void>("endpoint_set_default", { id });

/** Thinking-effort levels an endpoint's model accepts, lowest first; empty when it takes none. */
export const endpointEfforts = (model: string, protocol: string): Promise<string[]> =>
  invoke<string[]>("endpoint_efforts", { model, protocol });

function isTestEvent(frame: unknown): frame is TestEvent {
  if (typeof frame !== "object" || frame === null || !("kind" in frame)) {
    return false;
  }
  const kind = (frame as { kind: unknown }).kind;
  return kind === "text" || kind === "toolsProbed" || kind === "done";
}

/**
 * Tests the connection. The events arrive while the call is pending; once it
 * settles a late frame is dropped, so a finished test cannot write to the window.
 */
export async function endpointTest(id: string, onEvent: (event: TestEvent) => void): Promise<void> {
  let live = true;
  const channel = new Channel<unknown>();
  channel.onmessage = (frame) => {
    if (live && isTestEvent(frame)) {
      onEvent(frame);
    }
  };
  try {
    await invoke<void>("endpoint_test", { id, onEvent: channel });
  } finally {
    live = false;
  }
}

/** What the settings section calls. Injected, so tests need no Tauri. */
export interface EndpointsApi {
  list: () => Promise<EndpointList>;
  save: (input: EndpointInput) => Promise<EndpointView>;
  remove: (id: string) => Promise<void>;
  setDefault: (id: string) => Promise<void>;
  test: (id: string, onEvent: (event: TestEvent) => void) => Promise<void>;
  efforts: (model: string, protocol: string) => Promise<string[]>;
}

export const liveEndpointsApi: EndpointsApi = {
  list: endpointList,
  save: endpointSave,
  remove: endpointDelete,
  setDefault: endpointSetDefault,
  test: endpointTest,
  efforts: endpointEfforts,
};
