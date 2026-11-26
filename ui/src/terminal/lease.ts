import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/**
 * Who may write to a connection (DESIGN.md 3.3, 4.7.4). The backend decides; the
 * window only shows it and asks for a takeover.
 */
export interface LeaseView {
  /** `user`, `ai_action` or `system`. */
  holder: "user" | "ai_action" | "system";
  actionId: string | null;
  /** What the AI action runs, for the banner. */
  command: string | null;
  elapsedMs: number | null;
  /** Why the system holds it, for example `stop`. */
  reason: string | null;
}

/** What `write-lease-changed` and `input-rejected` carry. */
export interface LeaseEvent {
  connectionId: string;
  lease: LeaseView;
}

export type Unlisten = () => void;

export interface LeaseApi {
  /** The lease now, or `null` for a connection that is not open. */
  get: (connectionId: string) => Promise<LeaseView | null>;
  /** The person takes the connection back. `true` when an action held it. */
  takeover: (connectionId: string, sendInterrupt: boolean) => Promise<boolean>;
  onChanged: (handler: (event: LeaseEvent) => void) => Promise<Unlisten>;
  /** A key of the person was not sent because the AI holds the connection. */
  onRejected: (handler: (event: LeaseEvent) => void) => Promise<Unlisten>;
}

export const leaseApi: LeaseApi = {
  get: (connectionId) => invoke<LeaseView | null>("terminal_lease", { connectionId }),
  takeover: (connectionId, sendInterrupt) =>
    invoke<boolean>("terminal_takeover", { connectionId, sendInterrupt }),
  onChanged: (handler) =>
    listen<LeaseEvent>("write-lease-changed", (e) => handler(e.payload)),
  onRejected: (handler) => listen<LeaseEvent>("input-rejected", (e) => handler(e.payload)),
};
