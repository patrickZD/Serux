// The window's way to the output of AI exec actions (DESIGN.md 3.1.20). Display only: nothing
// is written back, and the text never goes into React state or into HTML (RL-15).
import { listen } from "@tauri-apps/api/event";

/** The payload of `ai-exec-output`, as `src-tauri/src/exec_mirror.rs` sends it. */
export interface ExecOutput {
  connectionId: string;
  actionId: string;
  /** The model's id of the call; the chat row of that call is the row of the strip. */
  callId: string;
  conversationId: string;
  /** `stdout` or `stderr`. */
  stream: string;
  text: string;
}

export interface MirrorApi {
  /** Resolves to the unsubscribe. */
  onOutput: (handler: (event: ExecOutput) => void) => Promise<() => void>;
}

export const liveMirrorApi: MirrorApi = {
  onOutput: (handler) => listen<ExecOutput>("ai-exec-output", (e) => handler(e.payload)),
};

/** For previews and tests that have no backend: nothing ever arrives. */
export const idleMirrorApi: MirrorApi = {
  onOutput: async () => () => undefined,
};
