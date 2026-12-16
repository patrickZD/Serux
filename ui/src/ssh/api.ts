// SSH commands and events (T35d). Types mirror `src-tauri/src/ssh_commands.rs`
// and `src-tauri/src/ssh_prompt.rs`; the wire format is DESIGN.md 4.14.2.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { newByteChannel, type ByteChannel, type ByteSink } from "../terminal/channel";

export type SshAuthForm =
  | { kind: "password" }
  | { kind: "keyboardInteractive" }
  | { kind: "publicKey"; keyText: string; hasPassphrase: boolean };

/** What the dialog submits. No credential is in it: secrets come through `answer`. */
export interface SshSessionForm {
  deviceId: string;
  connectionName: string;
  host: string;
  port: number;
  user: string;
  auth: SshAuthForm;
  cols: number;
  rows: number;
}

export type FailureKind =
  | "cancelled"
  | "credentialStore"
  /** A saved password was read and the server refused it (ADR-0050). */
  | "savedRejected"
  /** The person said save and the credential store refused (ADR-0050). */
  | "saveFailed"
  | "authFailed"
  | "hostKeyRejected"
  | "hostKeyChanged"
  | "unreachable"
  /** The network phase ran out of time; the host key question is not counted. */
  | "timedOut"
  | "notPermitted"
  | "error";

/** The backend rejects with this. `message` never holds a credential. */
export interface SshFailure {
  kind: FailureKind;
  message: string;
}

export interface SshOpened {
  connectionId: string;
  token: number;
}

/** A question the backend is waiting on. Matches `PromptEvent`. */
export type Prompt =
  | {
      kind: "hostKey";
      promptId: string;
      connectionId: string;
      change: "unknown" | "changed";
      host: string;
      port: number;
      algorithm: string;
      fingerprint: string;
      recorded: string[];
    }
  | {
      kind: "secret";
      promptId: string;
      connectionId: string;
      /** A name for what is asked, never a value. */
      label: "password" | "passphrase" | "keyboard-interactive" | "sudo";
    }
  | {
      /** Whether to save the password just used (ADR-0050). The target only, never the password. */
      kind: "savePassword";
      promptId: string;
      connectionId: string;
      user: string;
      host: string;
      port: number;
    }
  | {
      /** A serial login needs a user name and a password (ADR-0051 L1). Carries nothing. */
      kind: "loginCredentials";
      promptId: string;
      connectionId: string;
    }
  | {
      /** Whether to save the password of this serial login user (ADR-0051 L2). The user only. */
      kind: "saveLogin";
      promptId: string;
      connectionId: string;
      user: string;
    };

export type Answer =
  | { promptId: string; decision: "trust" | "reject" }
  | { promptId: string; secret: string }
  | { promptId: string; user: string; secret: string }
  | { promptId: string; save: boolean }
  | { promptId: string; cancel: true };

export type ConnectionStatus = "disconnected" | "connecting" | "connected" | "reconnecting" | "error";

/** Event `connection-state`. */
export interface StateEvent {
  connectionId: string;
  status: ConnectionStatus;
  reason: string | null;
  /** Only a local terminal's shell that ended by itself sends one; `null` when the system gave none. */
  exitCode?: number | null;
}

export const PORT_MIN = 1;
export const PORT_MAX = 65535;
export const DEFAULT_PORT = 22;

/** A whole number from 1 to 65535, or null. Rejects "22.5", "0", "1e2". */
export function parsePort(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= PORT_MIN && value <= PORT_MAX ? value : null;
}

/** The backend rejects with `{ kind, message }`. Anything else becomes a plain error. */
export function asFailure(reason: unknown): SshFailure {
  if (typeof reason === "object" && reason !== null && "kind" in reason && "message" in reason) {
    const r = reason as { kind: unknown; message: unknown };
    return { kind: r.kind as FailureKind, message: String(r.message) };
  }
  if (reason instanceof Error) {
    return { kind: "error", message: reason.message };
  }
  return { kind: "error", message: String(reason) };
}

/** Bytes that arrived before the window was ready for them, with their time. */
export interface EarlySshBytes {
  bytes: Uint8Array;
  receivedAtMs: number;
}

/** An SSH connection the backend has opened, and the screen stream it made for it. */
export interface OpenedSsh {
  connectionId: string;
  bytes: ByteChannel;
  /** What arrived while the open call was still returning, oldest first. */
  early: readonly EarlySshBytes[];
  /** Hand the live stream to `sink`; from here on nothing more goes to `early`. */
  takeOver(sink: ByteSink): void;
}

/**
 * Open an SSH connection. The backend asks questions on the way (host key,
 * secret), delivered as `ssh-prompt` events; the call resolves once the shell
 * is up or fails with an `SshFailure`.
 *
 * Like a serial open, the backend owns the screen stream, so the channel is made
 * here. A login banner can arrive before this call returns and before any panel
 * exists: it waits in `early` and the panel takes it once, so it is neither lost
 * nor shown twice. The form carries no credential.
 */
export async function openSsh(
  form: SshSessionForm,
  /** Called with a frame that reaches a channel after the open failed. Tests use it to see that none does. */
  onStray: ByteSink = () => {},
): Promise<OpenedSsh> {
  const early: EarlySshBytes[] = [];
  let live: ByteSink | null = null;
  let failed = false;
  const bytes = newByteChannel((b, at) => {
    if (failed) {
      onStray(b, at);
    } else if (live === null) {
      early.push({ bytes: b, receivedAtMs: at });
    } else {
      live(b, at);
    }
  });
  try {
    const opened = await invoke<SshOpened>("session_open_ssh", { form, onData: bytes.channel });
    return {
      connectionId: opened.connectionId,
      bytes,
      early,
      takeOver(next) {
        live = next;
      },
    };
  } catch (reason) {
    failed = true;
    bytes.stop();
    throw asFailure(reason);
  }
}

export async function reconnectSsh(connectionId: string): Promise<void> {
  try {
    await invoke("session_reconnect", { connectionId });
  } catch (reason) {
    throw asFailure(reason);
  }
}

/**
 * Answer a waiting question. A secret travels in this one call and nowhere
 * else (DESIGN.md 4.14.2); the call is never logged here.
 */
export async function answerPrompt(answer: Answer): Promise<void> {
  try {
    await invoke("session_answer", { answer });
  } catch (reason) {
    throw asFailure(reason);
  }
}

export function onPrompt(handler: (prompt: Prompt) => void): Promise<UnlistenFn> {
  return listen<Prompt>("ssh-prompt", (event) => handler(event.payload));
}

export function onConnectionState(handler: (event: StateEvent) => void): Promise<UnlistenFn> {
  return listen<StateEvent>("connection-state", (event) => handler(event.payload));
}
