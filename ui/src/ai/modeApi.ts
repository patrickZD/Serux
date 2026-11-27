import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// The permission mode and the suggested commands (T141, ADR-0042, DESIGN.md 4.8.1). Mirrors
// `src-tauri/src/ai_suggest.rs`. The window sends ids and a mode name, never a command text:
// what runs is the text the backend kept for the id.

export type ModeName = "observe" | "ask" | "auto";

export const MODE_NAMES: readonly ModeName[] = ["observe", "ask", "auto"];

/** A command of an answer that may get a button. `command` is only for placing the button. */
export interface Offer {
  id: string;
  command: string;
  /** The local level of the command: R0, R1, U, R2 or R3. */
  risk: string;
  /** The id is unused and the command is not R3. */
  open: boolean;
  /** Why it cannot run now: `forbidden`, `busy`, `console_state` or `no_connection`. */
  blocked: string | null;
}

export interface ClickReply {
  ok: boolean;
  /** `ran`, or `unknown`, `used`, `forbidden`, `rule`, `rejected`, `console_state`, `busy`, `audit`, ... */
  code: string;
}

export interface ModeApi {
  get: (device: string) => Promise<ModeName>;
  /** Rejects when the change could not be recorded: the mode is as it was. */
  set: (device: string, mode: ModeName) => Promise<ModeName>;
  /** Told when a mode changed on its own side (a reconnect, a new conversation). */
  onChanged: (handler: () => void) => Promise<() => void>;
  offers: (itemId: number, device: string, connection: string | null) => Promise<Offer[]>;
  /** Run the suggestion `id` on `connection`. */
  run: (id: string, device: string, connection: string) => Promise<ClickReply>;
}

function isMode(value: unknown): value is ModeName {
  return value === "observe" || value === "ask" || value === "auto";
}

async function readMode(device: string): Promise<ModeName> {
  const mode = await invoke<unknown>("ai_mode_get", { device });
  return isMode(mode) ? mode : "ask";
}

export const liveModeApi: ModeApi = {
  get: readMode,
  set: async (device, mode) => {
    const done = await invoke<unknown>("ai_mode_set", { device, mode });
    return isMode(done) ? done : mode;
  },
  onChanged: (handler) => listen<null>("ai-mode", () => handler()),
  offers: (itemId, device, connection) =>
    invoke<Offer[]>("ai_suggestions", { itemId, device, ...(connection === null ? {} : { connection }) }),
  run: async (id, device, connection) => {
    try {
      return await invoke<ClickReply>("ai_run_suggestion", { id, device, connection });
    } catch {
      return { ok: false, code: "unavailable" };
    }
  },
};
