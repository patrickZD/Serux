import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Attaching files to a message (DESIGN.md 4.17.5, ADR-0064). Mirrors
// `src-tauri/src/attach_commands.rs`. Rust holds the files: the window gets a token, the name,
// the size, the number of lines and the first lines, and never a path. It can later send only
// the token back (`{ kind: "file", id }` in `Send.refs`).

export interface AttachedFile {
  /** The token Rust gave the file. */
  id: string;
  /** The base name. */
  name: string;
  size: number;
  lines: number;
  /** The first lines, for the card's preview. */
  head: string[];
}

export type AttachRefusal = "directory" | "image" | "binary" | "too_large" | "empty" | "unreadable";

export interface AttachRefused {
  name: string;
  reason: AttachRefusal;
}

export interface AttachResult {
  files: AttachedFile[];
  refused: AttachRefused[];
}

/** Where the pointer is while files are dragged over the window, in physical pixels. */
export interface DragPoint {
  phase: "over" | "leave";
  x: number;
  y: number;
}

export type DropResult = AttachResult & { x: number; y: number };

export interface AttachApi {
  /** Opens the system file dialog. An empty result means it was closed. */
  pick: () => Promise<AttachResult>;
  onDrag: (handler: (point: DragPoint) => void) => Promise<() => void>;
  onDrop: (handler: (drop: DropResult) => void) => Promise<() => void>;
}

const NOTHING: AttachResult = { files: [], refused: [] };

export const liveAttachApi: AttachApi = {
  pick: async () => {
    try {
      return await invoke<AttachResult>("attach_pick");
    } catch {
      return { files: [], refused: [] };
    }
  },
  onDrag: (handler) => subscribe<DragPoint>("attach-drag", handler),
  onDrop: (handler) => subscribe<DropResult>("attach-drop", handler),
};

/** A listener that cannot be set up (no Tauri, as in a plain browser) is a no-op, not an error. */
async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  try {
    return await listen<T>(event, (e) => handler(e.payload));
  } catch {
    return () => undefined;
  }
}

/** An in-memory `AttachApi` for tests: the test picks, drags and drops by hand. */
export function fakeAttachApi() {
  let drag: ((point: DragPoint) => void) | null = null;
  let drop: ((result: DropResult) => void) | null = null;
  const fake = {
    next: NOTHING as AttachResult,
    picks: 0,
    api: {
      pick: async (): Promise<AttachResult> => {
        fake.picks += 1;
        return fake.next;
      },
      onDrag: async (handler) => {
        drag = handler;
        return () => {
          drag = drag === handler ? null : drag;
        };
      },
      onDrop: async (handler) => {
        drop = handler;
        return () => {
          drop = drop === handler ? null : drop;
        };
      },
    } satisfies AttachApi,
    drag: (point: DragPoint) => drag?.(point),
    drop: (result: DropResult) => drop?.(result),
  };
  return fake;
}
